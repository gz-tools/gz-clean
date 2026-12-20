//! Compact in-memory file tree produced by a disk scan.
//!
//! Nodes are stored in breadth-first order so that the children of every
//! directory occupy a contiguous range, sorted by size (largest first). Names
//! live in one shared string arena. A node costs about 32 bytes, so a disk with
//! two million files needs roughly 100 MB while the result is on screen.

use std::path::PathBuf;

pub const NONE: u32 = u32::MAX;

const FLAG_DIR: u8 = 1;
const FLAG_DELETED: u8 = 2;

/// One entry as reported by a scanner, before the tree is built.
/// `parent` is the raw id (index in the scanner's vector) of the parent entry.
#[derive(Debug, Clone)]
pub struct RawEntry {
    pub parent: u32,
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    name_off: u32,
    name_len: u32,
    size: u64,
    files: u32,
    parent: u32,
    first_child: u32,
    child_count: u32,
    flags: u8,
}

#[derive(Debug)]
pub struct Tree {
    nodes: Vec<Node>,
    names: String,
    root_path: PathBuf,
}

impl Tree {
    /// Builds a tree from raw scanner entries. Entries that are not reachable
    /// from `root` (orphans, cycles) are dropped. `root_path` is the absolute
    /// path of the root entry, e.g. `C:\`.
    pub fn build(raw: Vec<Option<RawEntry>>, root: u32, root_path: PathBuf) -> Tree {
        let n = raw.len();
        assert!((root as usize) < n && raw[root as usize].is_some(), "root entry missing");

        // Children lists in CSR form, indexed by raw id.
        let mut child_count = vec![0u32; n + 1];
        for (id, e) in raw.iter().enumerate() {
            if let Some(e) = e {
                let p = e.parent as usize;
                if id as u32 != root && p < n && p != id && raw[p].as_ref().is_some_and(|p| p.is_dir) {
                    child_count[p] += 1;
                }
            }
        }
        let mut start = vec![0u32; n + 1];
        for i in 0..n {
            start[i + 1] = start[i] + child_count[i];
        }
        let mut fill = start.clone();
        let mut children = vec![0u32; start[n] as usize];
        for (id, e) in raw.iter().enumerate() {
            if let Some(e) = e {
                let p = e.parent as usize;
                if id as u32 != root && p < n && p != id && raw[p].as_ref().is_some_and(|p| p.is_dir) {
                    children[fill[p] as usize] = id as u32;
                    fill[p] += 1;
                }
            }
        }

        // Breadth-first renumbering: every directory's children become contiguous.
        let mut order: Vec<u32> = Vec::with_capacity(n);
        let mut new_parent: Vec<u32> = Vec::with_capacity(n);
        let mut first_child: Vec<u32> = Vec::with_capacity(n);
        let mut counts: Vec<u32> = Vec::with_capacity(n);
        let mut visited = vec![false; n];
        order.push(root);
        new_parent.push(NONE);
        visited[root as usize] = true;
        let mut head = 0usize;
        while head < order.len() {
            let raw_id = order[head] as usize;
            first_child.push(order.len() as u32);
            let mut c = 0;
            for &ch in &children[start[raw_id] as usize..start[raw_id + 1] as usize] {
                if !visited[ch as usize] {
                    visited[ch as usize] = true;
                    order.push(ch);
                    new_parent.push(head as u32);
                    c += 1;
                }
            }
            counts.push(c);
            head += 1;
        }
        drop(children);
        drop(start);
        drop(fill);
        drop(visited);

        let mut raw = raw;
        let mut names = String::new();
        let mut nodes: Vec<Node> = Vec::with_capacity(order.len());
        for (pos, &raw_id) in order.iter().enumerate() {
            let e = raw[raw_id as usize].take().expect("entry visited twice");
            let name_off = names.len() as u32;
            names.push_str(&e.name);
            nodes.push(Node {
                name_off,
                name_len: e.name.len() as u32,
                size: if e.is_dir { 0 } else { e.size },
                files: if e.is_dir { 0 } else { 1 },
                parent: new_parent[pos],
                first_child: first_child[pos],
                child_count: counts[pos],
                flags: if e.is_dir { FLAG_DIR } else { 0 },
            });
        }
        drop(raw);

        // Aggregate sizes bottom-up: children always come after their parent.
        for i in (1..nodes.len()).rev() {
            let (size, files, p) = (nodes[i].size, nodes[i].files, nodes[i].parent as usize);
            nodes[p].size += size;
            nodes[p].files += files;
        }

        // Sort every directory's children by size, largest first, and repair the
        // parent links of the grandchildren that moved with them.
        for i in 0..nodes.len() {
            let (fc, cc) = (nodes[i].first_child as usize, nodes[i].child_count as usize);
            if cc < 2 {
                continue;
            }
            nodes[fc..fc + cc].sort_by(|a, b| {
                b.size.cmp(&a.size).then_with(|| {
                    let an = &names[a.name_off as usize..(a.name_off + a.name_len) as usize];
                    let bn = &names[b.name_off as usize..(b.name_off + b.name_len) as usize];
                    an.cmp(bn)
                })
            });
            for k in fc..fc + cc {
                let (gfc, gcc) = (nodes[k].first_child as usize, nodes[k].child_count as usize);
                for child in &mut nodes[gfc..gfc + gcc] {
                    child.parent = k as u32;
                }
            }
        }

        nodes.shrink_to_fit();
        names.shrink_to_fit();
        Tree { nodes, names, root_path }
    }

    pub fn root(&self) -> u32 {
        0
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn name(&self, id: u32) -> &str {
        let n = &self.nodes[id as usize];
        &self.names[n.name_off as usize..(n.name_off + n.name_len) as usize]
    }

    pub fn size(&self, id: u32) -> u64 {
        self.nodes[id as usize].size
    }

    /// Number of files inside this node (1 for a file).
    pub fn files(&self, id: u32) -> u32 {
        self.nodes[id as usize].files
    }

    pub fn is_dir(&self, id: u32) -> bool {
        self.nodes[id as usize].flags & FLAG_DIR != 0
    }

    pub fn parent(&self, id: u32) -> Option<u32> {
        let p = self.nodes[id as usize].parent;
        (p != NONE).then_some(p)
    }

    /// Live children, largest first.
    pub fn children(&self, id: u32) -> impl Iterator<Item = u32> + '_ {
        let n = &self.nodes[id as usize];
        (n.first_child..n.first_child + n.child_count)
            .filter(move |&c| self.nodes[c as usize].flags & FLAG_DELETED == 0)
    }

    /// Ancestors from the root down to `id` (inclusive).
    pub fn ancestry(&self, id: u32) -> Vec<u32> {
        let mut chain = vec![id];
        let mut cur = id;
        while let Some(p) = self.parent(cur) {
            chain.push(p);
            cur = p;
        }
        chain.reverse();
        chain
    }

    /// Absolute path of a node.
    pub fn path(&self, id: u32) -> PathBuf {
        let mut path = self.root_path.clone();
        for &a in self.ancestry(id).iter().skip(1) {
            path.push(self.name(a));
        }
        path
    }

    /// Marks a node as removed (after it was moved to the Recycle Bin) and
    /// subtracts its size from all ancestors. Siblings are re-sorted, which can
    /// move nodes: the ids in `track` are updated to their new positions.
    pub fn remove(&mut self, id: u32, track: &mut [u32]) {
        if id == self.root() || self.nodes[id as usize].flags & FLAG_DELETED != 0 {
            return;
        }
        let (size, files) = (self.nodes[id as usize].size, self.nodes[id as usize].files);
        let parent = self.parent(id);
        let mut cur = parent;
        while let Some(p) = cur {
            let n = &mut self.nodes[p as usize];
            n.size = n.size.saturating_sub(size);
            n.files = n.files.saturating_sub(files);
            cur = self.parent(p);
        }
        let n = &mut self.nodes[id as usize];
        n.flags |= FLAG_DELETED;
        n.size = 0;
        n.files = 0;
        // Keep siblings sorted by size: bubble the removed node and the shrunken
        // ancestors into place. Moving a node never changes its parent's index.
        self.resort_sibling(id, track);
        let mut cur = parent;
        while let Some(p) = cur {
            let next = self.parent(p);
            self.resort_sibling(p, track);
            cur = next;
        }
    }

    /// Moves a node towards the end of its sibling range while it is smaller than
    /// the next sibling, fixing the parent links of its children and of the
    /// sibling it swaps with.
    fn resort_sibling(&mut self, mut id: u32, track: &mut [u32]) {
        let Some(p) = self.parent(id) else { return };
        let end = self.nodes[p as usize].first_child + self.nodes[p as usize].child_count;
        while id + 1 < end && self.nodes[id as usize].size < self.nodes[id as usize + 1].size {
            self.nodes.swap(id as usize, id as usize + 1);
            for t in track.iter_mut() {
                if *t == id {
                    *t = id + 1;
                } else if *t == id + 1 {
                    *t = id;
                }
            }
            for k in [id, id + 1] {
                let (fc, cc) = (self.nodes[k as usize].first_child, self.nodes[k as usize].child_count);
                for g in fc..fc + cc {
                    self.nodes[g as usize].parent = k;
                }
            }
            id += 1;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn e(parent: u32, name: &str, size: u64, is_dir: bool) -> Option<RawEntry> {
        Some(RawEntry { parent, name: name.into(), size, is_dir })
    }

    pub fn sample() -> Tree {
        // 0 root, 1 a/, 2 b/, 3 a/x (10), 4 a/y (30), 5 b/z (5), 6 top (100), 7 orphan
        let raw = vec![
            e(0, "", 0, true),
            e(0, "a", 0, true),
            e(0, "b", 0, true),
            e(1, "x", 10, false),
            e(1, "y", 30, false),
            e(2, "z", 5, false),
            e(0, "top", 100, false),
            e(99, "orphan", 7, false),
        ];
        Tree::build(raw, 0, PathBuf::from("/r"))
    }

    #[test]
    fn builds_sorted_tree() {
        let t = sample();
        assert_eq!(t.len(), 7);
        assert_eq!(t.size(0), 145);
        assert_eq!(t.files(0), 4);
        let kids: Vec<&str> = t.children(0).map(|c| t.name(c)).collect();
        assert_eq!(kids, ["top", "a", "b"]);
        let a = t.children(0).nth(1).unwrap();
        assert_eq!(t.size(a), 40);
        let akids: Vec<&str> = t.children(a).map(|c| t.name(c)).collect();
        assert_eq!(akids, ["y", "x"]);
        for c in t.children(a) {
            assert_eq!(t.parent(c), Some(a));
        }
        let y = t.children(a).next().unwrap();
        assert_eq!(t.path(y), PathBuf::from("/r/a/y"));
    }

    #[test]
    fn remove_updates_sizes_and_order() {
        let mut t = sample();
        let a = t.children(0).nth(1).unwrap();
        let y = t.children(a).next().unwrap();
        t.remove(y, &mut []);
        assert_eq!(t.size(0), 115);
        assert_eq!(t.files(0), 3);
        // a is now 10 bytes, b is 5: order stays top, a, b
        let kids: Vec<(&str, u64)> = t.children(0).map(|c| (t.name(c), t.size(c))).collect();
        assert_eq!(kids, [("top", 100), ("a", 10), ("b", 5)]);
        let a = t.children(0).nth(1).unwrap();
        let x = t.children(a).next().unwrap();
        let mut track = [a];
        t.remove(x, &mut track);
        assert_eq!(t.name(track[0]), "a");
        let kids: Vec<(&str, u64)> = t.children(0).map(|c| (t.name(c), t.size(c))).collect();
        assert_eq!(kids, [("top", 100), ("b", 5), ("a", 0)]);
        // Parent links stay valid after the reorder.
        for c in t.children(0) {
            for g in t.children(c) {
                assert_eq!(t.parent(g), Some(c));
            }
        }
        let b = t.children(0).nth(1).unwrap();
        let z = t.children(b).next().unwrap();
        assert_eq!(t.path(z), PathBuf::from("/r/b/z"));
    }
}

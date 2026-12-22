//! Geometry of the ring ("sunburst") chart, in the style of DaisyDisk.
//!
//! The chart lives in a 1000x1000 view box. The focused folder is the center
//! disc; each ring outward is one level deeper. Each segment's angle is
//! proportional to its size within its parent.

use crate::tree::Tree;

pub const VIEW: f32 = 1000.0;
const CENTER: f32 = VIEW / 2.0;
pub const CENTER_RADIUS: f32 = 135.0;
const OUTER_RADIUS: f32 = 490.0;
pub const MAX_DEPTH: usize = 6;
const RING_GAP: f32 = 3.0;
/// Segments thinner than this (in radians) are not drawn.
const MIN_ANGLE: f32 = 0.006;
/// Keeps the scene light enough to stay smooth on slow machines.
const MAX_SEGMENTS: usize = 1600;

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub node: u32,
    pub depth: usize,
    pub a0: f32,
    pub a1: f32,
    /// Index of the depth-1 ancestor segment, used for coloring.
    pub branch: usize,
}

pub fn ring_width() -> f32 {
    (OUTER_RADIUS - CENTER_RADIUS) / MAX_DEPTH as f32
}

fn ring_radii(depth: usize) -> (f32, f32) {
    let w = ring_width();
    let inner = CENTER_RADIUS + (depth - 1) as f32 * w + RING_GAP;
    (inner, inner + w - RING_GAP)
}

/// Lays out the segments around `focus`, breadth-first, so that when the
/// segment budget runs out the outermost rings are the ones cut.
pub fn layout(tree: &Tree, focus: u32) -> Vec<Segment> {
    let mut out = Vec::new();
    let total = tree.size(focus);
    if total == 0 {
        return out;
    }
    let full = std::f32::consts::TAU;
    // (node, depth, a0, a1, branch)
    let mut level: Vec<(u32, usize, f32, f32, usize)> = vec![(focus, 0, 0.0, full, 0)];
    for depth in 1..=MAX_DEPTH {
        let mut next = Vec::new();
        for &(node, _, a0, a1, branch) in &level {
            let size = tree.size(node);
            if size == 0 || !tree.is_dir(node) {
                continue;
            }
            let span = a1 - a0;
            let mut start = a0;
            for child in tree.children(node) {
                let csize = tree.size(child);
                let angle = span * (csize as f64 / size as f64) as f32;
                if angle < MIN_ANGLE {
                    break; // children are sorted by size: the rest are smaller
                }
                if out.len() >= MAX_SEGMENTS {
                    return out;
                }
                let b = if depth == 1 { out.len() } else { branch };
                out.push(Segment { node: child, depth, a0: start, a1: start + angle, branch: b });
                next.push((child, depth, start, start + angle, b));
                start += angle;
            }
        }
        level = next;
    }
    out
}

fn point(r: f32, a: f32) -> (f32, f32) {
    (CENTER + r * a.sin(), CENTER - r * a.cos())
}

/// SVG path commands for an annular sector, in view-box coordinates.
pub fn path_commands(seg: &Segment) -> String {
    let (r0, r1) = ring_radii(seg.depth);
    let span = seg.a1 - seg.a0;
    // Small gap between neighbours, but never more than a third of the segment.
    let pad = (0.8 / r1).min(span / 3.0);
    let (a0, a1) = if span >= std::f32::consts::TAU - 0.001 {
        (0.0, std::f32::consts::TAU)
    } else {
        (seg.a0 + pad, seg.a1 - pad)
    };
    if a1 - a0 >= std::f32::consts::TAU - 0.001 {
        // Full ring: an arc cannot start and end at the same point, so draw
        // two half circles for each edge.
        let (ox0, oy0) = point(r1, 0.0);
        let (ox1, oy1) = point(r1, std::f32::consts::PI);
        let (ix0, iy0) = point(r0, 0.0);
        let (ix1, iy1) = point(r0, std::f32::consts::PI);
        return format!(
            "M {ox0:.2} {oy0:.2} A {r1:.2} {r1:.2} 0 1 1 {ox1:.2} {oy1:.2} A {r1:.2} {r1:.2} 0 1 1 {ox0:.2} {oy0:.2} Z \
             M {ix0:.2} {iy0:.2} A {r0:.2} {r0:.2} 0 1 0 {ix1:.2} {iy1:.2} A {r0:.2} {r0:.2} 0 1 0 {ix0:.2} {iy0:.2} Z"
        );
    }
    let large = if a1 - a0 > std::f32::consts::PI { 1 } else { 0 };
    let (x0, y0) = point(r1, a0);
    let (x1, y1) = point(r1, a1);
    let (x2, y2) = point(r0, a1);
    let (x3, y3) = point(r0, a0);
    format!(
        "M {x0:.2} {y0:.2} A {r1:.2} {r1:.2} 0 {large} 1 {x1:.2} {y1:.2} L {x2:.2} {y2:.2} \
         A {r0:.2} {r0:.2} 0 {large} 0 {x3:.2} {y3:.2} Z"
    )
}

/// Where a point of the view box falls.
#[derive(Debug, PartialEq)]
pub enum Hit {
    Center,
    Segment(usize),
    Nothing,
}

pub fn hit_test(segments: &[Segment], x: f32, y: f32) -> Hit {
    let (dx, dy) = (x - CENTER, y - CENTER);
    let r = (dx * dx + dy * dy).sqrt();
    if r <= CENTER_RADIUS {
        return Hit::Center;
    }
    let depth = ((r - CENTER_RADIUS) / ring_width()).floor() as usize + 1;
    if depth > MAX_DEPTH {
        return Hit::Nothing;
    }
    let mut a = dx.atan2(-dy);
    if a < 0.0 {
        a += std::f32::consts::TAU;
    }
    segments
        .iter()
        .position(|s| s.depth == depth && a >= s.a0 && a < s.a1)
        .map_or(Hit::Nothing, Hit::Segment)
}

/// Well separated hues for the first ring (degrees). The biggest folder gets
/// the app's lilac and the next one the ochre of the vulture's legs; the rest
/// keep their distance so neighbouring segments never look alike. No greens:
/// everything stays among the plumage's lilacs, pinks and warm tones.
const HUES: [f32; 10] = [252.0, 38.0, 320.0, 205.0, 345.0, 275.0, 15.0, 230.0, 52.0, 298.0];

/// Color of a segment: the hue comes from its first-ring ancestor; deeper
/// rings get lighter. Files are slightly less saturated than folders.
pub fn color(seg_branch_rank: usize, depth: usize, is_dir: bool, dark: bool) -> (u8, u8, u8) {
    let hue = HUES[seg_branch_rank % HUES.len()];
    let sat = if is_dir { 0.62 } else { 0.42 };
    let base = if dark { 0.50 } else { 0.55 };
    let light = (base + 0.06 * (depth as f32 - 1.0)).min(0.82);
    hsl_to_rgb(hue, sat, light)
}

pub fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to(r), to(g), to(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::tests::sample;

    #[test]
    fn layout_and_hit_test() {
        let t = sample();
        let segs = layout(&t, 0);
        // depth 1: top, a, b ; depth 2: y, x, z
        assert_eq!(segs.iter().filter(|s| s.depth == 1).count(), 3);
        assert_eq!(segs.iter().filter(|s| s.depth == 2).count(), 3);
        let total: f32 = segs.iter().filter(|s| s.depth == 1).map(|s| s.a1 - s.a0).sum();
        assert!((total - std::f32::consts::TAU).abs() < 1e-3);
        // "top" is 100/145 of the circle, starting at 12 o'clock: a point at
        // 3 o'clock in the first ring hits it.
        let r = CENTER_RADIUS + ring_width() / 2.0;
        assert_eq!(hit_test(&segs, CENTER + r, CENTER), Hit::Segment(0));
        assert_eq!(t.name(segs[0].node), "top");
        assert_eq!(hit_test(&segs, CENTER, CENTER), Hit::Center);
        assert_eq!(hit_test(&segs, 0.0, 0.0), Hit::Nothing);
        for s in &segs {
            let cmd = path_commands(s);
            assert!(cmd.starts_with("M ") && cmd.ends_with('Z'));
            assert!(!cmd.contains("NaN"));
        }
    }

    #[test]
    fn full_ring_path() {
        let s = Segment { node: 1, depth: 1, a0: 0.0, a1: std::f32::consts::TAU, branch: 0 };
        assert_eq!(path_commands(&s).matches('A').count(), 4);
    }
}

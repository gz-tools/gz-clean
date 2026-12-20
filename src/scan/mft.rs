//! Reader for the NTFS Master File Table (MFT).
//!
//! Instead of asking Windows for every directory, the MFT (the table where
//! NTFS keeps one record per file) is read sequentially from the raw volume in
//! large chunks. This is how tools like WizTree scan a full disk in seconds.
//! Opening the raw volume (`\\.\C:`) requires administrator rights.
//!
//! The parser is plain Rust over any `Read + Seek` source, so it is tested on
//! NTFS images on any platform.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::{Progress, ScanError};
use crate::tree::{RawEntry, Tree};

const ROOT_RECORD: u32 = 5;
const ATTR_ATTRIBUTE_LIST: u32 = 0x20;
const ATTR_FILE_NAME: u32 = 0x30;
const ATTR_DATA: u32 = 0x80;
const ATTR_END: u32 = 0xFFFF_FFFF;

/// Reads at most this many bytes of the MFT per I/O request.
const CHUNK_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
struct Boot {
    bytes_per_cluster: u64,
    record_size: usize,
    mft_lcn: u64,
}

/// A run of clusters: (first cluster on disk, number of clusters).
type Run = (u64, u64);

#[derive(Default, Clone)]
struct Rec {
    in_use: bool,
    is_dir: bool,
    parent: u32,
    name: Option<String>,
    name_rank: u8,
    size: u64,
}

fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

fn u16_at(b: &[u8], o: usize) -> io::Result<u16> {
    b.get(o..o + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| invalid("record truncated"))
}

fn u32_at(b: &[u8], o: usize) -> io::Result<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
        .ok_or_else(|| invalid("record truncated"))
}

fn u64_at(b: &[u8], o: usize) -> io::Result<u64> {
    b.get(o..o + 8)
        .map(|s| u64::from_le_bytes(s.try_into().unwrap()))
        .ok_or_else(|| invalid("record truncated"))
}

fn parse_boot(sector: &[u8]) -> io::Result<Boot> {
    if sector.get(3..11) != Some(b"NTFS    ") {
        return Err(invalid("not an NTFS volume"));
    }
    let bytes_per_sector = u16_at(sector, 0x0B)? as u64;
    let sectors_per_cluster_raw = sector[0x0D];
    // Values above 0x80 encode the cluster size as a power of two (large clusters).
    let sectors_per_cluster = if sectors_per_cluster_raw > 0x80 {
        1u64 << (256 - sectors_per_cluster_raw as u32)
    } else {
        sectors_per_cluster_raw as u64
    };
    let bytes_per_cluster = bytes_per_sector * sectors_per_cluster;
    let mft_lcn = u64_at(sector, 0x30)?;
    let cpr = sector[0x40] as i8;
    let record_size = if cpr < 0 {
        1usize << (-(cpr as i32)) as u32
    } else {
        cpr as usize * bytes_per_cluster as usize
    };
    if bytes_per_cluster == 0 || !(256..=65536).contains(&record_size) || record_size % 512 != 0 {
        return Err(invalid("unsupported NTFS geometry"));
    }
    Ok(Boot { bytes_per_cluster, record_size, mft_lcn })
}

/// Applies the update sequence array: the last two bytes of every 512-byte
/// block were replaced on disk by a check value; the originals are stored in
/// the array. Returns false when the record is torn or corrupt.
fn apply_fixups(rec: &mut [u8]) -> bool {
    let (Ok(usa_ofs), Ok(usa_count)) = (u16_at(rec, 4), u16_at(rec, 6)) else { return false };
    let (usa_ofs, usa_count) = (usa_ofs as usize, usa_count as usize);
    if usa_count == 0 || usa_ofs + usa_count * 2 > rec.len() || (usa_count - 1) * 512 > rec.len() {
        return false;
    }
    let check = [rec[usa_ofs], rec[usa_ofs + 1]];
    for i in 1..usa_count {
        let end = i * 512;
        if rec[end - 2..end] != check {
            return false;
        }
        rec[end - 2] = rec[usa_ofs + i * 2];
        rec[end - 1] = rec[usa_ofs + i * 2 + 1];
    }
    true
}

/// Decodes the mapping pairs of a non-resident attribute into cluster runs.
/// Sparse runs are skipped.
fn decode_runs(data: &[u8]) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut pos = 0;
    let mut lcn: i64 = 0;
    while pos < data.len() && data[pos] != 0 {
        let header = data[pos];
        let len_size = (header & 0x0F) as usize;
        let off_size = (header >> 4) as usize;
        pos += 1;
        if len_size == 0 || len_size > 8 || off_size > 8 || pos + len_size + off_size > data.len() {
            break;
        }
        let mut length: u64 = 0;
        for i in 0..len_size {
            length |= (data[pos + i] as u64) << (8 * i);
        }
        pos += len_size;
        if off_size == 0 {
            pos += 0; // sparse run: no clusters on disk
            continue;
        }
        let mut offset: i64 = 0;
        for i in 0..off_size {
            offset |= (data[pos + i] as i64) << (8 * i);
        }
        // Sign-extend.
        let shift = 64 - 8 * off_size as u32;
        offset = (offset << shift) >> shift;
        pos += off_size;
        lcn += offset;
        if lcn < 0 {
            break;
        }
        runs.push((lcn as u64, length));
    }
    runs
}

/// One attribute inside a FILE record.
struct Attr<'a> {
    kind: u32,
    non_resident: bool,
    name_len: u8,
    raw: &'a [u8],
}

impl Attr<'_> {
    fn resident_value(&self) -> io::Result<&[u8]> {
        let len = u32_at(self.raw, 0x10)? as usize;
        let off = u16_at(self.raw, 0x14)? as usize;
        self.raw.get(off..off + len).ok_or_else(|| invalid("attribute value out of bounds"))
    }
}

fn attributes(rec: &[u8]) -> impl Iterator<Item = Attr<'_>> {
    let first = u16_at(rec, 0x14).unwrap_or(0) as usize;
    let used = (u32_at(rec, 0x18).unwrap_or(0) as usize).min(rec.len());
    let mut pos = first;
    std::iter::from_fn(move || {
        if pos == 0 || pos + 16 > used {
            return None;
        }
        let kind = u32_at(rec, pos).ok()?;
        if kind == ATTR_END {
            return None;
        }
        let len = u32_at(rec, pos + 4).ok()? as usize;
        if len < 16 || pos + len > used {
            return None;
        }
        let raw = &rec[pos..pos + len];
        pos += len;
        Some(Attr { kind, non_resident: raw[8] != 0, name_len: raw[9], raw })
    })
}

/// Ranks FILE_NAME namespaces: Win32 names are what Explorer shows; DOS 8.3
/// short names are only used when nothing else exists.
fn namespace_rank(ns: u8) -> u8 {
    match ns {
        1 | 3 => 3, // Win32, Win32 & DOS
        0 => 2,     // POSIX
        _ => 1,     // DOS
    }
}

/// Merges the attributes of one FILE record (base or extension) into `rec`.
fn merge_record(buf: &[u8], rec: &mut Rec) {
    for attr in attributes(buf) {
        match attr.kind {
            ATTR_FILE_NAME if !attr.non_resident => {
                let Ok(v) = attr.resident_value() else { continue };
                if v.len() < 0x42 {
                    continue;
                }
                let parent = (u64::from_le_bytes(v[0..8].try_into().unwrap()) & 0x0000_FFFF_FFFF_FFFF) as u32;
                let name_len = v[0x40] as usize;
                let rank = namespace_rank(v[0x41]);
                if rank <= rec.name_rank || v.len() < 0x42 + name_len * 2 {
                    continue;
                }
                let utf16: Vec<u16> =
                    v[0x42..0x42 + name_len * 2].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                rec.name = Some(String::from_utf16_lossy(&utf16));
                rec.name_rank = rank;
                rec.parent = parent;
            }
            ATTR_DATA if attr.name_len == 0 => {
                if attr.non_resident {
                    // Only the first segment (starting VCN 0) holds the sizes.
                    if u64_at(attr.raw, 0x10).unwrap_or(1) == 0 {
                        rec.size = u64_at(attr.raw, 0x30).unwrap_or(0);
                    }
                } else if let Ok(len) = u32_at(attr.raw, 0x10) {
                    rec.size = len as u64;
                }
            }
            _ => {}
        }
    }
}

/// Positioned reads on a raw volume or an image file.
struct Volume<R> {
    inner: R,
}

impl<R: Read + Seek> Volume<R> {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.inner.seek(SeekFrom::Start(offset))?;
        self.inner.read_exact(buf)
    }
}

/// Reads one FILE record of the MFT given the MFT's runs.
fn read_record<R: Read + Seek>(vol: &mut Volume<R>, boot: &Boot, runs: &[Run], index: u64) -> io::Result<Vec<u8>> {
    let mut byte = index * boot.record_size as u64;
    for &(lcn, len) in runs {
        let run_bytes = len * boot.bytes_per_cluster;
        if byte < run_bytes {
            // Read whole clusters so the request stays sector aligned.
            let cluster_off = byte / boot.bytes_per_cluster * boot.bytes_per_cluster;
            let within = (byte - cluster_off) as usize;
            let read_len = ((within + boot.record_size).div_ceil(boot.bytes_per_cluster as usize))
                * boot.bytes_per_cluster as usize;
            let mut buf = vec![0u8; read_len];
            vol.read_at(lcn * boot.bytes_per_cluster + cluster_off, &mut buf)?;
            let mut rec = buf[within..within + boot.record_size].to_vec();
            if !apply_fixups(&mut rec) {
                return Err(invalid("corrupt MFT record"));
            }
            return Ok(rec);
        }
        byte -= run_bytes;
    }
    Err(invalid("MFT record outside of the MFT"))
}

/// Finds the runs and the total size of the MFT's own unnamed $DATA attribute,
/// following an attribute list when the MFT is very fragmented.
fn mft_layout<R: Read + Seek>(vol: &mut Volume<R>, boot: &Boot) -> io::Result<(Vec<Run>, u64)> {
    let mut first = vec![0u8; boot.record_size.max(boot.bytes_per_cluster as usize)];
    vol.read_at(boot.mft_lcn * boot.bytes_per_cluster, &mut first)?;
    let mut rec0 = first[..boot.record_size].to_vec();
    if &rec0[0..4] != b"FILE" || !apply_fixups(&mut rec0) {
        return Err(invalid("MFT record 0 is not valid"));
    }

    let mut segments: Vec<(u64, Vec<Run>)> = Vec::new();
    let mut total = 0u64;
    let mut extension_records = Vec::new();
    collect_data_segments(&rec0, &mut segments, &mut total, Some(&mut extension_records))?;

    if !extension_records.is_empty() {
        let mut runs: Vec<Run> = segments.iter().flat_map(|(_, r)| r.iter().copied()).collect();
        for index in extension_records {
            let rec = read_record(vol, boot, &runs, index)?;
            collect_data_segments(&rec, &mut segments, &mut total, None)?;
            segments.sort_by_key(|(vcn, _)| *vcn);
            runs = segments.iter().flat_map(|(_, r)| r.iter().copied()).collect();
        }
    }
    segments.sort_by_key(|(vcn, _)| *vcn);
    let runs: Vec<Run> = segments.into_iter().flat_map(|(_, r)| r).collect();
    if runs.is_empty() || total == 0 {
        return Err(invalid("MFT has no data"));
    }
    Ok((runs, total))
}

fn collect_data_segments(
    rec: &[u8],
    segments: &mut Vec<(u64, Vec<Run>)>,
    total: &mut u64,
    mut extension_records: Option<&mut Vec<u64>>,
) -> io::Result<()> {
    for attr in attributes(rec) {
        if attr.kind == ATTR_DATA && attr.name_len == 0 && attr.non_resident {
            let start_vcn = u64_at(attr.raw, 0x10)?;
            if start_vcn == 0 {
                *total = u64_at(attr.raw, 0x30)?;
            }
            let map_off = u16_at(attr.raw, 0x20)? as usize;
            if segments.iter().all(|(v, _)| *v != start_vcn) {
                segments.push((start_vcn, decode_runs(attr.raw.get(map_off..).unwrap_or(&[]))));
            }
        } else if attr.kind == ATTR_ATTRIBUTE_LIST && !attr.non_resident {
            if let Some(ext) = extension_records.as_deref_mut() {
                let list = attr.resident_value()?;
                let mut pos = 0;
                while pos + 0x1A <= list.len() {
                    let kind = u32_at(list, pos)?;
                    let len = u16_at(list, pos + 4)? as usize;
                    let record = u64_at(list, pos + 0x10)? & 0x0000_FFFF_FFFF_FFFF;
                    if kind == ATTR_DATA && record != 0 && !ext.contains(&record) {
                        ext.push(record);
                    }
                    if len == 0 {
                        break;
                    }
                    pos += len;
                }
            }
        }
    }
    Ok(())
}

/// Reads every record of the MFT and builds the file tree.
pub fn scan_reader<R: Read + Seek>(reader: R, root_path: PathBuf, progress: &Progress) -> Result<Tree, ScanError> {
    let mut vol = Volume { inner: reader };
    let mut sector = vec![0u8; 4096];
    vol.read_at(0, &mut sector)?;
    let boot = parse_boot(&sector)?;
    let (runs, mft_size) = mft_layout(&mut vol, &boot)?;
    let record_count = (mft_size / boot.record_size as u64) as usize;
    if record_count > u32::MAX as usize - 1 {
        return Err(invalid("MFT too large").into());
    }
    let mut recs: Vec<Rec> = vec![Rec::default(); record_count];

    let chunk_clusters = (CHUNK_BYTES / boot.bytes_per_cluster).max(1);
    let mut buf = Vec::new();
    let mut index: usize = 0;
    'runs: for &(lcn, len) in &runs {
        let mut done = 0u64;
        while done < len {
            if progress.cancelled() {
                return Err(ScanError::Cancelled);
            }
            let n = chunk_clusters.min(len - done);
            buf.resize((n * boot.bytes_per_cluster) as usize, 0);
            vol.read_at((lcn + done) * boot.bytes_per_cluster, &mut buf)?;
            done += n;
            let (mut files, mut bytes) = (0u64, 0u64);
            for chunk in buf.chunks_exact_mut(boot.record_size) {
                if index >= record_count {
                    break 'runs;
                }
                let this = index;
                index += 1;
                if &chunk[0..4] != b"FILE" || !apply_fixups(chunk) {
                    continue;
                }
                let flags = u16_at(chunk, 0x16).unwrap_or(0);
                if flags & 1 == 0 {
                    continue; // deleted record
                }
                let base = (u64_at(chunk, 0x20).unwrap_or(0) & 0x0000_FFFF_FFFF_FFFF) as usize;
                let target = if base != 0 && base < record_count { base } else { this };
                let rec = &mut recs[target];
                if target == this {
                    rec.in_use = true;
                    rec.is_dir = flags & 2 != 0;
                }
                let before = rec.size;
                merge_record(chunk, rec);
                if !rec.is_dir && target == this {
                    files += 1;
                }
                bytes += rec.size.saturating_sub(before);
            }
            progress.add(files, bytes);
        }
    }

    let mut raw: Vec<Option<RawEntry>> = Vec::with_capacity(record_count);
    for (i, rec) in recs.into_iter().enumerate() {
        let keep = rec.in_use && (rec.name.is_some() || i == ROOT_RECORD as usize);
        raw.push(keep.then(|| RawEntry {
            parent: rec.parent,
            name: rec.name.unwrap_or_default(),
            size: rec.size,
            is_dir: rec.is_dir,
        }));
    }
    if raw.get(ROOT_RECORD as usize).is_none_or(|r| r.is_none()) {
        return Err(invalid("root directory record missing").into());
    }
    Ok(Tree::build(raw, ROOT_RECORD, root_path))
}

/// Scans a whole NTFS volume through its raw device path (`\\.\C:`).
#[cfg(windows)]
pub fn scan_volume(device: &Path, root_path: PathBuf, progress: &Progress) -> Result<Tree, ScanError> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(device)?;
    scan_reader(file, root_path, progress)
}

#[cfg(not(windows))]
pub fn scan_volume(_device: &Path, _root_path: PathBuf, _progress: &Progress) -> Result<Tree, ScanError> {
    Err(ScanError::Io(io::Error::new(io::ErrorKind::Unsupported, "MFT scan is Windows only")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_runs() {
        // 0x21: 1 length byte, 2 offset bytes. Second run goes backwards.
        let data = [0x21, 0x10, 0x00, 0x01, 0x21, 0x08, 0x00, 0xFF, 0x01, 0x05, 0x00];
        let runs = decode_runs(&data);
        assert_eq!(runs, vec![(0x100, 0x10), (0x100 - 0x100, 8)]);
    }

    #[test]
    fn fixups_roundtrip() {
        let mut rec = vec![0u8; 1024];
        rec[0..4].copy_from_slice(b"FILE");
        rec[4] = 0x30; // usa offset
        rec[6] = 3; // usa count (check + 2 blocks)
        rec[0x30] = 0xAB;
        rec[0x31] = 0xCD;
        rec[0x32] = 1;
        rec[0x33] = 2;
        rec[0x34] = 3;
        rec[0x35] = 4;
        rec[510] = 0xAB;
        rec[511] = 0xCD;
        rec[1022] = 0xAB;
        rec[1023] = 0xCD;
        assert!(apply_fixups(&mut rec));
        assert_eq!(&rec[510..512], &[1, 2]);
        assert_eq!(&rec[1022..1024], &[3, 4]);
        rec[510] = 0;
        rec[0x30] = 0;
        assert!(!apply_fixups(&mut rec));
    }

    /// Set `GZ_NTFS_IMAGE` to an NTFS image built by `scripts/make-ntfs-image.sh`.
    #[test]
    fn scans_ntfs_image() {
        let Ok(path) = std::env::var("GZ_NTFS_IMAGE") else { return };
        let file = std::fs::File::open(&path).unwrap();
        let progress = Progress::default();
        let tree = scan_reader(std::io::BufReader::new(file), PathBuf::from("X:\\"), &progress).unwrap();
        let find = |parent: u32, name: &str| tree.children(parent).find(|&c| tree.name(c) == name);
        let docs = find(0, "docs").expect("docs folder");
        let big = find(docs, "big.bin").expect("big file");
        assert_eq!(tree.size(big), 5 * 1024 * 1024);
        let small = find(docs, "small.txt").expect("small file");
        assert_eq!(tree.size(small), 12);
        let deep = find(docs, "a").and_then(|a| find(a, "b")).and_then(|b| find(b, "c")).expect("deep dir");
        assert_eq!(tree.files(deep), 1);
        let many = find(0, "many").expect("many");
        assert_eq!(tree.files(many), 3000);
        assert_eq!(tree.size(many), 3000 * 100);
        let long = find(0, "Nombre largo con espacios y ñ.txt").expect("unicode name");
        assert_eq!(tree.size(long), 3);
        assert!(find(0, "$MFT").is_some());
        assert!(tree.size(0) > 5 * 1024 * 1024);
    }
}

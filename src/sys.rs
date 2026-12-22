//! Thin wrappers over the Windows APIs gz-clean needs. Every function has a
//! non-Windows fallback so the UI can be developed and tested elsewhere.

use std::io;
use std::path::{Path, PathBuf};

/// A decoded icon, ready to become a `slint::Image` on the UI thread.
#[derive(Clone)]
pub struct IconData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Drive {
    /// Root path, e.g. `C:\`.
    pub root: String,
    pub label: String,
    pub filesystem: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

/// Opens Explorer with `path` selected.
pub fn reveal(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let target = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
}

/// Opens a web page in the default browser.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        unsafe {
            ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Paints Windows' title bar (caption, its text and the window border) so it
/// matches the lilac frame of the app. Only Windows 11 honours it; older
/// versions ignore the request and keep their own title bar.
pub fn tint_title_bar(hwnd: isize, caption: (u8, u8, u8), text: (u8, u8, u8)) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{COLORREF, HWND};
        use windows::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
        };
        let colorref = |(r, g, b): (u8, u8, u8)| COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16);
        let hwnd = HWND(hwnd as *mut _);
        for (attr, color) in [
            (DWMWA_CAPTION_COLOR, colorref(caption)),
            (DWMWA_BORDER_COLOR, colorref(caption)),
            (DWMWA_TEXT_COLOR, colorref(text)),
        ] {
            unsafe {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    attr,
                    &color as *const COLORREF as *const _,
                    std::mem::size_of::<COLORREF>() as u32,
                );
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, caption, text);
    }
}

/// Moves files and folders to the Recycle Bin. Windows asks the user before
/// permanently deleting something too large for the Recycle Bin.
pub fn recycle(paths: &[PathBuf]) -> io::Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::{
            SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
            FO_DELETE, SHFILEOPSTRUCTW,
        };
        // Double-NUL terminated list of absolute paths.
        let mut from: Vec<u16> = Vec::new();
        for p in paths {
            from.extend(p.as_os_str().to_string_lossy().encode_utf16());
            from.push(0);
        }
        from.push(0);
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(from.as_ptr()),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING).0 as u16,
            ..Default::default()
        };
        let code = unsafe { SHFileOperationW(&mut op) };
        if code != 0 {
            return Err(io::Error::other(format!("{} {code:#x}", crate::i18n::tx("Windows error", "error de Windows"))));
        }
        if op.fAnyOperationsAborted.as_bool() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, crate::i18n::tx("cancelled", "cancelado")));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        for p in paths {
            if p.is_dir() {
                std::fs::remove_dir_all(p)?;
            } else {
                std::fs::remove_file(p)?;
            }
        }
        Ok(())
    }
}

/// Size of all Recycle Bins and number of items in them.
pub fn recycle_bin_size() -> (u64, u64) {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
        let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        if unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_ok() {
            return (info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64);
        }
        (0, 0)
    }
    #[cfg(not(windows))]
    {
        (0, 0)
    }
}

pub fn empty_recycle_bin() -> io::Result<()> {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
        unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) }
            .map_err(|e| io::Error::other(e.to_string()))
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
const DRIVE_REMOVABLE: u32 = 2;

/// Root paths of the fixed and removable drives, in order, without asking the
/// drives themselves: some may be empty or not answer.
pub fn drive_roots() -> Vec<String> {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
        const DRIVE_FIXED: u32 = 3;
        let mask = unsafe { GetLogicalDrives() };
        let mut out = Vec::new();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let root = format!("{}:\\", (b'A' + i as u8) as char);
            let w = wide(&root);
            let kind = unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) };
            if kind != DRIVE_FIXED && kind != DRIVE_REMOVABLE {
                continue;
            }
            out.push(root);
        }
        out
    }
    #[cfg(not(windows))]
    {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        vec![home.to_string_lossy().into_owned()]
    }
}

/// Name and usage of a drive, or `None` if there is nothing in it (empty card
/// reader, locked BitLocker volume...). An empty reader can take 10 seconds to
/// say so: never call this on the UI thread.
pub fn drive(root: &str) -> Option<Drive> {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW};
        let w = wide(root);
        let (mut free, mut total) = (0u64, 0u64);
        unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), None, Some(&mut total), Some(&mut free)) }.ok()?;
        let mut label = [0u16; 261];
        let mut fs = [0u16; 261];
        let _ =
            unsafe { GetVolumeInformationW(PCWSTR(w.as_ptr()), Some(&mut label), None, None, None, Some(&mut fs)) };
        let s = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]);
        Some(Drive {
            root: root.into(),
            label: s(&label),
            filesystem: s(&fs),
            total,
            free,
            removable: unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) } == DRIVE_REMOVABLE,
        })
    }
    #[cfg(not(windows))]
    {
        Some(Drive {
            root: root.into(),
            label: "Home".into(),
            filesystem: "ext4".into(),
            total: 512 * 1024 * 1024 * 1024,
            free: 200 * 1024 * 1024 * 1024,
            removable: false,
        })
    }
}

/// Lets the user pick a folder.
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        rfd::FileDialog::new().set_title(title).pick_folder()
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        std::env::var_os("GZ_PICK_FOLDER").map(PathBuf::from).or_else(dirs::home_dir)
    }
}

/// Extracts the icon at `index` of an `.exe`, `.dll` or `.ico` file.
pub fn extract_icon(path: &Path, index: i32) -> Option<IconData> {
    #[cfg(windows)]
    {
        win_icon::extract(path, index)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, index);
        None
    }
}

#[cfg(windows)]
mod win_icon {
    use super::{wide, IconData};
    use std::path::Path;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
    };
    use windows::Win32::UI::Shell::ExtractIconExW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    pub fn extract(path: &Path, index: i32) -> Option<IconData> {
        let w = wide(&path.to_string_lossy());
        let mut large = HICON::default();
        let n = unsafe { ExtractIconExW(PCWSTR(w.as_ptr()), index, Some(&mut large), None, 1) };
        if n == 0 || large.is_invalid() {
            return None;
        }
        let data = unsafe { to_rgba(large) };
        unsafe {
            let _ = DestroyIcon(large);
        }
        data
    }

    unsafe fn bitmap_bits(bmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
        let mut info = BITMAP::default();
        if GetObjectW(HGDIOBJ(bmp.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as *mut _)) == 0
        {
            return None;
        }
        let (w, h) = (info.bmWidth.max(0) as u32, info.bmHeight.unsigned_abs());
        if w == 0 || h == 0 || w > 512 || h > 512 {
            return None;
        }
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, bmp, 0, h, Some(buf.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        (lines != 0).then_some((w, h, buf))
    }

    unsafe fn to_rgba(icon: HICON) -> Option<IconData> {
        let mut ii = ICONINFO::default();
        GetIconInfo(icon, &mut ii).ok()?;
        let color = if ii.hbmColor.is_invalid() { None } else { bitmap_bits(ii.hbmColor) };
        let mask = if ii.hbmMask.is_invalid() { None } else { bitmap_bits(ii.hbmMask) };
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
        }
        let (w, h, mut bgra) = color?;
        let has_alpha = bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
        for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            px.swap(0, 2); // BGRA -> RGBA
            if !has_alpha {
                // Old-style icon: transparency comes from the AND mask.
                let transparent = mask.as_ref().is_some_and(|(mw, _, m)| {
                    let (x, y) = (i as u32 % w, i as u32 / w);
                    m.get(((y * mw + x) * 4) as usize).is_some_and(|&v| v != 0)
                });
                px[3] = if transparent { 0 } else { 255 };
            }
        }
        Some(IconData { width: w, height: h, rgba: bgra })
    }
}

/// Outcome of asking Windows for a restore point.
pub enum RestorePoint {
    Created,
    Failed(String),
}

/// Creates a System Restore point before changes are made. This can take a
/// while (10-60 s). Fails when System Protection is turned off.
pub fn create_restore_point(description: &str) -> RestorePoint {
    #[cfg(windows)]
    {
        use windows::Win32::System::Restore::{
            SRSetRestorePointW, APPLICATION_UNINSTALL, BEGIN_SYSTEM_CHANGE, END_SYSTEM_CHANGE, RESTOREPOINTINFOW,
            STATEMGRSTATUS,
        };
        let mut info = RESTOREPOINTINFOW {
            dwEventType: BEGIN_SYSTEM_CHANGE,
            dwRestorePtType: APPLICATION_UNINSTALL,
            llSequenceNumber: 0,
            szDescription: [0; 256],
        };
        for (i, c) in description.encode_utf16().take(255).enumerate() {
            info.szDescription[i] = c;
        }
        let mut status = STATEMGRSTATUS::default();
        let ok = unsafe { SRSetRestorePointW(&info, &mut status) }.as_bool();
        if !ok {
            let code = { status.nStatus }.0;
            return RestorePoint::Failed(format!("error {code}"));
        }
        info.dwEventType = END_SYSTEM_CHANGE;
        info.llSequenceNumber = status.llSequenceNumber;
        let _ = unsafe { SRSetRestorePointW(&info, &mut status) };
        RestorePoint::Created
    }
    #[cfg(not(windows))]
    {
        let _ = description;
        RestorePoint::Failed("not supported on this platform".into())
    }
}

/// Splits a Windows `DisplayIcon`-style value (`"C:\a b\app.exe",0`) into path and index.
pub fn parse_icon_location(value: &str) -> Option<(PathBuf, i32)> {
    let v = value.trim();
    if v.is_empty() {
        return None;
    }
    let (path, index) = match v.rfind(',') {
        Some(pos) if v[pos + 1..].trim().parse::<i32>().is_ok() => {
            (&v[..pos], v[pos + 1..].trim().parse::<i32>().unwrap())
        }
        _ => (v, 0),
    };
    let path = path.trim().trim_matches('"');
    let expanded = expand_env(path);
    Some((PathBuf::from(expanded), index))
}

/// Expands `%VAR%` references using the process environment.
pub fn expand_env(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(val) if !name.is_empty() => out.push_str(&val),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_locations() {
        assert_eq!(
            parse_icon_location("\"C:\\Program Files\\App\\app.exe\",0"),
            Some((PathBuf::from("C:\\Program Files\\App\\app.exe"), 0))
        );
        assert_eq!(parse_icon_location("C:\\x\\y.ico"), Some((PathBuf::from("C:\\x\\y.ico"), 0)));
        assert_eq!(parse_icon_location("C:\\x\\y.dll,-101"), Some((PathBuf::from("C:\\x\\y.dll"), -101)));
        assert_eq!(parse_icon_location("  "), None);
    }

    #[test]
    fn env_expansion() {
        std::env::set_var("GZ_TEST_VAR", "abc");
        assert_eq!(expand_env("%GZ_TEST_VAR%\\x"), "abc\\x");
        assert_eq!(expand_env("%NOPE_NOT_SET%\\x"), "%NOPE_NOT_SET%\\x");
        assert_eq!(expand_env("50% off"), "50% off");
    }
}

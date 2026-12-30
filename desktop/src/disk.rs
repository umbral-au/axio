// File handles stay local to this process. In particular, a Windows junction
// or alternate data stream must not expand a project's readable surface.
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
#[cfg(windows)]
use std::os::windows::{
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::{
    fs::{File, Metadata, OpenOptions},
    io,
    path::Path,
};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::*;

pub fn windows_name(name: &str) -> bool {
    if name.contains([':', '\\', '/', '<', '>', '"', '|', '?', '*']) || name.ends_with([' ', '.']) {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
}
pub fn plain(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
    }
    #[cfg(unix)]
    {
        !meta.is_symlink()
    }
}
pub fn read(path: &Path) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    o.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    #[cfg(windows)]
    o.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    let file = o.open(path)?;
    let meta = file.metadata()?;
    if !plain(&meta) {
        return Err(io::Error::other("Refused linked file."));
    }
    // Check the opened handle so a replacement between listing and opening
    // cannot turn an ordinary file into an alias for another file.
    if meta.is_file() {
        #[cfg(unix)]
        let links = meta.nlink();
        #[cfg(windows)]
        let links = info(&file)?.2;
        if links != 1 {
            return Err(io::Error::other("Refused hard-linked file."));
        }
    }
    Ok(file)
}
pub fn create(path: &Path) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    o.mode(0o600);
    o.open(path)
}
// Unlike std's rename, never replace a file at the destination, even one that
// appeared after the caller checked. A move to another volume also fails.
pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let moved = {
        use std::os::windows::ffi::OsStrExt;
        let wide =
            |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
        let (from, to) = (wide(from), wide(to));
        // SAFETY: both paths are NUL-terminated and live through the call.
        unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) != 0 }
    };
    #[cfg(unix)]
    let moved = {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let from = CString::new(from.as_os_str().as_bytes())?;
        let to = CString::new(to.as_os_str().as_bytes())?;
        // SAFETY: both paths are NUL-terminated and live through the call.
        #[cfg(target_os = "macos")]
        let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
        // SAFETY: as above.
        #[cfg(not(target_os = "macos"))]
        let result = unsafe {
            libc::renameat2(
                libc::AT_FDCWD,
                from.as_ptr(),
                libc::AT_FDCWD,
                to.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        result == 0
    };
    if moved {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
/// Where an open file or folder is now, whatever happened to its path.
#[cfg(target_os = "macos")]
pub fn place(file: &File) -> Option<std::path::PathBuf> {
    use std::{ffi::OsStr, os::fd::AsRawFd, os::unix::ffi::OsStrExt};
    let mut path = [0_u8; libc::PATH_MAX as usize];
    // SAFETY: the call writes at most PATH_MAX bytes and ends them with NUL.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, path.as_mut_ptr()) } == -1 {
        return None;
    }
    let end = path.iter().position(|b| *b == 0)?;
    Some(OsStr::from_bytes(&path[..end]).into())
}
#[cfg(windows)]
pub fn info(file: &File) -> io::Result<(u64, u64, u32)> {
    let mut out = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns this handle and the output lives through the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut out) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        out.dwVolumeSerialNumber.into(),
        (u64::from(out.nFileIndexHigh) << 32) | u64::from(out.nFileIndexLow),
        out.nNumberOfLinks,
    ))
}
pub fn single(_path: &Path, m: &Metadata) -> bool {
    #[cfg(unix)]
    {
        m.is_file() && m.nlink() == 1
    }
    #[cfg(windows)]
    {
        m.is_file()
            && plain(m)
            && read(_path)
                .and_then(|f| f.metadata())
                .is_ok_and(|m| m.is_file())
    }
}

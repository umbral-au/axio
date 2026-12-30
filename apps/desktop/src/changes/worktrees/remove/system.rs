//! What only the system knows about a folder: who works in it and whether it
//! is on this computer.
use std::path::Path;

/// The programs whose working directory is `folder` or below it. An error
/// means that the system does not say. Programs of other accounts are never
/// among them.
pub fn programs(folder: &Path) -> Result<Vec<String>, ()> {
    // Git runs for a moment whenever something looks at a repository, so only
    // a program that is still there a little later counts.
    let mut found = working_in(folder)?;
    for _ in 0..3 {
        if found.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        found = working_in(folder)?;
    }
    Ok(found)
}

#[cfg(target_os = "macos")]
fn working_in(folder: &Path) -> Result<Vec<String>, ()> {
    use std::{ffi::CStr, mem, os::unix::ffi::OsStrExt};
    // SAFETY: without a buffer the call only returns how many there are.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    // Some may start before the second call.
    let mut pids = vec![0; usize::try_from(count).map_err(drop)? + 256];
    let size = (pids.len() * mem::size_of::<libc::c_int>()) as libc::c_int;
    // SAFETY: the buffer has the size given and lives through the call.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size) };
    pids.truncate(usize::try_from(count).map_err(drop)?);
    let (mut found, mut own) = (Vec::new(), false);
    for pid in pids {
        // SAFETY: all zeros is a valid value of this plain structure.
        let mut info: libc::proc_vnodepathinfo = unsafe { mem::zeroed() };
        let size = mem::size_of_val(&info) as libc::c_int;
        let out = (&raw mut info).cast();
        // SAFETY: the structure has the size given and lives through the call.
        let read = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDVNODEPATHINFO, 0, out, size) };
        if read != size {
            continue;
        }
        own |= pid.cast_unsigned() == std::process::id();
        // SAFETY: the kernel ends the path with NUL inside this buffer.
        let path = unsafe { CStr::from_ptr((&raw const info.pvi_cdir.vip_path).cast()) };
        if Path::new(std::ffi::OsStr::from_bytes(path.to_bytes())).starts_with(folder) {
            let mut name = [0_u8; 64];
            // SAFETY: the buffer has the size given and lives through the call.
            let length = unsafe { libc::proc_name(pid, name.as_mut_ptr().cast(), 64) };
            let name = &name[..usize::try_from(length).unwrap_or(0).min(64)];
            found.push(named(&String::from_utf8_lossy(name), pid.cast_unsigned()));
        }
    }
    // A system that does not even show this program shows nothing.
    own.then_some(found).ok_or(())
}

#[cfg(target_os = "linux")]
fn working_in(folder: &Path) -> Result<Vec<String>, ()> {
    let (mut found, mut own) = (Vec::new(), false);
    for entry in std::fs::read_dir("/proc").map_err(drop)?.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        let Ok(path) = std::fs::read_link(entry.path().join("cwd")) else {
            continue;
        };
        own |= pid == std::process::id();
        if path.starts_with(folder) {
            let name = std::fs::read(entry.path().join("comm")).unwrap_or_default();
            found.push(named(String::from_utf8_lossy(&name).trim_end(), pid));
        }
    }
    own.then_some(found).ok_or(())
}

#[cfg(windows)]
fn working_in(_folder: &Path) -> Result<Vec<String>, ()> {
    Err(())
}

#[cfg(unix)]
fn named(name: &str, pid: u32) -> String {
    let name = if name.is_empty() { "a program" } else { name };
    format!("{name} (process {pid})")
}

/// Whether a folder may be on another computer. Its files could then change
/// without this computer noticing.
#[cfg(unix)]
pub fn remote(folder: &Path) -> bool {
    use std::{ffi::CString, mem, os::unix::ffi::OsStrExt};
    let Ok(path) = CString::new(folder.as_os_str().as_bytes()) else {
        return true;
    };
    // SAFETY: all zeros is a valid value of this plain structure.
    let mut disk: libc::statfs = unsafe { mem::zeroed() };
    // SAFETY: the path ends in NUL and both live through the call.
    if unsafe { libc::statfs(path.as_ptr(), &raw mut disk) } != 0 {
        return true;
    }
    #[cfg(target_os = "macos")]
    return disk.f_flags & libc::MNT_LOCAL.cast_unsigned() == 0;
    #[cfg(not(target_os = "macos"))]
    return shared(disk.f_type as u64 & 0xffff_ffff);
}

// NFS, SMB in three versions, AFS, Coda, Ceph, 9P and FUSE, which also shows
// folders of other computers.
#[cfg(all(unix, any(test, not(target_os = "macos"))))]
fn shared(kind: u64) -> bool {
    [
        0x6969,
        0x517b,
        0xff53_4d42,
        0xfe53_4d42,
        0x5346_414f,
        0x7375_7245,
        0x00c3_6400,
        0x0102_1997,
        0x6573_5546,
    ]
    .contains(&kind)
}

#[cfg(windows)]
pub fn remote(folder: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    const DRIVE_REMOTE: u32 = 4;
    let root = folder.ancestors().last().unwrap_or(folder);
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the path ends in NUL and lives through the call.
    let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
    kind == DRIVE_REMOTE
}

#[cfg(all(unix, test))]
#[test]
fn a_disk_of_this_computer_is_not_a_share() {
    assert!(!remote(&std::env::temp_dir()));
    assert!(remote(Path::new("/no/such/folder")));
    for (kind, share) in [(0x6969, true), (0xfe53_4d42, true), (0xef53, false)] {
        assert_eq!(shared(kind), share, "{kind:x}");
    }
}

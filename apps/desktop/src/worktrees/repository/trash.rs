//! Moves a folder to the Trash. That is one move on the same disk, so nothing
//! is copied or deleted, and what a program still writes into a file that it
//! holds open arrives there too. Where that is not possible the folder stays.
use axio_files::identity::identity;
#[cfg(target_os = "macos")]
use axio_files::identity::number;
use std::path::{Path, PathBuf};

/// The disk of a folder and its number there. A move keeps both.
pub type Identity = (u64, u64);

/// Where folders go.
#[derive(Clone, Debug)]
pub enum Trash {
    /// The user's own.
    System,
    /// Just a folder, for tests and trials.
    #[cfg(any(test, feature = "window-trial"))]
    Folder(PathBuf),
}

impl Trash {
    /// The user's own, or the one that a trial brings.
    pub fn of_the_user() -> Self {
        #[cfg(feature = "window-trial")]
        if let Some(folder) = std::env::var_os("AXIO_TRIAL_TRASH") {
            return Self::Folder(folder.into());
        }
        Self::System
    }

    /// Moves the folder that `which` stands for, or says what happened to it
    /// instead. Something else can take its place at any time, so what has
    /// arrived is looked at once more.
    pub fn take(&self, folder: &Path, which: Identity) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        let open = crate::disk::read(folder).ok();
        let there = self.put(folder).map_err(|why| {
            format!("The folder could not go to the Trash, so nothing was removed. {why}")
        })?;
        if identity(&there) == Some(which) {
            return Ok(());
        }
        // macOS can keep a program from looking into the Trash. It still says
        // where a folder is that is open here.
        #[cfg(target_os = "macos")]
        if there.symlink_metadata().is_err()
            && open.is_some_and(|open| went(&open, which, folder, &there))
        {
            return Ok(());
        }
        Err(match self.back(&there, folder) {
            Ok(()) => "Another folder took its place at the last moment. That one is back there, and nothing was removed. Refresh the list and look again.".into(),
            Err(_) => format!(
                "Another folder may have gone to the Trash instead, because something changed at the last moment. Look there for {}.",
                there.file_name().unwrap_or_default().to_string_lossy()
            ),
        })
    }

    /// Moves whatever is at `folder` and returns where it is now.
    fn put(&self, folder: &Path) -> Result<PathBuf, String> {
        match self {
            Self::System => {
                #[cfg(any(test, feature = "window-trial"))]
                assert!(on_a_test_machine(), "a test reached for the real Trash");
                system(folder)
            }
            #[cfg(any(test, feature = "window-trial"))]
            Self::Folder(trash) => {
                let said = |e: std::io::Error| e.to_string();
                let count = std::fs::read_dir(trash).map_err(said)?.count();
                let name = folder.file_name().unwrap_or_default().to_string_lossy();
                let to = trash.join(format!("{count} {name}"));
                crate::disk::move_new(folder, &to).map_err(said)?;
                Ok(to)
            }
        }
    }

    fn back(&self, there: &Path, folder: &Path) -> std::io::Result<()> {
        crate::disk::move_new(there, folder)?;
        #[cfg(all(unix, not(target_os = "macos")))]
        if matches!(self, Self::System) {
            desktop::forget(there);
        }
        Ok(())
    }
}

/// Whether an open folder is the one that `which` stands for and has gone from
/// `folder` to `there`.
#[cfg(target_os = "macos")]
fn went(open: &std::fs::File, which: Identity, folder: &Path, there: &Path) -> bool {
    number(open) == Some(which)
        && crate::disk::place(open).is_some_and(|now| now != folder && same_end(&now, there))
}

/// Whether two paths have the same folder and name at their end.
#[cfg(target_os = "macos")]
fn same_end(a: &Path, b: &Path) -> bool {
    let end = |path: &Path| {
        let parts: Vec<_> = path.iter().rev().take(2).map(ToOwned::to_owned).collect();
        parts
    };
    end(a) == end(b)
}

/// Whether a test may use the real Trash, because nobody owns this computer.
#[cfg(any(test, feature = "window-trial"))]
fn on_a_test_machine() -> bool {
    std::env::var_os("CI").is_some()
}

#[cfg(any(test, feature = "window-trial"))]
pub(crate) fn check_trash_guard() {
    // Even without the guard, a path containing NUL cannot reach the system.
    let panic = std::panic::catch_unwind(|| Trash::System.take(Path::new("invalid\0"), (0, 0)))
        .expect_err("the system Trash was not guarded");
    assert_eq!(
        panic.downcast_ref::<&str>().copied(),
        Some("a test reached for the real Trash")
    );
}

#[test]
fn the_system_trash_is_guarded_outside_ci() {
    const CHILD: &str = "AXIO_TEST_TRASH_GUARD";
    if std::env::var_os(CHILD).is_some() {
        check_trash_guard();
        return;
    }
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "changes::worktrees::trash::the_system_trash_is_guarded_outside_ci",
        ])
        .env_remove("CI")
        .env_remove("AXIO_TRIAL_TRASH")
        .env(CHILD, "1")
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success() && out.contains("1 passed;"), "{run:?}");
}

#[cfg(axio_appkit)]
fn system(folder: &Path) -> Result<PathBuf, String> {
    use std::ffi::{CString, OsStr};
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn axio_trash(path: *const libc::c_char, said: *mut libc::c_char, size: usize) -> bool;
    }
    let path = CString::new(folder.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    let mut said = [0_u8; 4096];
    // SAFETY: the path ends in NUL, the buffer has the size given, and both
    // live through the call.
    let moved = unsafe { axio_trash(path.as_ptr(), said.as_mut_ptr().cast(), said.len()) };
    let end = said.iter().position(|b| *b == 0).unwrap_or(said.len());
    if moved {
        return Ok(OsStr::from_bytes(&said[..end]).into());
    }
    let why = String::from_utf8_lossy(&said[..end]);
    let hidden = crate::agent::review_text::hidden;
    Err(why.chars().filter(|c| !hidden(*c)).collect())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn system(folder: &Path) -> Result<PathBuf, String> {
    use std::io;
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let data = data.filter(|data| data.is_absolute()).or_else(|| {
        let home = std::env::home_dir()?;
        Some(home.join(".local/share"))
    });
    let home = data.map(|data| data.join("Trash"));
    desktop::put(folder, home.as_deref()).map_err(|e| match e.kind() {
        io::ErrorKind::CrossesDevices => "This disk has no Trash that Axio can use.".into(),
        _ => e.to_string(),
    })
}

/// A portable build for macOS has none of the system's own code.
#[cfg(all(target_os = "macos", not(axio_appkit)))]
fn system(_folder: &Path) -> Result<PathBuf, String> {
    Err("This build of Axio can’t reach the Trash.".into())
}

#[cfg(windows)]
fn system(_folder: &Path) -> Result<PathBuf, String> {
    Err(super::remove::MISSING.unwrap_or_default().into())
}

/// The Trash of Linux desktops, as freedesktop.org describes it. The folder
/// goes to `files`, and a note in `info` says where it was.
#[cfg(all(unix, any(test, not(target_os = "macos"))))]
mod desktop {
    use std::fs::{self, DirBuilder};
    use std::io::{self, ErrorKind, Write};
    use std::os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt},
    };
    use std::path::{Path, PathBuf};

    /// The Trash for a folder, and the place of the folder as a note there
    /// gives it. It is on the disk of the folder: `home` if that one is, or
    /// else one at the top of the disk.
    pub fn place(folder: &Path, home: Option<&Path>) -> io::Result<(PathBuf, PathBuf)> {
        let disk = |path: &Path| path.metadata().map(|meta| meta.dev());
        let own = disk(folder)?;
        let same = |path: &&Path| disk(path).is_ok_and(|disk| disk == own);
        // A folder that is the top of a disk itself can't be moved.
        let top = folder.ancestors().skip(1).take_while(same).last();
        let top = top.ok_or(ErrorKind::CrossesDevices)?;
        // It may not be there yet, but it will be on the disk around it.
        let around = |home: &Path| {
            home.ancestors()
                .find(|p| p.exists())
                .is_some_and(|p| same(&p))
        };
        if let Some(home) = home.filter(|home| around(home)) {
            return Ok((home.to_owned(), folder.to_owned()));
        }
        let was = folder.strip_prefix(top).unwrap_or(folder);
        Ok((top.join(format!(".Trash-{}", user())), was.to_owned()))
    }

    pub fn user() -> u32 {
        // SAFETY: the call has no conditions and cannot fail.
        unsafe { libc::geteuid() }
    }

    /// Returns where the folder is now.
    pub fn put(folder: &Path, home: Option<&Path>) -> io::Result<PathBuf> {
        let (trash, was) = place(folder, home)?;
        // Not everyone may write at the top of a disk.
        let made = make(&trash);
        made.map_err(|e| match was.is_relative() {
            true => ErrorKind::CrossesDevices.into(),
            false => e,
        })?;
        let note = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            escaped(&was),
            now()
        );
        let (files, info) = (trash.join("files"), trash.join("info"));
        make(&files)?;
        make(&info)?;
        let name = folder.file_name().ok_or(ErrorKind::InvalidInput)?;
        for n in 1..1000 {
            let mut name = name.to_owned();
            if n > 1 {
                name.push(format!(".{n}"));
            }
            let to = files.join(&name);
            name.push(".trashinfo");
            // Whoever makes the note first has the name.
            let path = info.join(&name);
            let mut file = match crate::disk::create(&path) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                made => made?,
            };
            let moved = file
                .write_all(note.as_bytes())
                .and_then(|()| file.sync_all())
                .and_then(|()| crate::disk::move_new(folder, &to));
            let Err(e) = moved else { return Ok(to) };
            let _ = fs::remove_file(&path);
            if e.kind() != ErrorKind::AlreadyExists {
                return Err(e);
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }

    /// Drops the note of what is not in the Trash any more.
    pub fn forget(there: &Path) {
        let trash = there.parent().and_then(Path::parent);
        if let (Some(trash), Some(name)) = (trash, there.file_name()) {
            let mut name = name.to_owned();
            name.push(".trashinfo");
            let _ = fs::remove_file(trash.join("info").join(name));
        }
    }

    /// Everyone can write at the top of some disks, and a link could lead
    /// anywhere, so what is there already has to be the user's own folder.
    fn make(folder: &Path) -> io::Result<()> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
        let meta = folder.symlink_metadata()?;
        if meta.is_dir() && meta.uid() == user() {
            return Ok(());
        }
        Err(io::Error::other(
            "What is there as the Trash is not a folder of yours.",
        ))
    }

    fn escaped(path: &Path) -> String {
        let mut text = String::new();
        for byte in path.as_os_str().as_bytes() {
            match byte {
                b'/' | b'-' | b'_' | b'.' | b'~' => text.push(char::from(*byte)),
                byte if byte.is_ascii_alphanumeric() => text.push(char::from(*byte)),
                byte => text.push_str(&format!("%{byte:02X}")),
            }
        }
        text
    }

    /// The time on the user's clock.
    fn now() -> String {
        // SAFETY: all zeros is a valid value of this plain structure.
        let mut t: libc::tm = unsafe { std::mem::zeroed() };
        // SAFETY: the pointers are null, which is allowed, or live through
        // the calls.
        unsafe {
            let now = libc::time(std::ptr::null_mut());
            libc::localtime_r(&raw const now, &raw mut t);
        }
        let (year, month) = (t.tm_year + 1900, t.tm_mon + 1);
        format!(
            "{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}",
            t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec
        )
    }
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    use std::io::{self, Write};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Fixture {
        fn new(name: &str) -> Fixture {
            let path = std::env::temp_dir();
            let path = path.join(format!("axio-trash-{name}-{}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Fixture(path.canonicalize().unwrap())
        }
        fn folder(&self, name: &str) -> PathBuf {
            let folder = self.0.join(name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("tide.txt"), name).unwrap();
            folder
        }
    }

    #[test]
    fn a_folder_coming_back_cannot_replace_even_an_empty_folder() {
        let f = Fixture::new("occupied");
        let trash = Trash::Folder(f.0.clone());
        let away = f.folder("away");
        let here = f.0.join("here");
        fs::create_dir(&here).unwrap();
        let before = here.metadata().unwrap().ino();
        assert!(trash.back(&away, &here).is_err());
        assert_eq!(here.metadata().unwrap().ino(), before);
        assert_eq!(fs::read(away.join("tide.txt")).unwrap(), b"away");
    }

    #[test]
    fn a_folder_goes_whole_with_a_note_of_where_it_was() {
        let f = Fixture::new("note");
        // Nothing of it has to be there before.
        let trash = f.0.join("share/Trash");
        let folder = f.folder("fix 50% der Flut é");
        let number = folder.metadata().unwrap().ino();
        let mut open = fs::File::create(folder.join("open.txt")).unwrap();
        desktop::put(&folder, Some(&trash)).unwrap();
        assert!(!folder.exists());
        let there = trash.join("files").join(folder.file_name().unwrap());
        assert_eq!(there.metadata().unwrap().ino(), number, "it was copied");
        open.write_all(b"at the last moment").unwrap();
        let late = fs::read_to_string(there.join("open.txt")).unwrap();
        assert_eq!(late, "at the last moment");

        let note = trash.join("info/fix 50% der Flut é.trashinfo");
        let note = fs::read_to_string(note).unwrap();
        let lines: Vec<_> = note.lines().collect();
        assert_eq!((lines.len(), lines[0]), (3, "[Trash Info]"), "{note}");
        let path = lines[1].strip_prefix("Path=/").unwrap();
        assert!(
            path.ends_with("/fix%2050%25%20der%20Flut%20%C3%A9"),
            "{path}"
        );
        let date = lines[2].strip_prefix("DeletionDate=").unwrap();
        let shape: String = date
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        assert_eq!(shape, "0000-00-00T00:00:00");
        for part in ["", "files", "info"] {
            let mode = trash.join(part).metadata().unwrap().mode() & 0o777;
            assert_eq!(mode, 0o700, "{part}");
        }
    }

    #[test]
    fn what_is_in_the_trash_already_stays() {
        let f = Fixture::new("taken");
        let trash = f.0.join("Trash");
        for _ in 0..3 {
            desktop::put(&f.folder("fix"), Some(&trash)).unwrap();
        }
        // A file without a note still has its name.
        fs::write(trash.join("files/fix.4"), "mine").unwrap();
        desktop::put(&f.folder("fix"), Some(&trash)).unwrap();
        let names = |part: &str| {
            let names = fs::read_dir(trash.join(part)).unwrap();
            let mut names: Vec<_> = names
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        assert_eq!(names("files"), ["fix", "fix.2", "fix.3", "fix.4", "fix.5"]);
        assert_eq!(
            names("info"),
            ["fix.2", "fix.3", "fix.5", "fix"].map(|name| format!("{name}.trashinfo"))
        );
        assert_eq!(fs::read(trash.join("files/fix.4")).unwrap(), b"mine");
        // Only the note of what is taken out again goes.
        desktop::forget(&trash.join("files/fix.2"));
        assert_eq!(
            names("info"),
            ["fix.3.trashinfo", "fix.5.trashinfo", "fix.trashinfo"]
        );
    }

    #[test]
    fn a_folder_that_cannot_be_moved_stays_and_leaves_no_note() {
        // The superuser may write anywhere.
        if desktop::user() == 0 {
            return;
        }
        let f = Fixture::new("stuck");
        let trash = f.0.join("Trash");
        desktop::put(&f.folder("first"), Some(&trash)).unwrap();
        let folder = f.folder("fix");
        let mode = |mode| {
            let files = trash.join("files");
            fs::set_permissions(files, fs::Permissions::from_mode(mode)).unwrap();
        };
        mode(0o500);
        let done = desktop::put(&folder, Some(&trash));
        mode(0o700);
        assert!(done.is_err() && folder.join("tide.txt").exists());
        assert_eq!(fs::read_dir(trash.join("info")).unwrap().count(), 1);
    }

    #[test]
    fn a_trash_on_another_disk_is_never_used() {
        let f = Fixture::new("disk");
        let folder = f.folder("fix");
        let disk = |path: &Path| path.metadata().unwrap().dev();
        assert_ne!(disk(Path::new("/dev")), disk(&folder), "not a test");
        for home in [None, Some(Path::new("/dev/share/Trash"))] {
            let (trash, was) = desktop::place(&folder, home).unwrap();
            let top = trash.parent().unwrap();
            assert_eq!(trash, top.join(format!(".Trash-{}", desktop::user())));
            assert_eq!(top.join(&was), folder);
            assert!(was.is_relative() && disk(top) == disk(&folder));
        }
        // The top of a disk has no place on it to go to.
        let top = desktop::place(Path::new("/dev"), None).unwrap_err();
        assert_eq!(top.kind(), io::ErrorKind::CrossesDevices);
    }

    #[test]
    fn a_trash_that_is_not_the_users_own_folder_is_never_used() {
        let f = Fixture::new("own");
        let folder = f.folder("fix");
        let outside = f.0.join("outside");
        fs::create_dir(&outside).unwrap();
        for part in ["", "files", "info"] {
            let trash = f.0.join(format!("Trash {part}"));
            if !part.is_empty() {
                fs::create_dir(&trash).unwrap();
            }
            let link: PathBuf = trash.join(part).components().collect();
            symlink(&outside, link).unwrap();
            assert!(desktop::put(&folder, Some(&trash)).is_err(), "{part}");
            assert!(folder.join("tide.txt").exists(), "{part}");
            assert_eq!(fs::read_dir(&outside).unwrap().count(), 0, "{part}");
        }
    }

    #[test]
    fn a_link_in_its_place_is_moved_and_not_followed() {
        let f = Fixture::new("link");
        let (trash, outside) = (f.0.join("Trash"), f.folder("outside"));
        symlink(&outside, f.0.join("fix")).unwrap();
        desktop::put(&f.0.join("fix"), Some(&trash)).unwrap();
        assert!(outside.join("tide.txt").exists());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_open_folder_is_found_wherever_it_goes() {
        let f = Fixture::new("open");
        let folder = f.folder("fix");
        let open = crate::disk::read(&folder).unwrap();
        assert_eq!(crate::disk::place(&open).unwrap(), folder);
        let there = f.0.join("Trash");
        fs::create_dir(&there).unwrap();
        fs::rename(&folder, there.join("fix 2")).unwrap();
        let now = crate::disk::place(&open).unwrap();
        assert!(same_end(&now, Path::new("/elsewhere/Trash/fix 2")));
        assert!(!same_end(&now, &folder));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_open_folder_that_took_the_place_is_not_the_reviewed_one() {
        let f = Fixture::new("swap");
        let folder = f.folder("fix");
        let reviewed = identity(&folder).unwrap();
        fs::rename(&folder, f.0.join("aside")).unwrap();
        let other = identity(&f.folder("fix")).unwrap();
        let open = crate::disk::read(&folder).unwrap();
        let there = f.0.join("Trash/fix");
        fs::create_dir(f.0.join("Trash")).unwrap();
        fs::rename(&folder, &there).unwrap();
        assert!(went(&open, other, &folder, &there));
        assert!(!went(&open, reviewed, &folder, &there));
    }

    /// The only test of the system's own Trash. It never runs on a computer
    /// that somebody uses.
    #[test]
    fn the_system_takes_a_folder() {
        let reached = cfg!(any(axio_appkit, not(target_os = "macos")));
        if !reached || !on_a_test_machine() {
            return;
        }
        let f = Fixture::new("system");
        let folder = f.folder(&format!("axio-trash-test-{}", std::process::id()));
        let mut open = fs::File::create(folder.join("open.txt")).unwrap();
        let which = identity(&folder).unwrap();
        Trash::System.take(&folder, which).unwrap();
        assert!(!folder.exists());
        // It was moved, not copied, so this still reaches a file.
        open.write_all(b"at the last moment").unwrap();
        assert_eq!(open.metadata().unwrap().nlink(), 1);
        assert!(Trash::System.take(&folder, which).is_err());
    }
}

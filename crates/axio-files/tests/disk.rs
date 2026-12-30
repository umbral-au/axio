//! What opening, creating and moving a file promise, on every system.
use axio_files::{disk, text};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Folder {
    fn new() -> Folder {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("axio-files-{}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Folder(path.canonicalize().unwrap())
    }
    fn write(&self, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, data).unwrap();
        path
    }
}

fn read(path: &Path) -> Result<String, String> {
    let mut text = String::new();
    let mut file = disk::read(path).map_err(|e| e.to_string())?;
    file.read_to_string(&mut text).map_err(|e| e.to_string())?;
    Ok(text)
}

#[test]
fn a_link_or_a_file_with_two_names_is_never_opened() {
    let folder = Folder::new();
    let file = folder.write("shore.txt", "tide\n");
    assert_eq!(read(&file).unwrap(), "tide\n");
    assert!(disk::read(&folder.0).unwrap().metadata().unwrap().is_dir());
    assert!(disk::read(&folder.0.join("missing")).is_err());
    #[cfg(unix)]
    {
        let link = folder.0.join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(disk::read(&link).is_err());
        assert!(!disk::plain(&link.symlink_metadata().unwrap()));
        assert!(!disk::single(&link, &link.symlink_metadata().unwrap()));
    }
    assert!(disk::single(&file, &file.symlink_metadata().unwrap()));
    let second = folder.0.join("second.txt");
    fs::hard_link(&file, &second).unwrap();
    for name in [&file, &second] {
        assert_eq!(read(name).unwrap_err(), "Refused hard-linked file.");
        assert!(!disk::single(name, &name.symlink_metadata().unwrap()));
    }
}

#[test]
fn a_new_file_never_takes_the_place_of_another_one() {
    let folder = Folder::new();
    let path = folder.0.join("new.txt");
    disk::create(&path).unwrap().write_all(b"first").unwrap();
    assert!(disk::create(&path).is_err());
    assert_eq!(read(&path).unwrap(), "first");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn a_move_never_takes_the_place_of_what_is_there() {
    let folder = Folder::new();
    let from = folder.write("from.txt", "mine");
    let to = folder.write("to.txt", "yours");
    assert!(disk::move_new(&from, &to).is_err());
    assert_eq!(
        (read(&from).unwrap(), read(&to).unwrap()),
        ("mine".into(), "yours".into())
    );
    let empty = folder.0.join("empty");
    fs::create_dir(&empty).unwrap();
    let full = folder.0.join("full");
    fs::create_dir(&full).unwrap();
    fs::write(full.join("kept"), "kept").unwrap();
    assert!(disk::move_new(&full, &empty).is_err());
    assert!(full.join("kept").is_file() && empty.is_dir());
    let free = folder.0.join("free.txt");
    disk::move_new(&from, &free).unwrap();
    assert!(!from.exists());
    assert_eq!(read(&free).unwrap(), "mine");
}

#[test]
fn a_name_that_windows_reads_in_another_way_is_known_everywhere() {
    for name in [
        "key:secret",
        "aux.txt",
        "COM1",
        "CoM3.sh",
        "lpt¹",
        "abc.",
        "foo ",
        "a\\b",
    ] {
        assert!(!disk::windows_name(name), "{name}");
    }
    for name in ["花.txt", "com", "COM10", "console.log", "a b.txt"] {
        assert!(disk::windows_name(name), "{name}");
    }
}

#[test]
fn a_text_file_is_read_whole_or_not_at_all() {
    let folder = Folder::new();
    let most = usize::try_from(text::LIMIT).unwrap();
    for (data, why) in [
        (vec![b'a'; most + 1], "The editor opens files up to 1 MiB."),
        (vec![0xff, 0xfe], "Only UTF-8 text files are supported."),
        (b"a\0b".to_vec(), "This looks like a binary file."),
    ] {
        let path = folder.write("file", data);
        assert_eq!(text::read_text(&path).unwrap_err().to_string(), why);
    }
    let whole = "a".repeat(most);
    assert_eq!(
        text::read_text(&folder.write("file", &whole)).unwrap(),
        whole
    );
    assert!(text::read_text(&folder.0).is_err());
    assert_eq!(
        text::regular(&folder.0, "file").unwrap(),
        folder.0.join("file")
    );
    folder.write(".hidden", "text");
    for name in [".hidden", "../file", "missing", ""] {
        assert!(text::regular(&folder.0, name).is_err(), "{name}");
    }
}

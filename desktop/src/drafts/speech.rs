//! The folder of the speech model. One window at a time changes it.
use super::*;

const FILE: Location = Location("desktop/speech", "model");

pub struct Folder(Store);

/// Where the model is, whether or not the folder exists yet.
pub fn path(data: &Path) -> PathBuf {
    data.join(FILE.0)
}

impl Folder {
    pub fn claim(data: &Path) -> io::Result<Self> {
        Store::acquire(data, None, FILE, path(data)).map(Self)
    }

    pub fn path(&self) -> &Path {
        self.0.path.parent().unwrap_or(&self.0.path)
    }
}

#[test]
fn only_one_window_changes_the_folder_and_nobody_else_reads_it() {
    let base = crate::project::fixture();
    assert!(!path(&base).exists());
    let folder = Folder::claim(&base).unwrap();
    assert_eq!(folder.path(), path(&base.canonicalize().unwrap()));
    #[cfg(unix)]
    assert_eq!(fs::metadata(folder.path()).unwrap().mode() & 0o777, 0o700);
    assert!(Folder::claim(&base).is_err());
    drop(folder);
    assert!(Folder::claim(&base).is_ok());
}

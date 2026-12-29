use dictation::model::{ENGLISH, Model, Problem};
use std::{fs, io, path::PathBuf};

// Its digest is worked out in `small`.
const SMALL: Model = Model {
    file: "tide.gguf",
    address: "https://example.invalid/tide.gguf",
    bytes: 4_000,
    digest: "",
    credit: "",
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("dictation-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn files(&self) -> Vec<String> {
        fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn small() -> (Model, Vec<u8>) {
    use sha2::{Digest, Sha256};
    let bytes = b"tide".repeat(1_000);
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let digest = Box::leak(digest.into_boxed_str());
    (Model { digest, ..SMALL }, bytes)
}

#[test]
fn a_complete_model_is_installed_and_can_be_removed() {
    let folder = Folder::new("complete");
    let (model, bytes) = small();
    assert!(!model.installed(&folder.0));
    let mut seen = Vec::new();
    model
        .install(&bytes[..], &folder.0, |n| {
            seen.push(n);
            true
        })
        .unwrap();
    assert_eq!((seen.first(), seen.last()), (Some(&0), Some(&4_000)));
    assert_eq!(folder.files(), ["tide.gguf"]);
    assert!(model.installed(&folder.0));
    assert!(model.check(&model.path(&folder.0)).unwrap());
    // Changed later, with the same size.
    let mut other = bytes.clone();
    other[17] ^= 1;
    fs::write(model.path(&folder.0), &other).unwrap();
    assert!(model.installed(&folder.0));
    assert!(!model.check(&model.path(&folder.0)).unwrap());
    // Asking again puts the right one there.
    model.install(&bytes[..], &folder.0, |_| true).unwrap();
    assert!(model.check(&model.path(&folder.0)).unwrap());
    model.remove(&folder.0).unwrap();
    model.remove(&folder.0).unwrap();
    assert!(folder.files().is_empty());
}

#[test]
fn anything_else_leaves_no_file() {
    struct Broken;
    impl io::Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::ConnectionReset.into())
        }
    }
    let folder = Folder::new("wrong");
    let (model, bytes) = small();
    let install = |bytes: &[u8]| model.install(bytes, &folder.0, |_| true);
    assert!(matches!(install(&bytes[1..]), Err(Problem::Incomplete)));
    assert!(matches!(install(b""), Err(Problem::Incomplete)));
    let mut other = bytes.clone();
    other[0] ^= 1;
    assert!(matches!(install(&other), Err(Problem::Different)));
    other.extend(b"more");
    assert!(matches!(install(&other), Err(Problem::Different)));
    assert!(matches!(
        model.install(Broken, &folder.0, |_| true),
        Err(Problem::Incomplete)
    ));
    assert!(matches!(
        model.install(&bytes[..], &folder.0, |seen| seen == 0),
        Err(Problem::Stopped)
    ));
    assert!(folder.files().is_empty());
    let nowhere = folder.0.join("missing");
    assert!(matches!(
        model.install(&bytes[..], &nowhere, |_| true),
        Err(Problem::Disk(_))
    ));
}

#[test]
fn an_unfinished_file_from_an_earlier_run_does_not_get_in_the_way() {
    let folder = Folder::new("earlier");
    let (model, bytes) = small();
    fs::write(folder.0.join("tide.gguf.part"), b"half").unwrap();
    model.install(&bytes[..], &folder.0, |_| true).unwrap();
    assert_eq!(folder.files(), ["tide.gguf"]);
}

#[test]
fn the_model_has_one_fixed_address() {
    let address = ENGLISH.address;
    assert!(address.starts_with("https://huggingface.co/") && address.ends_with(ENGLISH.file));
    // A commit, so that the bytes behind the address can't change.
    assert!(address.contains("/resolve/58239cf6d0ecb0af921e7936c1e5e0a8dba91dbb/"));
    assert!(ENGLISH.credit.contains("NVIDIA") && ENGLISH.credit.contains("CC BY 4.0"));
    assert_eq!(ENGLISH.digest.len(), 64);
}

#[test]
fn what_an_app_left_in_the_middle_can_be_tidied_away() {
    let folder = Folder::new("unfinished");
    let (model, bytes) = small();
    assert!(!model.unfinished(&folder.0));
    fs::write(folder.0.join("tide.gguf.part"), &bytes[..9]).unwrap();
    assert!(model.unfinished(&folder.0) && !model.installed(&folder.0));
    model.tidy(&folder.0).unwrap();
    assert!(!model.unfinished(&folder.0) && folder.files().is_empty());
    model.tidy(&folder.0).unwrap();
}

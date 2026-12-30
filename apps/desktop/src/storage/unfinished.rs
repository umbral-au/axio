//! The new worktrees whose set-up was begun and has not ended. If Axio ends
//! first, the list of worktrees can still say so. It holds numbers that tell
//! one folder from another, and no path.
use super::*;
use crate::changes::worktrees::made::tag;

const FILE: Location = Location("desktop/worktrees", "unfinished.json");
const CAP: u64 = 16 * 1024;
/// How many are kept. The oldest go first, and those of folders that are gone
/// stay until then.
const MOST: usize = 100;

fn read(store: &mut Store) -> io::Result<Vec<String>> {
    let Some(doc) = store.document(CAP)? else {
        return Ok(Vec::new());
    };
    let all = doc["folders"].as_array().ok_or_else(reject)?.iter();
    all.map(|one| one.as_str().map(str::to_owned).ok_or_else(reject))
        .collect()
}

/// Notes that the set-up of a project's worktree was begun, or that it ended.
pub fn note(data: &Path, main: &Path, folder: &Path, begun: bool) -> io::Result<()> {
    if !begun && !FILE.available(data, main) {
        return Ok(());
    }
    let folder = tag(folder).ok_or_else(reject)?;
    let mut store = setup::wait(data, main, FILE)?;
    // A damaged list begins anew.
    let mut all = read(&mut store).unwrap_or_default();
    all.retain(|one| *one != folder);
    if begun {
        all.push(folder);
    } else if all.is_empty() {
        return store.erase();
    }
    let kept = &all[all.len().saturating_sub(MOST)..];
    let doc = json!({ "project": store.id(), "version": 1, "folders": kept });
    store.replace(&doc, CAP).map(drop)
}

/// Which of these worktrees have one. It changes nothing.
pub fn among(data: &Path, main: &Path, folders: &[&Path]) -> Vec<PathBuf> {
    if !FILE.available(data, main) {
        return Vec::new();
    }
    let all = setup::wait(data, main, FILE).and_then(|mut store| read(&mut store));
    let all = all.unwrap_or_default();
    let begun = folders
        .iter()
        .filter(|folder| tag(folder).is_some_and(|tag| all.contains(&tag)));
    begun.map(|folder| folder.to_path_buf()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixture;

    #[test]
    fn setup_and_unfinished_share_one_lease_and_reopen_unchanged() {
        let (data, main, folder) = (fixture(), fixture(), fixture());
        let path = FILE.path(&data, &main);
        let pending = path.with_file_name("pending");
        let choices = || setup::Choices::open(&data, &main);
        let setup = setup::Setup {
            files: vec!["dev.local".into()],
            command: "make ready".into(),
        };
        let held = choices().unwrap();
        crate::disk::create(&pending).unwrap();
        assert!(note(&data, &main, &folder, true).is_err());
        assert!(pending.exists() && !path.exists());
        fs::remove_file(&pending).unwrap();
        held.write(&setup).unwrap();

        let held = setup::wait(&data, &main, FILE).unwrap();
        crate::disk::create(&pending).unwrap();
        assert!(choices().is_err());
        assert!(pending.exists());
        drop(held);
        note(&data, &main, &folder, true).unwrap();
        assert!(!pending.exists());

        let bytes =
            || [path.with_file_name("setup.json"), path.clone()].map(|p| fs::read(p).unwrap());
        let saved = bytes();
        let project = fingerprint(main.as_os_str().as_encoded_bytes());
        let tag = tag(&folder).unwrap();
        let expected = [
            r#"{"project":"@P","version":1,"files":["dev.local"],"command":"make ready"}"#,
            r#"{"project":"@P","version":1,"folders":["@F"]}"#,
        ];
        for (raw, text) in saved.iter().zip(expected) {
            #[cfg(windows)]
            let raw = &windows::protect(raw.clone(), false).unwrap();
            assert_eq!(
                raw,
                text.replace("@P", &project).replace("@F", &tag).as_bytes()
            );
        }
        assert_eq!(choices().unwrap().read().unwrap(), setup);
        assert_eq!(among(&data, &main, &[&folder]), [&*folder]);
        assert_eq!(bytes(), saved);
    }

    #[test]
    fn a_folder_counts_until_its_set_up_ended_or_another_takes_its_place() {
        let (data, main, new) = (fixture(), fixture(), fixture());
        let (one, two) = (new.join("one"), new.join("two"));
        for folder in [&one, &two] {
            fs::create_dir(folder).unwrap();
        }
        let all = [&*one, &*two];
        let found = || among(&data, &main, &all);
        assert!(found().is_empty());
        note(&data, &main, &one, false).unwrap();
        assert!(!data.join("desktop").exists(), "looking created a folder");
        for folder in [&one, &two, &one] {
            note(&data, &main, folder, true).unwrap();
        }
        assert_eq!(found(), all);
        assert!(among(&data, &new, &all).is_empty(), "another project");
        #[cfg(unix)]
        {
            let kept = fs::read_to_string(FILE.path(&data, &main)).unwrap();
            assert!(!kept.contains("axio-window"), "{kept}");
        }
        note(&data, &main, &two, false).unwrap();
        assert_eq!(found(), [&*one]);
        // It is the same folder under another name, and not the next one here.
        fs::rename(&one, new.join("moved")).unwrap();
        fs::create_dir(&one).unwrap();
        assert!(found().is_empty());
        let moved = new.join("moved");
        assert_eq!(among(&data, &main, &[&moved]), [&*moved]);
        note(&data, &main, &moved, false).unwrap();
        assert!(!FILE.path(&data, &main).exists());
    }

    #[test]
    fn a_full_or_damaged_list_takes_the_next_one() {
        let (data, main, new) = (fixture(), fixture(), fixture());
        let folder = |n: usize| new.join(n.to_string());
        for n in 0..=MOST {
            fs::create_dir(folder(n)).unwrap();
            note(&data, &main, &folder(n), true).unwrap();
        }
        let all = [folder(0), folder(1), folder(MOST)];
        let all = all.each_ref().map(PathBuf::as_path);
        assert_eq!(among(&data, &main, &all), &all[1..]);
        fs::write(FILE.path(&data, &main), "{").unwrap();
        assert!(among(&data, &main, &all).is_empty());
        note(&data, &main, all[0], true).unwrap();
        assert_eq!(among(&data, &main, &all), &all[..1]);
    }
}

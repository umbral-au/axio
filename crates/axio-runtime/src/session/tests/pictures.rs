//! A prompt's pictures: what the log says about them and what a resumed
//! conversation has.

use std::fs;

use axio_core::{Entry, Picture, PictureFormat};

use super::super::{Body, Damage};
use super::{Scratch, header, line, log_path};

const KEY: &str = "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03";

fn picture(format: PictureFormat, width: u32) -> Picture {
    Picture {
        key: KEY.into(),
        format,
        width,
        height: 9,
        bytes: None,
    }
}

#[test]
fn a_prompt_and_its_pictures_are_one_record() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let mut writer = store.create("/work/project").unwrap();
    let mut sent = [
        picture(PictureFormat::Png, 640),
        picture(PictureFormat::Jpeg, 480),
    ];
    sent[0].bytes = Some(b"the file itself"[..].into());
    let seq = writer
        .prompt_with_pictures("Look.", "\n\nNote.", &[], None, &sent)
        .unwrap();
    writer.prompt("And now?").unwrap();
    writer.commit().unwrap();
    let id = writer.id().to_owned();
    drop(writer);

    let text = fs::read_to_string(log_path(&store, &id)).unwrap();
    assert!(text.contains(&format!(
        r#""pictures":[{{"sha256":"{KEY}","type":"image/png","width":640,"height":9}},{{"sha256":"{KEY}","type":"image/jpeg","width":480,"height":9}}]"#
    )));
    assert_eq!(text.matches("pictures").count(), 1);
    assert!(!text.contains("the file itself"));

    sent[0].bytes = None;
    let (log, _writer) = store.open(&id).unwrap();
    let Body::Prompt { pictures, .. } = &log.records[0].body else {
        panic!("not a prompt");
    };
    assert_eq!(pictures[..], sent);
    let branch = log.branch();
    assert_eq!(
        branch.history.entries(),
        [
            Entry::Pictures(sent.to_vec()),
            Entry::Prompt("Look.\n\nNote.".into()),
            Entry::Prompt("And now?".into()),
        ]
    );
    // A branch before the prompt has neither.
    assert_eq!(log.branch_from(seq - 1).history.entries(), []);
}

#[test]
fn a_picture_from_a_newer_axio_is_left_out_and_a_broken_one_is_damage() {
    let scratch = Scratch::new();
    let store = scratch.store();
    fs::create_dir_all(store.dir()).unwrap();
    let good = format!(r#"{{"sha256":"{KEY}","type":"image/png","width":640,"height":9}}"#);
    let read = |pictures: &str| {
        let log = header(1, "shown")
            + &line(
                1,
                Some(0),
                "prompt",
                &format!(r#"{{"text":"Look.","pictures":[{pictures}]}}"#),
            );
        fs::write(log_path(&store, "shown"), log).unwrap();
        store.read("shown").unwrap()
    };
    let newer = good.replace("image/png", "image/avif");
    let log = read(&format!("{good},{newer}"));
    assert_eq!(log.damage, None);
    assert_eq!(
        log.branch().history.entries()[0],
        Entry::Pictures(vec![picture(PictureFormat::Png, 640)])
    );
    // How large one may be is decided when it is sent.
    assert_eq!(read(&good.replace("640", "4096")).damage, None);
    // Without any picture it can show there is no entry for them.
    assert_eq!(
        read(&newer).branch().history.entries(),
        [Entry::Prompt("Look.".into())]
    );
    for bad in [
        good.replace(KEY, "../../../notes.txt"),
        good.replace(KEY, &KEY.to_uppercase()),
        good.replace("640", "0"),
        good.replace("640", "-1"),
        good.replace(r#""type":"image/png","#, ""),
        "7".into(),
    ] {
        let log = read(&bad);
        assert!(
            matches!(log.damage, Some(Damage { line: 2, .. })),
            "{bad}: {:?}",
            log.damage
        );
        assert_eq!(log.records, []);
    }
}

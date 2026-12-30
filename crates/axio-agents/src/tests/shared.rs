//! Lines and text, the same for every agent.

#[cfg(unix)]
use crate::text::{PLACE_LIMIT, outside, paths, places, stays_inside};
use crate::{
    LINE_LIMIT, Line, Lines, OUTPUT_LIMIT, Raw, TITLE_LIMIT,
    text::{clean, exact, exact_file, exact_line, hidden},
};

// Axio's own review of a change, which the text here must not fall behind.
#[path = "../../../../apps/cli/src/ask/review_text.rs"]
#[allow(dead_code)]
mod review_text;

fn whole(text: &str) -> Line {
    Line::Whole(text.into())
}

#[test]
fn lines_are_the_same_however_the_bytes_are_divided() {
    let text = "{\"a\":\"é\"}\r\n\n{\"b\":2}\nlast".as_bytes();
    let wanted = [whole("{\"a\":\"é\"}"), whole("{\"b\":2}"), whole("last")];
    for size in 1..=text.len() {
        let mut lines = Lines::default();
        let mut found: Vec<Line> = text.chunks(size).flat_map(|it| lines.push(it)).collect();
        found.extend(lines.finish());
        assert_eq!(found, wanted, "{size} at a time");
        assert_eq!(lines.finish(), None);
    }
}

#[test]
fn a_line_that_is_too_long_is_dropped_and_the_next_one_read() {
    let most = "a".repeat(LINE_LIMIT);
    let mut lines = Lines::default();
    assert_eq!(lines.push(format!("{most}\n").as_bytes()), [whole(&most)]);
    let found = lines.push(format!("{{\"type\":\"user\",{most}\nnext\n").as_bytes());
    let [Line::TooLong { head }, next] = &found[..] else {
        panic!("{} lines", found.len())
    };
    assert!(head.starts_with(b"{\"type\":\"user\",aa") && head.len() == 1024);
    assert_eq!(*next, whole("next"));
}

#[test]
fn a_line_without_an_end_is_never_held() {
    let part = [b'a'; 64 * 1024];
    let mut lines = Lines::default();
    for _ in 0..(3 * LINE_LIMIT / part.len()) {
        assert_eq!(lines.push(&part), []);
        assert!(lines.held() <= LINE_LIMIT);
    }
    assert_eq!(lines.held(), 1024);
    assert!(matches!(lines.finish(), Some(Line::TooLong { .. })));
}

#[test]
fn titles_are_one_short_line_that_shows() {
    let title = |text: &str| Raw::line(text).unfiltered().to_string();
    assert_eq!(title("\n  \u{1b}[31mls\u{1b}[0m\t-a \nrm x"), "ls -a");
    assert_eq!(title(""), "");
    let long = title(&"é".repeat(500));
    assert_eq!(long.chars().count(), TITLE_LIMIT);
    assert!(long.ends_with("é…"));
}

#[test]
fn what_is_agreed_to_hides_nothing() {
    let action = Raw::exact("echo a\t\n\u{202e}b\u{1b}[8m\r\u{200b}é");
    assert_eq!(
        action.unfiltered(),
        "echo a\\u{9}\n\\u{202e}b\\u{1b}[8m\\u{d}\\u{200b}é"
    );
    let long = "x".repeat(3 * OUTPUT_LIMIT);
    assert_eq!(Raw::exact(&long).unfiltered(), long);
}

#[test]
fn no_blank_passes_for_the_ordinary_one() {
    for blank in ('\0'..=char::MAX).filter(|it| it.is_whitespace() || *it == '\u{2800}') {
        let shown = exact(&format!("a{blank}b"));
        assert_eq!(shown.contains(blank), [' ', '\n'].contains(&blank));
        // A path is a single line.
        let shown = exact_line(&format!("a{blank}b"));
        assert_eq!(shown.contains(blank), blank == ' ', "{blank:?}");
    }
    assert_eq!(exact("rm a\u{a0}b\tc"), "rm a\\u{a0}b\\u{9}c");
    assert_eq!(exact_line("/a\nb"), "/a\\u{a}b");
    // A file can be indented with tabs, also in a list of what changes.
    let file = "\ta\n+\t\tb\n- \tc\n \td";
    assert_eq!(exact_file(file), file);
    assert_eq!(exact_file("a\tb\n\u{a0}\tc"), "a\\u{9}b\n\\u{a0}\\u{9}c");
}

#[test]
fn no_two_actions_or_folders_look_the_same() {
    assert_eq!(exact("a\u{202e}"), "a\\u{202e}");
    assert_eq!(exact("a\\u{202e}"), "a\\\\u{202e}");
    assert_eq!(exact("a\\\u{202e}"), "a\\\\\\u{202e}");
    // Nothing else is written in another way than it runs.
    let plain = "grep '\\.rs\\\\' C:\\work\\users u{1}";
    assert_eq!(exact(plain), plain);

    let parts = ["\u{202e}", "\\", "u{202e}", "u", "{", "a", "\t", "\n"];
    let ways = [exact, exact_line, exact_file];
    let mut seen = ways.map(|_| std::collections::HashMap::new());
    let mut texts = vec![String::new()];
    for _ in 0..5 {
        let longer = texts
            .iter()
            .flat_map(|text| parts.map(|part| format!("{text}{part}")));
        texts = longer.collect();
        for text in &texts {
            for (way, seen) in ways.iter().zip(&mut seen) {
                let other = seen.insert(way(text), text.clone());
                assert!(other.is_none_or(|it| it == *text), "{text:?}");
            }
        }
    }
}

#[test]
fn hidden_characters_are_those_of_axios_own_review() {
    for letter in '\0'..=char::MAX {
        assert_eq!(hidden(letter), review_text::hidden(letter), "{letter:?}");
    }
}

#[test]
fn terminal_sequences_go_as_a_whole() {
    assert_eq!(clean("a\u{1b}[1;31mb\u{1b}[0m"), "ab");
    assert_eq!(
        clean("a\u{1b}]8;;https://a.example\u{7}b\u{1b}]0;x\u{1b}\\c"),
        "abc"
    );
    assert_eq!(clean("10%\r20%\r\nok\u{7}\u{9b}"), "10%\n20%\nok");
    assert_eq!(clean("open\u{1b}"), "open");
    assert_eq!(clean("open\u{1b}[31"), "open");
    assert_eq!(clean("open\u{1b}]0;title"), "open");
}

#[test]
fn a_long_output_keeps_whole_lines_of_its_start_and_end() {
    assert_eq!(Raw::output("a\nb"), (Raw::text("a\nb"), 0));
    let lines: Vec<String> = (0..20_000).map(|it| format!("line {it} é")).collect();
    let text = lines.join("\n");
    let (output, omitted) = Raw::output(&text);
    let output = output.unfiltered();
    assert!(output.len() <= OUTPUT_LIMIT && output.len() > OUTPUT_LIMIT - 100);
    assert!(output.starts_with("line 0 é\n") && output.ends_with("line 19999 é"));
    assert!(
        output.lines().all(|line| line == "…"
            || text.contains(&format!("{line}\n"))
            || line == "line 19999 é")
    );
    assert_eq!(output.len() - "…\n".len() + omitted, text.len());
    // Nothing of a single long line is safe to show.
    let (output, omitted) = Raw::output(&"k".repeat(OUTPUT_LIMIT + 1));
    assert_eq!((output.unfiltered(), omitted), ("…\n", OUTPUT_LIMIT + 1));
}

#[cfg(unix)]
#[test]
fn paths_outside_the_folder_are_told_by_their_text() {
    for (path, wanted) in [
        ("/work/app", false),
        ("/work/app/src/a.rs", false),
        ("src/../a.rs", false),
        ("./a", false),
        ("", false),
        ("/work/app/../app/a", false),
        ("/work/application/a", true),
        ("../a", true),
        ("src/../../a", true),
        ("/etc/passwd", true),
        ("~/.ssh/config", true),
        ("/../../work/app/a", false),
    ] {
        assert_eq!(outside("/work/app", path), wanted, "{path}");
    }
}

#[cfg(unix)]
#[test]
fn a_command_stays_inside_only_if_its_text_shows_that() {
    for command in [
        "make test",
        "cargo test --locked -p app 2>&1 | tail -5 > /dev/null",
        "cat src/../a.rs './b c' /work/app/d",
        "git diff HEAD~1 -- src",
        "sed -i s/a/b/ x && ls -la",
        "",
    ] {
        assert!(stays_inside("/work/app", command), "{command}");
    }
    for command in [
        "cat /etc/hosts",
        "cat /work/application/a",
        "ls ..",
        "cd src;cat ../../b",
        "cat ~/.ssh/config",
        "cat <~/a",
        "cp a b&&rm /c",
        "echo $HOME",
        "echo `pwd`",
        "cat \"$1\"",
        "cat \".\"./b",
        "cat '/etc'/hosts",
        "cat \\.\\./b",
        "tar -C/etc -x",
        "git -C.. status",
        "make DIR=/opt",
        "curl -d @/etc/hosts a.example",
        "curl https://a.example",
        "cp {a,/b} c",
        "ls\n/etc",
    ] {
        assert!(!stays_inside("/work/app", command), "{command}");
    }
}

#[cfg(unix)]
#[test]
fn the_places_outside_that_a_command_names_are_found() {
    for (command, wanted) in [
        ("make test", &[][..]),
        ("cat src/../a.rs './b c' /work/app/d > /dev/null", &[]),
        ("cat /etc/hosts", &["/etc/hosts"]),
        ("cat '/etc'/hosts</etc/hosts", &["/etc/hosts"]),
        (
            "cp ~/.ssh/config ../b;ls /",
            &["~/.ssh/config", "../b", "/"],
        ),
        ("make DIR=/opt PATH=/a:/b", &["/opt", "/a", "/b"]),
        ("tar -C/etc -x", &["/etc"]),
        ("git -C.. status", &[".."]),
        ("cc -Isrc/a -I../b --out=/c", &["../b", "/c"]),
        ("rm -rf - -- --a/b", &[]),
        // The address of a page is no place on this computer.
        (
            "curl https://a.example/b file:///etc/hosts",
            &["/etc/hosts"],
        ),
    ] {
        let found = places("/work/app", paths(command));
        let wanted: Vec<Raw> = wanted.iter().map(|it| Raw::line(it)).collect();
        assert_eq!(found, wanted, "{command}");
        // Never remembered with a place outside.
        assert!(found.is_empty() || !stays_inside("/work/app", command));
    }
    // Nor do two places look the same.
    let alike = places("/work/app", ["/etc/a", "/etc/\u{200b}a", "/etc/\\u{200b}a"]);
    let shown: Vec<&str> = alike.iter().map(Raw::unfiltered).collect();
    assert_eq!(shown, ["/etc/a", "/etc/\\u{200b}a", "/etc/\\\\u{200b}a"]);
    let alike = places("/work/app", ["/etc/a", "/etc/a\nb", "/etc/a\nc"]);
    let shown: Vec<&str> = alike.iter().map(Raw::unfiltered).collect();
    assert_eq!(shown, ["/etc/a", "/etc/a\\u{a}b", "/etc/a\\u{a}c"]);
    // One that is cut says so, and still counts as another.
    let long = |end: &str| format!("/{}{end}", "a".repeat(2 * TITLE_LIMIT));
    let alike = places("/work/app", [long("b"), long("c"), long("b")]);
    assert_eq!(alike.len(), 2);
    for place in &alike {
        let shown = place.unfiltered();
        assert!(shown.ends_with("a…") && shown.chars().count() == TITLE_LIMIT);
    }
    let many: Vec<String> = (0..20).map(|at| format!("/{at}")).collect();
    assert_eq!(places("/work/app", many).len(), PLACE_LIMIT);
}

use std::path::Path;

/// Compares what the app does now with the table that says what it should do.
/// A test never writes a table. To make a new one on purpose, set
/// `AXIO_TABLES_OUT` to a folder, look at the file it puts there and copy it.
pub fn compare(name: &str, stored: &str, now: &str) {
    let found = differences(&here(stored), now);
    if found.is_empty() {
        return;
    }
    if let Some(folder) = std::env::var_os("AXIO_TABLES_OUT") {
        std::fs::write(Path::new(&folder).join(name), now).unwrap();
    }
    panic!(
        "tests/tables/{name} differs. Change it only if a person should see something else.\n{found}"
    );
}

// What a table says about this build. `{⌘S|Ctrl+S}` is what a Mac shows and what
// the others do. A line that only some builds have ends with their name.
fn here(stored: &str) -> String {
    let mut out = String::new();
    for line in stored.lines() {
        let mut rest = match line.rsplit_once("  @") {
            Some((line, "unix")) if cfg!(unix) => line,
            Some((line, "windows")) if cfg!(windows) => line,
            Some((line, "voice")) if cfg!(feature = "voice-local") => line,
            Some((_, "unix" | "windows" | "voice")) => continue,
            _ => line,
        };
        while let Some((before, inner)) = rest.split_once('{') {
            let (choice, after) = inner.split_once('}').unwrap();
            let (mac, other) = choice.split_once('|').unwrap();
            out += before;
            out += if cfg!(target_os = "macos") {
                mac
            } else {
                other
            };
            rest = after;
        }
        out += rest;
        out.push('\n');
    }
    out
}

// The lines that only one side has, under the heading they belong to.
fn differences(stored: &str, now: &str) -> String {
    let (old, new): (Vec<_>, Vec<_>) = (stored.lines().collect(), now.lines().collect());
    // The longest common part of what is left of both sides from each line on.
    let mut common = vec![vec![0; new.len() + 1]; old.len() + 1];
    for (i, a) in old.iter().enumerate().rev() {
        for (j, b) in new.iter().enumerate().rev() {
            common[i][j] = if a == b {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let (mut heading, mut told, mut out) = ("", "", String::new());
    while i < old.len() || j < new.len() {
        let line = *old.get(i).unwrap_or_else(|| &new[j]);
        if i < old.len() && j < new.len() && old[i] == new[j] {
            if line.starts_with('[') {
                heading = line;
            }
            (i, j) = (i + 1, j + 1);
            continue;
        }
        if heading != told {
            told = heading;
            out += &format!("{heading}\n");
        }
        if j == new.len() || i < old.len() && common[i + 1][j] >= common[i][j + 1] {
            out += &format!("  stored  {line}\n");
            i += 1;
        } else {
            out += &format!("  now     {}\n", new[j]);
            j += 1;
        }
    }
    out
}

#[test]
fn a_difference_names_its_heading_and_both_lines() {
    let stored = "[one]\na 1\nb 2\n[two]\na 1\nc 3\n";
    assert_eq!(differences(stored, stored), "");
    assert_eq!(
        differences(stored, "[one]\na 1\nb 2\n[two]\na 4\nc 3\nd 5\n"),
        "[two]\n  stored  a 1\n  now     a 4\n  now     d 5\n"
    );
    // The same lines in another order are a difference too.
    assert_eq!(
        differences("[one]\na\nb\n", "[one]\nb\na\n"),
        "[one]\n  stored  a\n  now     a\n"
    );
}

#[test]
fn a_table_says_what_each_build_has() {
    let other = if cfg!(windows) { "unix" } else { "windows" };
    let own = if cfg!(windows) { "windows" } else { "unix" };
    let key = if cfg!(target_os = "macos") {
        "⌘S"
    } else {
        "Ctrl+S"
    };
    assert_eq!(
        here(&format!(
            "Save ({{⌘S|Ctrl+S}})\nHere  @{own}\nThere  @{other}\n"
        )),
        format!("Save ({key})\nHere\n")
    );
}

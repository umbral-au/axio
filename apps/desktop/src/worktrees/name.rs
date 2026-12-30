//! Names a worktree for a task after the user's prompt.
use crate::changes::worktrees::task::portable;

/// A few plain words from the prompt. The name shows in the repository and
/// may be pushed, so anything that could be private is left out.
pub fn name_for(prompt: &str) -> String {
    let mut lines = prompt.lines().map(words).filter(|name| !name.is_empty());
    lines
        .next()
        .filter(|name| portable(name) && !crate::drafts::sensitive("", prompt))
        .unwrap_or_else(|| "task".into())
}

fn words(line: &str) -> String {
    let accents = icu_normalizer::DecomposingNormalizer::new_nfd();
    let mut name = String::new();
    let mut count = 0;
    for token in line.split_whitespace() {
        // Paths, links and addresses can name a person or a machine.
        if token.contains(['/', '\\', '@']) {
            continue;
        }
        let mut plain = accents.normalize(token).to_ascii_lowercase();
        plain.retain(|c| !matches!(c, '\u{300}'..='\u{36f}' | '\'' | '’'));
        if plain.chars().any(|c| !c.is_ascii() && c.is_alphanumeric()) {
            continue;
        }
        for word in plain.split(|c: char| !c.is_ascii_alphanumeric()) {
            if word.is_empty() || word.len() > 24 {
                continue;
            }
            if count == 6 || name.len() + word.len() > 48 {
                return name;
            }
            if count > 0 {
                name.push('-');
            }
            name.push_str(word);
            count += 1;
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prompt_becomes_a_short_portable_name() {
        for (prompt, name) in [
            ("Fix the tide table", "fix-the-tide-table"),
            ("\n  ## Don't  break `main.rs`!\nMore", "dont-break-main-rs"),
            ("src/tide/main.rs: fix the panic", "fix-the-panic"),
            (
                "/opt/reef/a.rs D:\\reef\\b.rs mai@example.invalid explain",
                "explain",
            ),
            ("Réparer le menu", "reparer-le-menu"),
            ("修复 the menu", "the-menu"),
            ("修复菜单", "task"),
            ("🌊 !!! ---", "task"),
            ("", "task"),
            ("/opt/reef/a.rs", "task"),
            ("con", "task"),
            ("HEAD", "task"),
            ("password: lagoon", "task"),
            ("Use sk-lagoon to sign in", "task"),
            ("Rotate a1b2c3d4e5f6a7b8c9d0e1f2 now", "task"),
        ] {
            assert_eq!(name_for(prompt), name, "{prompt:?}");
        }
        for long in ["tide ".repeat(9000), "tide".repeat(9000)] {
            let name = name_for(&long);
            assert!(portable(&name) && name.len() <= 48, "{name}");
        }
    }
}

//! A session in a few words, for a row of a list.

use axio_runtime::session::Summary;

/// The most characters of a first prompt a row keeps before the window
/// cuts it.
const FIRST_CHARS: usize = 200;

/// The short state a row shows before the prompt, if any, or the agent the
/// session belongs to.
pub(crate) fn tag(summary: &Summary) -> Option<String> {
    let state = if summary.newer() {
        "newer format"
    } else if summary.locked {
        "in use"
    } else if summary.damaged {
        "damaged"
    } else {
        return summary.agent.as_ref().map(|agent| one_line(&agent.name));
    };
    Some(state.to_owned())
}

/// A session's size: `1 turn`, `4 turns`, or `4+ turns` when the log goes
/// on past the part read.
pub(crate) fn turns(count: usize, cut: bool) -> String {
    let more = if cut { "+" } else { "" };
    let plural = if count == 1 && !cut { "" } else { "s" };
    format!("{count}{more} turn{plural}")
}

/// The first line of a prompt, at most [`FIRST_CHARS`] characters, with
/// `…` when there is more. A tab becomes a space and any other control
/// character a visible escape such as `<U+001B>`, so a row stays one line
/// and shows what was typed.
pub(crate) fn one_line(text: &str) -> String {
    let text = text.trim_start();
    let first = text.lines().next().unwrap_or("");
    let mut out = String::new();
    let mut kept = 0;
    for c in first.chars() {
        if kept == FIRST_CHARS {
            break;
        }
        match c {
            '\t' => out.push(' '),
            c if c.is_control() => out.push_str(&format!("<U+{:04X}>", u32::from(c))),
            c => out.push(c),
        }
        kept += 1;
    }
    if kept < text.trim_end().chars().count() {
        out.push_str(" …");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_say_when_the_count_is_a_lower_bound() {
        assert_eq!(turns(0, false), "0 turns");
        assert_eq!(turns(1, false), "1 turn");
        assert_eq!(turns(12, false), "12 turns");
        assert_eq!(turns(1, true), "1+ turns");
    }

    #[test]
    fn a_first_prompt_is_one_line_with_controls_escaped() {
        assert_eq!(one_line("Fix the test"), "Fix the test");
        assert_eq!(one_line("\n  Fix\tit\nthen more"), "Fix it …");
        assert_eq!(
            one_line("a\u{1b}[2Jb\u{7}c\u{9b}d\re"),
            "a<U+001B>[2Jb<U+0007>c<U+009B>d<U+000D>e"
        );
        let long = "x".repeat(500);
        let cut = one_line(&long);
        assert_eq!(cut, format!("{} …", "x".repeat(200)));
        assert_eq!(one_line(""), "");
    }
}

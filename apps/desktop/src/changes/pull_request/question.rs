//! What a person reads before they agree that something leaves this computer.
//! The plan is only read here, and nothing is asked or done.
#[cfg(all(test, unix))]
mod tests;

use super::{LISTED, Plan, QUOTED, clean, plural, short};

/// What leaves this computer and where it goes, a line each. Names at most
/// `most` commits.
pub fn says(plan: &Plan, most: usize) -> Vec<String> {
    let place = plan.place();
    let folder = plan.root().file_name().unwrap_or_default();
    let to = format!("{} on {}", place.head.full(), place.head.host);
    let mut lines = vec![
        format!(
            "From: {} in the folder {}, at commit {}.",
            plan.branch(),
            clean(&folder.to_string_lossy(), QUOTED),
            short(plan.head())
        ),
        match place.public {
            Some(true) => format!(
                "To: {} in {to}, which is public. Everyone can read it.",
                plan.branch()
            ),
            Some(false) => format!("To: {} in {to}, which is private.", plan.branch()),
            None => format!(
                "To: {} in {to}. Axio can’t tell whether that is public.",
                plan.branch()
            ),
        },
        match plan.commits() {
            0 if plan.pushes() => "No commit was found that is new there, only the branch.".into(),
            0 => "These commits are on GitHub already.".into(),
            1 if plan.floor() => "At least 1 commit goes out:".into(),
            1 => "1 commit goes out:".into(),
            n if plan.floor() => format!("At least {n} commits go out:"),
            n => format!("{n} commits go out:"),
        },
    ];
    lines.extend(plan.listed().iter().take(most).cloned());
    let more = plan.commits().saturating_sub(plan.listed().len().min(most));
    if more > 0 {
        lines.push(format!("and {more} more"));
    }
    lines.push(match plan.pull() {
        Some(pull) => format!("They join pull request #{} into {}.", pull.number, pull.base),
        None if place.base == place.head => format!(
            "The pull request asks to merge them into {}. Its title and text go to GitHub too.",
            place.main
        ),
        None => format!(
            "The pull request opens in {}, which yours was forked from, and asks to merge them into {}. Its title and text go there too.",
            place.base.full(),
            place.main
        ),
    });
    if plan.left() != (0, false) {
        let (files, more) = plan.left();
        lines.push(format!(
            "Not committed, so staying on this computer: {}{}.",
            if more { "at least " } else { "" },
            plural(files, "changed file")
        ));
    }
    if let Some(names) = plan.hook().filter(|_| plan.pushes()) {
        lines.push(format!(
            "First Git runs this repository’s pre-push hook, a program that can do whatever you can: {}.",
            names.join(", ")
        ));
    }
    lines.push(format!(
        "gh {} is signed in as {}.",
        place.signed.version, place.signed.account
    ));
    lines
}

/// The question before anything leaves, and all there is to know for it.
pub(super) fn question(plan: &Plan) -> (String, String) {
    let title = match plan.pull() {
        Some(pull) if plan.commits() == 0 => {
            format!("Push {} to pull request #{}?", plan.branch(), pull.number)
        }
        Some(pull) => format!("Push {} to pull request #{}?", leaving(plan), pull.number),
        None if plan.pushes() => format!("Push {} and open a pull request?", plan.branch()),
        None => format!("Open a pull request for {}?", plan.branch()),
    };
    (title, says(plan, LISTED).join("\n"))
}

fn leaving(plan: &Plan) -> String {
    let least = if plan.floor() { "at least " } else { "" };
    format!("{least}{}", plural(plan.commits(), "commit"))
}

/// The name of the button that leads to the question.
pub fn verb(plan: &Plan) -> String {
    match plan.pull() {
        Some(_) if plan.commits() == 0 => "Push".into(),
        Some(_) => format!("Push {}", leaving(plan)),
        None => yes(plan).into(),
    }
}

/// The answer that agrees to it. The question itself has the numbers.
pub(super) fn yes(plan: &Plan) -> &'static str {
    match plan.pull() {
        Some(_) => "Push",
        None if plan.pushes() => "Push and open",
        None => "Open pull request",
    }
}

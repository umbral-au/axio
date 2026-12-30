//! What a project is called, and the rows that find it and its chats by name.
use super::*;
use crate::Command;
use picker::{Entry, Rows};

// Show enough of a checkout path to distinguish same-named projects. A
// worktree listed under its project has that project's name and its branch.
pub(crate) fn project_label(projects: &[Project], index: usize) -> String {
    if let Some(branch) = group::branch(projects, index) {
        let home = project_label(projects, group::home(projects, index));
        return format!("{home} · {}", group::short(branch, 60));
    }
    let root = &projects[index].root;
    for parent in root.ancestors().skip(1) {
        let suffix = root.strip_prefix(parent).unwrap();
        if !projects.iter().enumerate().any(|(i, p)| {
            i != index && p.root.ends_with(suffix) && group::branch(projects, i).is_none()
        }) {
            return suffix.to_string_lossy().into_owned();
        }
    }
    root.display().to_string()
}

impl Rows {
    /// Adds what a person looks for by name: open projects and their chats,
    /// then projects to open again. Commands come first for the same words.
    pub(crate) fn add_places(&mut self, projects: &[Project], recent: &[drafts::recent::Entry]) {
        for (i, p) in projects.iter().enumerate().skip(1) {
            if p.root.as_os_str().is_empty() {
                continue;
            }
            let label = ui::project_label(projects, i);
            let hint = match group::branch(projects, i) {
                Some(_) => "Worktree",
                None => "Project",
            };
            self.entries.push(Entry::new(
                label.clone(),
                hint,
                Command::Chats(chats::Command::Project(i)),
            ));
            for (n, chat) in p.work.chats.iter().enumerate() {
                // A new chat goes by its draft, which stays out of such lists.
                let named = !chat.agent.history.is_empty()
                    || chat.agent.session.is_some()
                    || !chat.custom_title.is_empty();
                if named && !chat.archived {
                    let title = format!("{label} · {}", chat.label());
                    self.entries.push(Entry::new(
                        title,
                        "Chat",
                        Command::Chats(chats::Command::Show(i, n)),
                    ));
                }
            }
        }
        for entry in recent {
            if projects.iter().any(|p| p.root == entry.path) {
                continue;
            }
            let name = entry.path.file_name().unwrap_or(entry.path.as_os_str());
            self.entries.push(Entry::new(
                format!("Open {}", name.to_string_lossy()),
                "Recent project",
                Command::Chats(chats::Command::Resume(entry.clone())),
            ));
        }
    }
}

#[cfg(test)]
#[test]
fn identical_folders_on_different_checkouts_get_distinct_labels() {
    let roots = ["/alpha/work/clock", "/beta/work/clock", "/beta/work/docs"].map(|p| Project {
        open: crate::project::OpenProject {
            root: p.into(),
            ..Default::default()
        },
        ..Default::default()
    });
    assert_eq!(project_label(&roots, 0), "alpha/work/clock");
    assert_eq!(project_label(&roots, 1), "beta/work/clock");
    assert_eq!(project_label(&roots, 2), "docs");
}

#[cfg(test)]
#[test]
fn a_worktree_is_named_by_its_project_and_branch_while_that_is_open() {
    let open = |root: &str, linked| Project {
        open: crate::project::OpenProject {
            root: root.into(),
            linked,
            ..Default::default()
        },

        ..Default::default()
    };
    let linked = |name| Some(group::tests::linked("/alpha/clock", name));
    let mut projects = [
        Project::default(),
        // The folder of a worktree often repeats the name of the project.
        open("/trees/clock", linked("fix-tide")),
        open("/alpha/clock", None),
        open("/beta/clock", None),
        open("/trees/loose", linked("loose (detached)")),
    ];
    let labels = |projects: &[Project]| {
        (1..5)
            .map(|i| project_label(projects, i))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels(&projects),
        [
            "alpha/clock · fix-tide",
            "alpha/clock",
            "beta/clock",
            "alpha/clock · loose (detached)"
        ]
    );
    projects[2] = Project::default();
    assert_eq!(
        labels(&projects),
        ["trees/clock", "", "beta/clock", "loose"]
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use picker::{Commands, Picker};

    #[test]
    fn a_chat_in_a_worktree_goes_by_its_project_and_branch() {
        let chat = |title: &str| {
            let mut chat = project::Chat {
                data: crate::chats::ChatData {
                    custom_title: title.into(),
                    ..Default::default()
                },
                ..Default::default()
            };
            chat.agent.history.push(agent::Answer::default());
            chat
        };
        let linked = |name| Some(group::tests::linked("/work/reef", name));
        let mut projects = vec![Project::default()];
        for (root, linked) in [("/work/reef", None), ("/trees/one", linked("fix-tide"))] {
            projects.push(Project {
                open: crate::project::OpenProject {
                    root: root.into(),
                    linked,
                    ..Default::default()
                },

                ..Default::default()
            });
        }
        projects[1].work.chats.push(chat("Count the waves"));
        projects[2].work.chats.push(chat("Mend the lamp"));
        let mut menu = Picker::with(Commands, Rows::default());
        menu.add_places(&projects, &[]);
        let labels = |picker: &Picker| {
            let entries = picker.entries.iter();
            entries.map(|e| e.label.clone()).collect::<Vec<_>>()
        };
        assert_eq!(
            labels(&menu),
            [
                "reef",
                "reef · Count the waves",
                "reef · fix-tide",
                "reef · fix-tide · Mend the lamp"
            ]
        );
        assert_eq!(menu.entries[2].hint, "Worktree");
        menu.search("mend");
        assert!(matches!(
            menu.choice(),
            Some(Command::Chats(chats::Command::Show(2, 1)))
        ));
        let activity = labels(&Picker::activity(&projects, &[]));
        assert!(activity.contains(&"reef · fix-tide · Mend the lamp".into()));
        projects[1] = Project::default();
        let mut menu = Picker::with(Commands, Rows::default());
        menu.add_places(&projects, &[]);
        assert_eq!(labels(&menu), ["one", "one · Mend the lamp"]);
    }
}

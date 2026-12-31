mod pull_request;
use super::*;

impl Axio {
    pub(super) fn changes(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(form) = self.pull_form(cx) {
            return form;
        }
        let p = self.project();
        let scroll = |list: Div| {
            list.id(format!("changes-{}", self.index))
                .flex_1()
                .overflow_y_scroll()
                .p(px(15.))
                .gap(px(6.))
        };
        let pull_row = self.pull_row(cx);
        let named = pull_row.is_some();
        let mut list = column().gap(px(6.)).children(pull_row);
        let mut drafts = p.buffers.iter().filter(|(_, b)| b.dirty()).peekable();
        let has_drafts = drafts.peek().is_some();
        if has_drafts {
            list = list.child(
                row()
                    .justify_between()
                    .child(muted("Unsaved edits").font_weight(FontWeight::SEMIBOLD))
                    .child(named_button(
                        "save-all",
                        "Save all files",
                        "Save all files",
                        Icon::Save,
                        Command::Files(files::Command::SaveAll),
                        cx,
                    )),
            );
            for (path, _) in drafts {
                list = list.child(
                    button(
                        format!("draft-{path}"),
                        path.clone(),
                        Icon::Pen,
                        Command::Changes(changes::Command::ReviewDraft(path.clone())),
                        cx,
                    )
                    .aria_label(format!("Review unsaved edits in {path}"))
                    .bg(SURFACE_RAISED)
                    .child(div().flex_1())
                    .child(muted("Review").text_color(STATUS_INFO_FG)),
                );
            }
            list = list.child(
                div()
                    .h(px(1.))
                    .bg(BORDER_DEFAULT)
                    .my(px(8.))
                    .flex_shrink_0(),
            );
        }
        use changes::Scope::*;
        let history = matches!(
            p.changes.reference.as_deref(),
            Some(changes::Reference::Commit(_))
        );
        let (title, description) = if history {
            (
                "Commit changes",
                "Saved commit compared with its first parent",
            )
        } else if p.changes.reference.is_some() {
            ("Branch changes", "Tracked files since the branches split")
        } else {
            match p.changes.scope {
                All => (
                    "All changes",
                    "Saved files, new ones included, compared with HEAD",
                ),
                Tracked => ("Tracked changes", "Saved files compared with HEAD"),
                Staged => ("Staged changes", "Index compared with HEAD"),
                Unstaged => ("Unstaged changes", "Saved files compared with the index"),
                Untracked => (
                    "Untracked files",
                    "Visible new text files, filtered for secrets",
                ),
            }
        };
        if p.changes.comparing {
            return scroll(list)
                .child(muted(format!("Reading {}…", title.to_lowercase())))
                .into_any_element();
        }
        let mut scopes = parts::segments();
        for (scope, label) in [
            (All, "All changes"),
            (Tracked, "Tracked files"),
            (Staged, "Staged"),
            (Unstaged, "Unstaged"),
            (Untracked, "Untracked files"),
        ] {
            let selected = p.changes.reference.is_none() && p.changes.scope == scope;
            // Both are parts of All changes, chosen in Commands.
            if matches!(scope, Tracked | Untracked) && !selected {
                continue;
            }
            scopes = scopes.child(parts::segment(
                label,
                format!("Review {}", label.to_lowercase()),
                selected,
                Command::Changes(changes::Command::CompareScope(scope)),
                cx,
            ));
        }
        use crate::worktrees::branches::Purpose;
        let controls = row()
            .flex_wrap()
            .gap(px(6.))
            .flex_shrink_0()
            .child(
                button(
                    "compare-branch",
                    "Compare…",
                    None,
                    Command::Worktrees(worktrees::Command::Branches(Purpose::Compare)),
                    cx,
                )
                .bg(SURFACE_TINT)
                .aria_label("Compare with branch"),
            )
            .child(
                button(
                    "review-history",
                    "History…",
                    None,
                    Command::Commits(commits::Command::Open),
                    cx,
                )
                .bg(SURFACE_TINT)
                .aria_label("Review a recent commit"),
            )
            .child(
                button(
                    "task-worktree",
                    "New worktree…",
                    None,
                    Command::Worktrees(worktrees::Command::Branches(Purpose::NewTask)),
                    cx,
                )
                .bg(SURFACE_TINT)
                .aria_label("New task worktree"),
            );
        #[cfg(feature = "window-trial")]
        let controls = controls.on_children_prepainted(window_trial::interaction::measure_history);
        list = list
            .child(scopes)
            .child(controls)
            .when_some(p.changes.reference.as_ref(), |s, base| {
                s.child(
                    muted(match base.as_ref() {
                        changes::Reference::Branch(b) => format!("Since {}", b.name),
                        changes::Reference::Commit(c) => format!("{} · {}", c.date, c.subject),
                    })
                    .truncate()
                    .text_color(STATUS_INFO_FG),
                )
            })
            .child(muted(description).mb(px(6.)));
        let snapshot = match &p.changes.snapshot {
            Some(Ok(s)) => s,
            Some(Err(e)) => {
                return scroll(list)
                    .child(
                        column()
                            .flex_1()
                            .justify_center()
                            .items_center()
                            .gap(px(12.))
                            .child(named_button(
                                "switch-worktree",
                                "",
                                "Switch Git worktree",
                                Icon::Branch,
                                Command::Worktrees(worktrees::Command::Switch),
                                cx,
                            ))
                            .child(muted(*e))
                            .child(
                                named_button(
                                    "browse-local",
                                    "Browse files",
                                    "Browse files",
                                    Icon::Folder,
                                    Command::Files(files::Command::Toggle),
                                    cx,
                                )
                                .bg(ACTION_SECONDARY),
                            ),
                    )
                    .into_any_element();
            }
            None => return scroll(list).into_any_element(),
        };
        let (added, removed) = snapshot
            .files
            .iter()
            .fold((0, 0), |(a, r), c| (a + c.added, r + c.removed));
        let base = if history && snapshot.base.is_empty() {
            "Initial commit".into()
        } else if history {
            format!("Parent · {}", snapshot.base)
        } else if p.changes.reference.is_some() {
            format!("Base · {}", snapshot.base)
        } else if matches!(p.changes.scope, Untracked | Unstaged) {
            String::new()
        } else if snapshot.base.is_empty() {
            "Empty tree".into()
        } else {
            format!("HEAD · {}", snapshot.base)
        };
        let clean = snapshot.files.is_empty() && !snapshot.truncated;
        // Only an up-to-date comparison can say that nothing changed.
        let checking = p.changes.inspecting && !history;
        let outdated = p.changes.stale && !p.changes.inspecting;
        let branch = if history {
            format!("Commit · {}", snapshot.branch)
        } else if snapshot.branch.is_empty() {
            "Detached".to_owned()
        } else {
            snapshot.branch.clone()
        };
        list = list
            .child(
                row()
                    .gap(px(7.))
                    .mb(px(7.))
                    .flex_shrink_0()
                    // The row at the top has the name already.
                    .when(!named, |s| {
                        s.child(icon(Icon::Branch)).child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(branch),
                        )
                    })
                    .child(muted(base).flex_shrink_0())
                    .child(div().flex_1())
                    .when(!clean, |r| r.child(counts(added, removed))),
            )
            .when(p.changes.git_writing, |s| s.child(muted("Updating Git…")))
            .when(self.git_check.is_some(), |s| {
                s.child(muted("Checking changes…"))
            })
            .when(p.can_commit(), |s| {
                s.child(button(
                    "commit-staged",
                    "Commit staged changes…",
                    Icon::Check,
                    Command::Changes(changes::Command::CommitStaged),
                    cx,
                ))
            })
            .when_some(p.commit_refusal(), |s, why| s.child(muted(why)))
            .when(outdated && !clean, |s| {
                s.child(
                    muted("Snapshot may be out of date. Refresh to compare again.")
                        .text_color(STATUS_WARNING_FG),
                )
            })
            .when(snapshot.truncated, |s| {
                s.child(muted(snapshot.partial()).text_color(STATUS_WARNING_FG))
            })
            .when_some(
                if history {
                    snapshot.omitted_summary()
                } else {
                    snapshot.omitted()
                },
                |s, text| s.child(muted(text)),
            );
        // Work that nobody finds here can look lost.
        let absent = (!history && p.changes.reference.is_none()).then(|| {
            muted("Not listed: files that Git ignores, and what is already committed, also by an agent.")
        });
        if clean {
            let (background, glyph, heading) = if checking {
                (SURFACE_RAISED, Icon::Reload, "Checking for changes…")
            } else if p.changes.stale {
                (
                    STATUS_WARNING_BG,
                    Icon::Reload,
                    "Refresh to check for changes",
                )
            } else if !snapshot.nothing() {
                (STATUS_WARNING_BG, Icon::File, "Some changes can’t be shown")
            } else {
                let heading = match p.changes.scope {
                    _ if history => "No visible file changes in this commit",
                    _ if p.changes.reference.is_some() => "No tracked changes since the split",
                    All => "No changes since the last commit",
                    Tracked => "No tracked changes",
                    Staged => "No staged changes",
                    Unstaged => "No unstaged changes",
                    Untracked => "No new files",
                };
                (STATUS_SUCCESS_BG, Icon::Check, heading)
            };
            return scroll(list)
                .child(
                    column()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap(px(9.))
                        .pb(px(22.))
                        .child(
                            row()
                                .size(px(42.))
                                .justify_center()
                                .rounded_full()
                                .bg(background)
                                .child(icon(glyph)),
                        )
                        .child(
                            div()
                                .text_size(type_size(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(heading),
                        )
                        .child(muted(if has_drafts {
                            "Review your unsaved edits above."
                        } else if history {
                            "Select another commit in History."
                        } else if p.changes.reference.is_some() {
                            "Choose All changes to check new files."
                        } else {
                            "Refresh to check again."
                        }))
                        .children(absent.map(|s| s.max_w(px(300.)).text_center()))
                        .child(
                            button(
                                "recheck",
                                "Refresh",
                                Icon::Reload,
                                Command::Changes(changes::Command::Compare),
                                cx,
                            )
                            .bg(ACTION_SECONDARY)
                            .mt(px(6.)),
                        ),
                )
                .into_any_element();
        }
        list = list.child(
            row()
                .mt(px(5.))
                .mb(px(3.))
                .flex_shrink_0()
                .child(
                    muted(format!("{title} · {}", snapshot.files.len()))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(div().flex_1())
                .when(added > 0, |s| {
                    s.child(
                        button(
                            "jump-change",
                            "Jump to line",
                            Icon::Search,
                            Command::Changes(changes::Command::Lines),
                            cx,
                        )
                        .aria_label("Search changed lines in this comparison"),
                    )
                }),
        );
        // Everything above the files is one child, so file `i` is always
        // child `i + 1` for show_patch. Only this list keeps its position,
        // which survives the short list shown while a comparison runs.
        let mut list = scroll(column())
            .track_scroll(&p.changes.scroll)
            .child(list.flex_shrink_0());
        for (i, file) in snapshot.files.iter().enumerate() {
            let open = p.changes.patch == Some(i);
            let mut entry = column().gap(px(6.)).flex_shrink_0().child(
                // Named by the file, so focus stays with it when rows move.
                button(
                    format!("delta-{}-{}", file.kind.word(), file.path),
                    file.path.clone(),
                    if open { Icon::Down } else { Icon::File },
                    Command::Changes(changes::Command::Patch(i)),
                    cx,
                )
                .aria_label(format!(
                    "{} · {} · {}",
                    file.path,
                    file.kind.word(),
                    if open { "expanded" } else { "collapsed" }
                ))
                .aria_expanded(open)
                .bg(if open {
                    SURFACE_SELECTED
                } else {
                    SURFACE_RAISED
                })
                .child(div().flex_1())
                .child(muted(file.kind.word()).flex_shrink_0())
                .child(counts(file.added, file.removed)),
            );
            if open {
                let mut actions = row().flex_wrap().gap(px(4.)).min_h(px(32.));
                if outdated {
                    actions = actions.child(muted("This patch may be out of date."));
                }
                if p.root.join(&file.path).is_file() {
                    actions = actions.child(button(
                        "edit-change",
                        if p.changes.scope == Staged {
                            "Open working copy"
                        } else {
                            "Open in editor"
                        },
                        Icon::Pen,
                        Command::Files(files::Command::Open(file.path.clone())),
                        cx,
                    ));
                }
                if let Some(target) = p.index_target(self.index) {
                    actions = actions.child(button(
                        "stage-file",
                        target.label(),
                        None,
                        Command::Changes(changes::Command::IndexFile(std::sync::Arc::new(target))),
                        cx,
                    ));
                } else if let Some(why) = p.index_refusal() {
                    actions = actions.child(muted(why).min_w_0());
                }
                if let Some(target) = p.patch_target(self.index) {
                    actions = actions.child(button(
                        "add-patch",
                        "Add patch to draft",
                        Icon::Chat,
                        Command::Changes(changes::Command::AddPatch(target)),
                        cx,
                    ));
                }
                #[cfg(feature = "window-trial")]
                let actions =
                    actions.on_children_prepainted(window_trial::interaction::measure_actions);
                entry = entry.child(actions);
                let page = p.patch_page();
                let summary = file.pages.summary(page);
                let paged = file.pages.count() > 1;
                if paged && let Some(text) = summary.clone() {
                    entry = entry.child(self.patch_pages("top", text, paged, cx));
                }
                let mut patch = column()
                    .flex_shrink_0()
                    .font_family("Menlo")
                    .text_size(type_size(12.))
                    .line_height(type_size(19.));
                for (n, diff) in file.pages.view(&file.patch, page) {
                    let line = diff.text;
                    let (fg, bg) = diff_colors(line);
                    let shown = if line.len() > changes::PREVIEW_WIDTH {
                        format!("{}…", line.chars().take(250).collect::<String>())
                    } else {
                        line.into()
                    };
                    let gutter = |no: Option<usize>| {
                        muted(no.map_or_else(String::new, |n| n.to_string()))
                            .text_size(type_size(11.))
                            .text_right()
                            .w(px(46.))
                            .pr(px(6.))
                            .flex_shrink_0()
                    };
                    let location = diff.new.and_then(|line| file.location(line));
                    let owner = self.index;
                    let comment = p.comment_target(owner, n, &diff).map(|target| {
                        let label = target.label();
                        named_button(
                            ("comment-line", n),
                            "",
                            label,
                            Icon::Chat,
                            Command::Changes(changes::Command::CommentLine(target)),
                            cx,
                        )
                        .justify_center()
                        .w(px(28.))
                        .h(type_size(19.))
                        .px(px(0.))
                    });
                    // Siblings, so a comment never also opens the line.
                    patch = patch.child(
                        row()
                            .bg(bg)
                            .items_start()
                            .child(
                                row()
                                    .id(("diff-row", n))
                                    .min_w_0()
                                    .flex_1()
                                    .text_color(fg)
                                    .items_start()
                                    .when(diff.new.is_some() || diff.old.is_some(), |s| {
                                        s.child(gutter(diff.old)).child(gutter(diff.new))
                                    })
                                    .child(div().min_w_0().flex_1().px(px(5.)).child(shown))
                                    .when_some(location, |s, at| {
                                        s.cursor_pointer()
                                            .hover(|s| s.bg(SURFACE_HOVER))
                                            .role(Role::Button)
                                            .aria_label(format!(
                                                "Open {} at line {} · {line}",
                                                at.path, at.line
                                            ))
                                            .on_click(cx.listener(move |app, _, window, cx| {
                                                app.act(
                                                    Command::Changes(changes::Command::Open(
                                                        owner,
                                                        at.clone(),
                                                    )),
                                                    window,
                                                    cx,
                                                )
                                            }))
                                    }),
                            )
                            .children(comment),
                    );
                }
                #[cfg(feature = "window-trial")]
                let patch = patch.on_children_prepainted(window_trial::interaction::measure_patch);
                entry = entry.child(patch);
                if let Some(text) = summary {
                    entry = entry.child(self.patch_pages("bottom", text, paged, cx));
                }
            }
            list = list.child(entry);
        }
        list.children(absent.map(|s| s.mt(px(8.)).flex_shrink_0()))
            .into_any_element()
    }

    // Both controls keep their place on every page, so clicking Next again
    // on the last page never turns back.
    fn patch_pages(
        &self,
        end: &'static str,
        summary: String,
        paged: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.project();
        let page = p.patch_page();
        let mut controls = row().flex_wrap().gap(px(4.));
        for (label, name, to) in [
            (
                "Previous lines",
                "Previous patch lines",
                page.checked_sub(1),
            ),
            ("Next lines", "Next patch lines", Some(page + 1)),
        ] {
            let control = match to.and_then(|to| p.page_target(self.index, to)) {
                Some(target) => button(
                    format!("{name}-{end}"),
                    label,
                    None,
                    Command::Changes(changes::Command::PatchPage(target)),
                    cx,
                )
                .aria_label(name)
                .into_any_element(),
                None => row()
                    .h(px(32.))
                    .px(px(7.))
                    .border_2()
                    .border_color(CLEAR)
                    .flex_shrink_0()
                    .text_color(TEXT_MUTED)
                    .child(label)
                    .into_any_element(),
            };
            controls = controls.child(control);
        }
        #[cfg(feature = "window-trial")]
        let controls = controls.on_children_prepainted(window_trial::interaction::measure_turns);
        column()
            .flex_shrink_0()
            .gap(px(4.))
            .child(muted(summary))
            .when(paged, |s| s.child(controls))
    }
}

impl Project {
    /// Brings the open file's row to the top of the Changes list. A request
    /// left for the next frame could move a comparison that finishes first.
    pub fn show_patch(&self) {
        let list = &self.changes.scroll;
        if let Some(row) = self
            .changes
            .patch
            .and_then(|file| list.bounds_for_item(file + 1))
        {
            list.set_offset(gpui::point(px(0.), list.bounds().top() - row.top()));
        }
    }

    /// Opens or closes a file. Its row stays under the pointer even when a file
    /// open above it closes. A row in the lower half goes to the top, so that
    /// the change has room.
    pub fn open_row(&mut self, file: usize) {
        let list = &self.changes.scroll;
        let place = |file: usize| list.bounds_for_item(file + 1);
        let above = self
            .changes
            .patch
            .filter(|open| *open < file)
            .and_then(place);
        let (view, offset, row) = (list.bounds(), list.offset().y, place(file));
        self.toggle_patch(file);
        let (Some(row), true) = (row, self.changes.patch == Some(file)) else {
            return;
        };
        let shown = row.top() + offset - view.top();
        let kept = if (px(0.)..view.size.height / 2.).contains(&shown) {
            shown
        } else {
            px(0.)
        };
        // Closed rows are all as high as this one.
        let closes = above.map_or(px(0.), |open| open.size.height - row.size.height);
        let top = view.top() + kept - (row.top() - closes);
        self.changes.scroll.set_offset(gpui::point(px(0.), top));
    }

    /// The files whose place on screen matters, the most important first. At
    /// the top of the list nothing does, unless a patch is open there.
    pub fn rows_on_screen(&self) -> Vec<usize> {
        let (list, Some(Ok(snapshot))) = (&self.changes.scroll, &self.changes.snapshot) else {
            return Vec::new();
        };
        let (view, offset) = (list.bounds(), list.offset().y);
        let seen = |&file: &usize| {
            list.bounds_for_item(file + 1).is_some_and(|row| {
                row.bottom() + offset > view.top() && row.top() + offset < view.bottom()
            })
        };
        let mut rows: Vec<_> = self.changes.patch.filter(seen).into_iter().collect();
        if offset < px(0.) {
            rows.extend((0..snapshot.files.len()).filter(seen));
        }
        rows
    }

    /// Keeps a file where it is on screen while its row moves in the list.
    pub fn hold_row(&mut self, from: usize, to: usize) {
        // The height of a closed row with the gap below it.
        const STEP: f32 = 38.;
        let list = &self.changes.scroll;
        let Some(row) = list.bounds_for_item(from + 1) else {
            return;
        };
        let moved = px(STEP * (to as f32 - from as f32));
        list.set_offset(list.offset() - gpui::point(px(0.), moved));
        self.changes.settling = Some((to, row.top() + moved));
    }

    /// Makes up for a change in the lines above the files, whose height is
    /// known only once they were drawn.
    pub fn settle_row(&mut self) {
        let list = &self.changes.scroll;
        if let Some((file, top)) = self.changes.settling.take()
            && let Some(row) = list.bounds_for_item(file + 1)
        {
            list.set_offset(list.offset() + gpui::point(px(0.), top - row.top()));
        }
    }
}
fn counts(added: usize, removed: usize) -> Div {
    row()
        .gap(px(6.))
        .flex_shrink_0()
        .child(muted(format!("+{added}")).text_color(STATUS_SUCCESS_FG))
        .child(muted(format!("−{removed}")).text_color(STATUS_DANGER_FG))
}

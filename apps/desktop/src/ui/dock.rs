use super::*;
struct ResizeDock;

pub(super) fn divider(cx: &mut Context<Axio>) -> impl IntoElement {
    div()
        .id("dock-divider")
        .w(px(6.))
        .h_full()
        .flex_shrink_0()
        .border_r_1()
        .border_color(BORDER_DEFAULT)
        .cursor_col_resize()
        .hover(|s| s.bg(SURFACE_GRIP))
        .on_drag(ResizeDock, |_, _, _, cx| cx.new(|_| gpui::EmptyView))
        .on_drag_move::<ResizeDock>(cx.listener(
            |app, ev: &gpui::DragMoveEvent<ResizeDock>, window, cx| {
                let right = window.viewport_size().width - px(10.);
                app.dock_width = Some(right - ev.event.position.x);
                cx.notify();
            },
        ))
}

fn track_hover(row: Stateful<Div>, path: &str, cx: &mut Context<Axio>) -> Stateful<Div> {
    let path = path.to_owned();
    row.on_hover(cx.listener(move |app, over: &bool, _, cx| {
        app.file_browser.hover(&path, *over);
        cx.notify();
    }))
}

impl Axio {
    pub(super) fn dock(
        &self,
        width: Option<gpui::Pixels>,
        space: gpui::Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.project();
        let dock = p.dock.unwrap();
        let mut title = row()
            .px(px(10.))
            .h(px(41.))
            .gap(px(5.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(BORDER_DEFAULT)
            .when(width.is_none(), |r| {
                r.child(button(
                    "back-chat",
                    "Back to chat",
                    Icon::Chat,
                    Command::HideDock,
                    cx,
                ))
            });
        if dock == Dock::Editor {
            for (forward, label, glyph, command) in [
                (
                    false,
                    "Go back in editor",
                    Icon::Back,
                    Command::Files(files::Command::LocationBack),
                ),
                (
                    true,
                    "Go forward in editor",
                    Icon::Forward,
                    Command::Files(files::Command::LocationForward),
                ),
            ] {
                title = if p.navigation.can_go(forward) {
                    title.child(
                        button(label, "", glyph, command, cx)
                            .aria_label(label)
                            .px(px(4.)),
                    )
                } else {
                    title.child(
                        row()
                            .w(px(30.))
                            .flex_shrink_0()
                            .justify_center()
                            .opacity(0.35)
                            .child(icon(glyph)),
                    )
                };
            }
            title = title
                .child(
                    button(
                        "browse",
                        "Files",
                        Icon::Folder,
                        Command::Files(files::Command::Toggle),
                        cx,
                    )
                    .aria_label("Browse files"),
                )
                .child(muted("/"))
                .child(div().min_w_0().truncate().child(p.active.clone().unwrap()));
        } else {
            title = title.child(div().pl(px(7.)).font_weight(FontWeight::SEMIBOLD).child(
                if dock == Dock::Files {
                    "Files"
                } else {
                    "Changes"
                },
            ));
            if let Some(file) = &p.active {
                title = title.child(
                    button(
                        "return-file",
                        name(Path::new(file)),
                        Icon::File,
                        Command::Files(files::Command::Editor),
                        cx,
                    )
                    .aria_label(format!("Return to {}", name(Path::new(file))))
                    .min_w_0()
                    .max_w(px(154.))
                    .bg(ACTION_SECONDARY)
                    .when(p.current().is_some_and(project::Buffer::dirty), |s| {
                        s.child(dot(STATUS_INFO_FG))
                    }),
                );
            }
        }
        title = title.child(div().flex_1());
        if dock == Dock::Editor && p.tabs.len() == 1 {
            title = title.child(button(
                "close-file",
                "Close file",
                Icon::Close,
                Command::Files(files::Command::Close),
                cx,
            ));
        }
        if dock == Dock::Files {
            title = title
                .child(button(
                    "new-file",
                    "New file",
                    Icon::Note,
                    Command::Files(files::Command::New),
                    cx,
                ))
                .child(
                    button("refresh", "", Icon::Reload, Command::Refresh, cx)
                        .aria_label("Refresh files"),
                );
        } else if dock == Dock::Changes
            && !p.comparing
            && !matches!(&p.snapshot,Some(Ok(s)) if s.files.is_empty() && !s.truncated)
        {
            title = title.child(
                button(
                    "refresh-changes",
                    "",
                    Icon::Reload,
                    Command::Changes(changes::Command::Compare),
                    cx,
                )
                .aria_label("Refresh this comparison"),
            );
        }
        column()
            .track_focus(&self.dock_focus)
            .when(
                dock == Dock::Changes && self.pulls.form(&p.root).is_some(),
                |s| s.key_context("PullRequest"),
            )
            .border_2()
            .border_color(CLEAR)
            .focus_visible(|s| s.border_color(FOCUS_RING))
            .bg(SURFACE_SUNKEN)
            .h_full()
            .overflow_hidden()
            .when_some(width, |s, w| s.w(w).flex_shrink_0())
            .when(width.is_none(), |s| s.flex_1())
            .child(
                title.child(
                    button("close-dock", "", Icon::Sidebar, Command::HideDock, cx)
                        .aria_label("Hide workspace dock"),
                ),
            )
            .child(match dock {
                Dock::Editor => self.file(width.unwrap_or(space), window, cx),
                Dock::Changes => self.changes(cx),
                Dock::Files => self.files(window, cx),
            })
            .into_any_element()
    }
    // Only the row under the pointer has buttons. The keyboard and assistive
    // technology use the File menu, the command list or the list's own keys.
    fn file_actions(&self, path: &str, cx: &mut Context<Self>) -> Option<Div> {
        if !self.file_browser.hovers(path) {
            return None;
        }
        Some(
            row()
                .flex_shrink_0()
                .child(row_action(
                    "move-row",
                    format!("Rename or move {path}"),
                    Icon::Pen,
                    Command::Files(files::Command::MoveRow(path.to_owned())),
                    cx,
                ))
                .child(row_action(
                    "delete-row",
                    format!("Delete {path}"),
                    Icon::Close,
                    Command::Files(files::Command::DeleteRow(path.to_owned())),
                    cx,
                )),
        )
    }

    fn files(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.project();
        let mut items = browse::Rows::default();
        let list = column()
            .id(("files", self.index))
            .key_context("ProjectFiles")
            .flex_1()
            .overflow_y_scroll()
            .p(px(10.))
            .gap(px(2.));
        for (key, b) in p.detached_files() {
            let selected = p.active.as_ref() == Some(key);
            let actions = self.file_actions(key, cx);
            let row = button(
                format!("file-{key}"),
                key.clone(),
                Icon::File,
                Command::Files(files::Command::Open(key.clone())),
                cx,
            )
            .aria_label(if b.dirty() {
                format!("{key} · edited")
            } else {
                key.clone()
            })
            .aria_selected(selected)
            .when(selected, |s| s.bg(SURFACE_SELECTED))
            .when(b.dirty(), |s| s.child(dot(STATUS_INFO_FG)))
            .when_some(actions, |s, actions| s.child(div().flex_1()).child(actions));
            items.push(track_hover(row, key, cx), selected);
        }
        let tree = &p.files;
        for (i, (path, folder)) in tree.entries.iter().enumerate() {
            let expanded = tree.expanded(path);
            let (glyph, cmd) = if *folder {
                (
                    if expanded { Icon::Down } else { Icon::Right },
                    Command::Files(files::Command::Folder(path.clone())),
                )
            } else {
                (
                    Icon::File,
                    Command::Files(files::Command::Open(path.clone())),
                )
            };
            let row_id = |path: &str, folder: bool| {
                if folder {
                    format!("folder-{path}")
                } else {
                    format!("file-{path}")
                }
            };
            let parent = path
                .rsplit_once('/')
                .map(|(parent, _)| row_id(parent, true));
            let child = tree.first_child(i).map(|(path, dir)| row_id(path, *dir));
            let empty = expanded && child.is_none() && !tree.partial(path);
            let depth = path.matches('/').count();
            let selected = !*folder && p.active.as_ref() == Some(path);
            let dirty = !*folder && p.buffers.get(path).is_some_and(project::Buffer::dirty);
            let mut heard = path.clone();
            if *folder {
                heard.push_str(" · folder");
            }
            if tree.partial(path) {
                heard.push_str(" · partial list");
            } else if empty {
                heard.push_str(" · no visible files");
            }
            if dirty {
                heard.push_str(" · edited");
            }
            if selected {
                heard.push_str(" · selected");
            }
            let folder_key = folder.then(|| path.clone());
            let actions = if *folder {
                None
            } else {
                self.file_actions(path, cx)
            };
            let row = button(row_id(path, *folder), name(Path::new(path)), glyph, cmd, cx)
                .aria_label(heard)
                .aria_level(depth + 1)
                .aria_selected(selected)
                .when(*folder, |s| {
                    s.aria_expanded(expanded).font_weight(FontWeight::MEDIUM)
                })
                .pl(px(7. + depth.min(10) as f32 * 14.))
                .when(selected, |s| s.bg(SURFACE_SELECTED))
                .when(dirty, |s| s.child(dot(STATUS_INFO_FG)))
                .when(empty, |s| s.child(muted("No visible files")))
                .when(tree.partial(path), |s| s.child(muted("Partial list")))
                .when_some(actions, |s, actions| s.child(div().flex_1()).child(actions))
                .on_key_down(
                    cx.listener(move |app, event: &gpui::KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        if key.modifiers != Default::default() {
                            return;
                        }
                        let right = match key.key.as_str() {
                            "left" => false,
                            "right" => true,
                            _ => return,
                        };
                        if let Some(folder) = &folder_key
                            && expanded != right
                        {
                            app.act(
                                Command::Files(files::Command::Folder(folder.clone())),
                                window,
                                cx,
                            );
                        } else if let Some(target) = if right { &child } else { &parent } {
                            app.file_browser.focus_row(target.clone());
                            cx.notify();
                        }
                        cx.stop_propagation();
                    }),
                );
            items.push(track_hover(row, path, cx), selected);
        }
        if tree.partial("") {
            items.info(muted("Partial list · refresh or use Quick Open").ml(px(10.)));
        } else if tree.entries.is_empty() {
            items.info(muted("No visible files").ml(px(10.)));
        }
        let list = items.render(list, &self.file_browser, window, cx);
        column()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .flex_shrink_0()
                    .px(px(10.))
                    .pt(px(6.))
                    .gap(px(8.))
                    .child(button(
                        "new-folder",
                        "New folder",
                        Icon::Folder,
                        Command::Files(files::Command::NewFolder),
                        cx,
                    ))
                    .child(
                        muted(keys::hint(
                            "F2 rename or move · ⌘⌫ delete",
                            "F2 rename or move · Del delete",
                        ))
                        .min_w_0()
                        .truncate(),
                    ),
            )
            .child(list)
            .into_any_element()
    }
    fn changes(&self, cx: &mut Context<Self>) -> AnyElement {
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
                    .child(button(
                        "save-all",
                        "Save all",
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
        let history = matches!(p.reference.as_deref(), Some(changes::Reference::Commit(_)));
        let (title, description) = if history {
            (
                "Commit changes",
                "Saved commit compared with its first parent",
            )
        } else if p.reference.is_some() {
            ("Branch changes", "Tracked files since the branches split")
        } else {
            match p.change_scope {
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
        if p.comparing {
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
            let selected = p.reference.is_none() && p.change_scope == scope;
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
        use crate::picker::branches::Purpose;
        let controls = row()
            .flex_wrap()
            .gap(px(6.))
            .flex_shrink_0()
            .child(
                button(
                    "compare-branch",
                    "Compare…",
                    Icon::Branch,
                    Command::Worktrees(worktrees::Command::Branches(Purpose::Compare)),
                    cx,
                )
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
                .aria_label("New task worktree"),
            );
        #[cfg(feature = "window-trial")]
        let controls = controls.on_children_prepainted(window_trial::interaction::measure_history);
        list = list
            .child(scopes)
            .child(controls)
            .when_some(p.reference.as_ref(), |s, base| {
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
        let snapshot = match &p.snapshot {
            Some(Ok(s)) => s,
            Some(Err(e)) => {
                return scroll(list)
                    .child(
                        column()
                            .flex_1()
                            .justify_center()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                button(
                                    "switch-worktree",
                                    "",
                                    Icon::Branch,
                                    Command::Worktrees(worktrees::Command::Switch),
                                    cx,
                                )
                                .aria_label("Switch Git worktree"),
                            )
                            .child(muted(*e))
                            .child(
                                button(
                                    "browse-local",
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
        } else if p.reference.is_some() {
            format!("Base · {}", snapshot.base)
        } else if matches!(p.change_scope, Untracked | Unstaged) {
            String::new()
        } else if snapshot.base.is_empty() {
            "Empty tree".into()
        } else {
            format!("HEAD · {}", snapshot.base)
        };
        let clean = snapshot.files.is_empty() && !snapshot.truncated;
        // Only an up-to-date comparison can say that nothing changed.
        let checking = p.inspecting && !history;
        let outdated = p.stale && !p.inspecting;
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
            .when(p.git_writing, |s| s.child(muted("Updating Git…")))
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
        let absent = (!history && p.reference.is_none()).then(|| {
            muted("Not listed: files that Git ignores, and what is already committed, also by an agent.")
        });
        if clean {
            let (background, glyph, heading) = if checking {
                (SURFACE_RAISED, Icon::Reload, "Checking for changes…")
            } else if p.stale {
                (
                    STATUS_WARNING_BG,
                    Icon::Reload,
                    "Refresh to check for changes",
                )
            } else if !snapshot.nothing() {
                (STATUS_WARNING_BG, Icon::File, "Some changes can’t be shown")
            } else {
                let heading = match p.change_scope {
                    _ if history => "No visible file changes in this commit",
                    _ if p.reference.is_some() => "No tracked changes since the split",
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
                        } else if p.reference.is_some() {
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
            .track_scroll(&p.change_scroll)
            .child(list.flex_shrink_0());
        for (i, file) in snapshot.files.iter().enumerate() {
            let open = p.patch == Some(i);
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
                        if p.change_scope == Staged {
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
                        button(
                            ("comment-line", n),
                            "",
                            Icon::Chat,
                            Command::Changes(changes::Command::CommentLine(target)),
                            cx,
                        )
                        .aria_label(label)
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
        let list = &self.change_scroll;
        if let Some(row) = self.patch.and_then(|file| list.bounds_for_item(file + 1)) {
            list.set_offset(gpui::point(px(0.), list.bounds().top() - row.top()));
        }
    }

    /// Opens or closes a file. Its row stays under the pointer even when a file
    /// open above it closes. A row in the lower half goes to the top, so that
    /// the change has room.
    pub fn open_row(&mut self, file: usize) {
        let list = &self.change_scroll;
        let place = |file: usize| list.bounds_for_item(file + 1);
        let above = self.patch.filter(|open| *open < file).and_then(place);
        let (view, offset, row) = (list.bounds(), list.offset().y, place(file));
        self.toggle_patch(file);
        let (Some(row), true) = (row, self.patch == Some(file)) else {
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
        self.change_scroll.set_offset(gpui::point(px(0.), top));
    }

    /// The files whose place on screen matters, the most important first. At
    /// the top of the list nothing does, unless a patch is open there.
    pub fn rows_on_screen(&self) -> Vec<usize> {
        let (list, Some(Ok(snapshot))) = (&self.change_scroll, &self.snapshot) else {
            return Vec::new();
        };
        let (view, offset) = (list.bounds(), list.offset().y);
        let seen = |&file: &usize| {
            list.bounds_for_item(file + 1).is_some_and(|row| {
                row.bottom() + offset > view.top() && row.top() + offset < view.bottom()
            })
        };
        let mut rows: Vec<_> = self.patch.filter(seen).into_iter().collect();
        if offset < px(0.) {
            rows.extend((0..snapshot.files.len()).filter(seen));
        }
        rows
    }

    /// Keeps a file where it is on screen while its row moves in the list.
    pub fn hold_row(&mut self, from: usize, to: usize) {
        // The height of a closed row with the gap below it.
        const STEP: f32 = 38.;
        let list = &self.change_scroll;
        let Some(row) = list.bounds_for_item(from + 1) else {
            return;
        };
        let moved = px(STEP * (to as f32 - from as f32));
        list.set_offset(list.offset() - gpui::point(px(0.), moved));
        self.settling = Some((to, row.top() + moved));
    }

    /// Makes up for a change in the lines above the files, whose height is
    /// known only once they were drawn.
    pub fn settle_row(&mut self) {
        let list = &self.change_scroll;
        if let Some((file, top)) = self.settling.take()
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

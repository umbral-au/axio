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
                app.layout.dock_width = Some(right - ev.event.position.x);
                app.choices.dragged = Some("dock");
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
            && !p.changes.comparing
            && !matches!(&p.changes.snapshot,Some(Ok(s)) if s.files.is_empty() && !s.truncated)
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
}

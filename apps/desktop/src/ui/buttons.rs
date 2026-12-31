//! The buttons. Each one runs a command.
use super::*;

// A button as it looks and reads, before it does anything.
pub(super) fn face(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    glyph: impl Into<Option<Icon>>,
    fill: Option<Fill>,
) -> Stateful<Div> {
    let label = label.into();
    let id = id.into();
    let control = row();
    #[cfg(feature = "navigation-trial")]
    let control = control.on_children_prepainted(runner::watch(id.clone()));
    control
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .focusable()
        .tab_stop(true)
        .border_2()
        .border_color(CLEAR)
        .focus_visible(|s| s.border_color(FOCUS_RING))
        .gap(px(8.))
        .h(px(32.))
        .px(px(7.))
        .rounded(px(7.))
        .flex_shrink_0()
        .cursor_pointer()
        .hover(move |s| s.bg(fill.map_or(SURFACE_HOVER, |fill| fill.hover)))
        .active(move |s| s.bg(fill.map_or(SURFACE_ACTIVE, |fill| fill.press)))
        .when_some(fill, |s, fill| {
            s.bg(fill.rest)
                .text_color(fill.text)
                .font_weight(FontWeight::MEDIUM)
        })
        .when_some(glyph.into(), |s, glyph| s.child(icon(glyph)))
        .when(!label.is_empty(), |d| {
            d.child(div().min_w_0().truncate().child(label))
        })
}

pub(crate) fn button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    glyph: impl Into<Option<Icon>>,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    button_in(None, id, label, glyph, cmd, cx)
}

/// How wide a button with a picture gets for these words, which have the size
/// `points`.
pub(crate) fn button_width(words: &str, points: f32, window: &Window) -> gpui::Pixels {
    // The edge, the space at both ends, the picture and the gap after it. The
    // rest is for bold words.
    px(2. * (2. + 7.) + 18. + 8. + 4.) + words_width(words, points, false, window)
}

pub(crate) fn words_width(words: &str, points: f32, bold: bool, window: &Window) -> gpui::Pixels {
    let mut run = window.text_style().to_run(words.len());
    if bold {
        run.font.weight = FontWeight::SEMIBOLD;
    }
    let size = type_size(points).to_pixels(window.rem_size());
    let system = window.text_system();
    let words = system.shape_line(words.to_owned().into(), size, &[run], None);
    words.width()
}

/// A button with a tip, if it shows only a picture or has keys that its text does not name. `name` says
/// what it does, also to a screen reader. `label` is the text it shows, which is empty for a picture.
pub(crate) fn named_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    name: impl Into<gpui::SharedString>,
    glyph: impl Into<Option<Icon>>,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    let label = label.into();
    let picture = label.is_empty();
    let control = button(id, label, glyph, cmd.clone(), cx);
    if picture {
        tip(control, name, &cmd, cx)
    } else {
        keys_tip(control, name, &cmd, cx)
    }
}

pub(crate) fn button_in(
    fill: impl Into<Option<Fill>>,
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    glyph: impl Into<Option<Icon>>,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    // Stop is not one of them. It never waits for a second click.
    let sends = prompt::send_key::sends(&cmd);
    let shows = aim::only_shows(&cmd);
    let acts = cmd.rules(&rules::Open::default()).acts;
    let aim = aim::Aim::default();
    let control = face(id, label, glyph, fill.into())
        .when(shows, |s| s.capture_any_mouse_down(only_to_front))
        .when_some(acts, |s, on| aim.follow(s, on, cx));
    control.on_click(
        cx.listener(move |app, event: &gpui::ClickEvent, window, cx| {
            if turns::stop::goes_on(event, cx) {
                return;
            }
            if sends && event.is_keyboard() && !question::pressed(cx) {
                return;
            }
            // Review and Apply occupy the same space after a repaint.
            if event.click_count() > 1 && cmd.rules(&rules::Open::now(app)).once {
                return;
            }
            // Send can be where Stop was a moment ago, or something else.
            let aimed = aim.counts(event, cx);
            if matches!(cmd, Command::Turns(turns::Command::Ask))
                && (!turns::stop::may_send(event, cx) || !aimed)
            {
                app.tell("Click Send again.");
                cx.notify();
            } else if aimed {
                app.use_button(event, cmd.clone(), window, cx)
            }
        }),
    )
}

/// Goes on a button that its own click takes away. Such a click leaves the
/// keyboard where it is, so whoever writes in a file goes on there.
pub(crate) fn leaves_keyboard(button: Stateful<Div>) -> Stateful<Div> {
    button.on_any_mouse_down(|_, window, _| window.prevent_default())
}

// Stops the turn on screen with a click, which leaves the keyboard where it is.
pub(crate) fn stop_button(
    fill: impl Into<Option<Fill>>,
    id: &'static str,
    label: &str,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    face(id, label, Icon::Stop, fill.into())
        .track_focus(&turns::stop::focus(cx))
        .on_any_mouse_down(|event, window, cx| {
            window.prevent_default();
            if event.button == gpui::MouseButton::Left {
                turns::stop::mouse_down(true, event, cx);
            }
        })
        .on_click(cx.listener(|app, event: &gpui::ClickEvent, window, cx| {
            if event.is_keyboard() {
                app.use_button(event, Command::Turns(turns::Command::Stop), window, cx);
            } else {
                app.click_stop(event, window, cx);
            }
        }))
}

impl Axio {
    /// Does what a button says. That can open something which takes the
    /// keyboard before the next draw, so the card notes its button first.
    pub(super) fn use_button(
        &mut self,
        event: &gpui::ClickEvent,
        cmd: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        question::used(event, cx);
        self.note_card(window, cx);
        self.act(cmd, window, cx);
    }
}

/// What answers a request: its buttons and choices. Only a press that began once
/// the request could be answered does. The time alone decides, not `ready`, which
/// is only as new as the last draw.
pub(super) fn answers(
    mut control: Stateful<Div>,
    ready: bool,
    (run, request): (u64, u64),
    answer: turns::Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    let id = control.interactivity().element_id.clone();
    let id = id.expect("a control has an id");
    let on = id.clone();
    let control = control
        .when(!ready, |control| control.opacity(0.6))
        // Any button takes the keyboard along.
        .on_any_mouse_down(cx.listener(move |app, _, window, cx| {
            let began = question::mouse_went_down(&on, cx);
            if !app.takes(run, request, began) {
                window.prevent_default();
                // The next key is meant for the answer. On it, it could give it
                // later. Where the keyboard was, it can send or run something.
                app.focus_conversation(window, cx);
            }
        }))
        // Also while it is dimmed. GPUI forgets an old press only where a click
        // can end.
        .on_click(
            cx.listener(move |app, event: &gpui::ClickEvent, window, cx| {
                let began = question::began(event, &id, cx);
                if !turns::stop::goes_on(event, cx) && app.takes(run, request, began) {
                    app.use_button(event, Command::Turns(answer.clone()), window, cx);
                }
            }),
        );
    question::for_readers(control)
}

/// Goes on the parts of a question. Its time starts again when one of them is
/// drawn in another place.
pub(super) fn placed(
    part: question::Part,
    cx: &Context<Axio>,
) -> impl Fn(&[gpui::Bounds<gpui::Pixels>], &mut Window, &mut gpui::App) + 'static {
    let app = cx.weak_entity();
    move |items, window, cx| {
        let now = std::time::Instant::now();
        let stale = app.update(cx, |app, _| {
            let asked = app.asked.as_mut();
            asked.is_some_and(|asked| asked.placed(part, items, now))
        });
        if let Ok(true) = stale {
            let app = app.clone();
            window.on_next_frame(move |_, cx| {
                let _ = app.update(cx, |_, cx| cx.notify());
            });
        }
    }
}

// A small picture inside a row that does something itself.
pub(super) fn row_action(
    id: &'static str,
    label: String,
    glyph: Icon,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    let action = cmd.clone();
    let control = row()
        .id(id)
        .role(Role::Button)
        .h(px(24.))
        .px(px(4.))
        .flex_shrink_0()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(SURFACE_ACTIVE))
        .child(icon(glyph))
        // Keep the press away from the row, which would open the file.
        .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |app, _, window, cx| {
            cx.stop_propagation();
            app.act(action.clone(), window, cx);
        }));
    tip(control, label, &cmd, cx)
}

#[cfg(test)]
mod tests {
    use crate::decision::tests::found_in;

    // What `button`, `button_in`, `stop_button` and `face` get in each call, one text for each argument.
    fn calls(text: &str) -> Vec<(usize, Vec<String>)> {
        let mut calls = vec![];
        let names = ["button", "face"].map(|name| text.match_indices(name));
        for (at, name) in names.into_iter().flatten() {
            let before = text[..at].strip_suffix("stop_").unwrap_or(&text[..at]);
            let named = before.ends_with(|c: char| c.is_alphanumeric() || c == '_');
            let rest = &text[at + name.len()..];
            let Some(rest) = rest.strip_prefix("_in").unwrap_or(rest).strip_prefix('(') else {
                continue;
            };
            if named {
                continue;
            }
            let (mut depth, mut quoted) = (0, false);
            let mut parts = vec![String::new()];
            for c in rest.chars() {
                match c {
                    '"' => quoted = !quoted,
                    '(' | '[' | '{' if !quoted => depth += 1,
                    ')' | ']' | '}' if !quoted && depth == 0 => break,
                    ')' | ']' | '}' if !quoted => depth -= 1,
                    ',' if !quoted && depth == 0 => {
                        parts.push(String::new());
                        continue;
                    }
                    _ => {}
                }
                parts.last_mut().unwrap().push(c);
            }
            calls.push((at, parts));
        }
        calls.sort_by_key(|(at, _)| *at);
        calls
    }

    // The commands in a text, such as `("Files", "Close")`.
    fn commands(text: &str) -> impl Iterator<Item = (&str, &str)> {
        fn word(text: &str) -> &str {
            let end = text.find(|c: char| !c.is_alphanumeric() && !"_:".contains(c));
            &text[..end.unwrap_or(text.len())]
        }
        let all = text.match_indices("Command::");
        let all = all.filter(|(at, _)| !text[..*at].ends_with(':'));
        all.map(|(at, name)| {
            let rest = &text[at + name.len()..];
            let kind = word(rest);
            let inner = rest[kind.len()..].strip_prefix('(').map_or("", word);
            (kind, inner.rsplit("::").next().unwrap())
        })
    }

    #[test]
    fn a_button_whose_command_has_a_key_has_a_tip() {
        let table = include_str!("../keys/shown.rs");
        let table = table.split("Some(table! {").nth(1).unwrap();
        let table: String = table
            .split("})")
            .next()
            .unwrap()
            .split_whitespace()
            .collect();
        let known: Vec<_> = commands(&table).collect();
        for command in [("Files", "QuickOpen"), ("Turns", "Stop"), ("Sidebar", "")] {
            assert!(known.contains(&command), "{command:?}");
        }
        // These show the key in their text or beside it, or belong to a card or to the voice row, where
        // no tip comes.
        let apart = [
            (
                "chats/sidebar.rs",
                vec!["commands", "new", "open", "find", "quick-open"],
            ),
            ("search/view.rs", vec!["project-quick-open"]),
            ("ui/turn.rs", vec!["send"]),
            ("turns/decline.rs", vec!["cancel-note"]),
            (
                "voice/controls.rs",
                vec!["end-conversation", "silence", "fixture", "ask-text"],
            ),
        ];
        found_in(&["src"], |path, text| {
            let plain = calls(text).into_iter().filter_map(|(_, parts)| {
                let has_key = parts
                    .iter()
                    .any(|it| commands(it).any(|it| known.contains(&it)));
                let id = parts.into_iter().find(|part| part.contains('"'));
                id.filter(|_| has_key)
                    .map(|id| id.trim_matches('"').to_owned())
            });
            let expected = apart.iter().find(|(file, _)| path.ends_with(file));
            let expected = expected.map(|(_, ids)| ids.clone()).unwrap_or_default();
            assert_eq!(
                plain.collect::<Vec<_>>(),
                expected,
                "{} has a button that keeps its key to itself",
                path.display()
            );
            false
        });
    }

    #[test]
    fn a_button_that_can_be_only_a_picture_has_a_tip() {
        let pictures = |text: &str| -> Vec<String> {
            // The text can come from a name that is given before.
            let given = |at: usize, part: &str| {
                let before = text[..at].rsplit_once(&format!("let{part}="));
                let given = before.and_then(|(_, rest)| rest.split(';').next());
                given.is_some_and(|given| given.contains(r#"{""}"#))
            };
            let picture = |at: usize, part: &String| {
                part == r#""""# || part.contains(r#"{""}"#) || given(at, part)
            };
            let calls = calls(text).into_iter();
            let calls = calls.filter(|(at, parts)| parts.iter().any(|part| picture(*at, part)));
            calls
                .map(|(_, parts)| parts.into_iter().find(|part| part.contains('"')).unwrap())
                .collect()
        };
        for (call, id) in [
            (r#"button("a","",Icon::Up,cmd,cx)"#, Some(r#""a""#)),
            (
                r#"button_in(FILL,"b",ifsmall{""}else{"B"},None,cmd,cx)"#,
                Some(r#""b""#),
            ),
            (
                r#"letshort=ifsmall{""}else{"E"};button("e",short,None,cmd,cx)"#,
                Some(r#""e""#),
            ),
            (r#"named_button("c","","Name",Icon::Up,cmd,cx)"#, None),
            (r#"button("d","D,(b",Icon::Up,cmd,cx).child("")"#, None),
        ] {
            assert_eq!(pictures(call).first().map(String::as_str), id, "{call}");
        }
        // No tip lies over a request, and the voice row belongs to a conversation.
        let apart = [
            (
                "ui/turn.rs",
                vec![
                    r#"own("allow-command")"#,
                    r#""stop""#,
                    r#""back-chat""#,
                    r#"own("decline-note")"#,
                ],
            ),
            ("ui/questions.rs", vec![r#""stop""#]),
            // The examples above.
            ("ui/buttons.rs", vec![r#""a""#, r#""b""#, r#""e""#]),
            (
                "voice/controls.rs",
                vec![
                    r#""agent-mode""#,
                    r#""reply-voice""#,
                    r#""silence""#,
                    r#""ask-text""#,
                ],
            ),
        ];
        found_in(&["src"], |path, text| {
            let known = apart.iter().find(|(file, _)| path.ends_with(file));
            let known = known.map(|(_, ids)| ids.clone()).unwrap_or_default();
            assert_eq!(
                pictures(text),
                known,
                "{} shows only a picture",
                path.display()
            );
            false
        });
    }
}

//! Every question that Axio asks, drawn in the window. It has its own focus
//! order, so Tab cannot leave a pending decision and reach a control behind it.
use super::{StopAgent, question, theme::*};
use gpui::{
    App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, FontWeight, Keystroke,
    Modifiers, MouseButton, MouseDownEvent, Pixels, PromptButton, PromptHandle, PromptLevel,
    PromptResponse, Render, RenderablePromptHandle, Role, ScrollHandle, Window, div, prelude::*,
    px, rgba,
};
use std::time::{Duration, Instant};

/// The title, the buttons and the text of the latest question in a window.
#[cfg(feature = "window-trial")]
struct Latest(String, Vec<String>, String);

#[cfg(feature = "window-trial")]
impl gpui::Global for Latest {}

/// So that a trial can tell a question from the one before it.
#[cfg(feature = "window-trial")]
pub fn latest_title(cx: &App) -> &str {
    cx.try_global::<Latest>().map_or("", |latest| &latest.0)
}

/// What its buttons say, in the order in which they are drawn.
#[cfg(feature = "window-trial")]
pub fn latest_buttons(cx: &App) -> &[String] {
    cx.try_global::<Latest>().map_or(&[], |latest| &latest.1)
}

/// The text below its title.
#[cfg(feature = "window-trial")]
#[cfg_attr(not(unix), allow(dead_code, reason = "only a trial for Unix reads it"))]
pub fn latest_detail(cx: &App) -> &str {
    cx.try_global::<Latest>().map_or("", |latest| &latest.2)
}

/// The question that a trial asked last, in both of its programs.
#[cfg(feature = "navigation-trial")]
struct Open(gpui::WeakEntity<Decision>);

#[cfg(feature = "navigation-trial")]
impl gpui::Global for Open {}

/// Why a key may have answered nothing, for the message of a trial.
#[cfg(feature = "navigation-trial")]
pub fn latest_state(window: &Window, cx: &App) -> String {
    let Some(view) = cx.try_global::<Open>().and_then(|open| open.0.upgrade()) else {
        return "No question was there.".into();
    };
    let view = view.read(cx);
    let waits = view.astray.is_some_and(|at| at.elapsed() < question::READ);
    let mut buttons = view.buttons.iter();
    let button = buttons.find(|(_, focus)| focus.is_focused(window));
    let keyboard = button.map_or("something else", |(label, _)| label.as_ref());
    format!(
        "It was {}in its wait, with the keyboard on {keyboard:?}.",
        if waits { "" } else { "not " }
    )
}

/// Asks something in the window, with the keyboard on the button that does
/// nothing. A system's dialog can start elsewhere: on macOS, Space presses the
/// last button. Each answer carries what it stands for, so a list that varies
/// cannot mix them up.
pub fn ask<T: 'static>(
    title: &str,
    detail: &str,
    answers: Vec<(&'static str, T)>,
    window: &mut Window,
    cx: &mut App,
) -> impl Future<Output = Option<T>> + use<T> {
    ask_or("Cancel", title, detail, answers, window, cx)
}

/// Like `ask`, before a turn stops. A new press of the shortcut for Stop gives
/// the last answer.
pub fn ask_to_stop<T: 'static>(
    title: &str,
    detail: &str,
    answers: Vec<(&'static str, T)>,
    window: &mut Window,
    cx: &mut App,
) -> impl Future<Output = Option<T>> + use<T> {
    put(true, "Cancel", title, detail, answers, window, cx)
}

/// Like `ask`, with `keep` on the button that does nothing.
pub fn ask_or<T: 'static>(
    keep: &'static str,
    title: &str,
    detail: &str,
    answers: Vec<(&'static str, T)>,
    window: &mut Window,
    cx: &mut App,
) -> impl Future<Output = Option<T>> + use<T> {
    put(false, keep, title, detail, answers, window, cx)
}

fn put<T: 'static>(
    stops: bool,
    keep: &'static str,
    title: &str,
    detail: &str,
    answers: Vec<(&'static str, T)>,
    window: &mut Window,
    cx: &mut App,
) -> impl Future<Output = Option<T>> + use<T> {
    let mut buttons = vec![PromptButton::cancel(keep)];
    let mut meanings = vec![None];
    for (label, meaning) in answers {
        buttons.push(PromptButton::new(label));
        meanings.push(Some(meaning));
    }
    cx.set_prompt_builder(move |_, title, detail, buttons, handle, window, cx| {
        prompt(stops, title, detail, buttons, handle, window, cx)
    });
    let reply = window.prompt(PromptLevel::Info, title, Some(detail), &buttons, cx);
    cx.reset_prompt_builder();
    async move { meant_by(reply.await.ok(), meanings) }
}

// The buttons vary with what a question can offer, so a number alone would
// mean one thing here and another there.
fn meant_by<T>(pressed: Option<usize>, meanings: Vec<Option<T>>) -> Option<T> {
    meanings.into_iter().nth(pressed?)?
}

fn prompt(
    stops: bool,
    title: &str,
    detail: Option<&str>,
    buttons: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let Some(cancel) = buttons.iter().position(PromptButton::is_cancel) else {
        let level = PromptLevel::Info;
        return gpui::fallback_prompt_renderer(level, title, detail, buttons, handle, window, cx);
    };
    #[cfg(feature = "window-trial")]
    cx.set_global(Latest(
        title.to_owned(),
        buttons.iter().map(|b| b.label().to_string()).collect(),
        detail.unwrap_or_default().to_owned(),
    ));
    let again = stops.then(|| Again::on(cx.compositor_name()));
    let view = cx.new(|cx| Decision {
        since: Instant::now(),
        title: title.to_owned(),
        detail: detail.unwrap_or_default().to_owned(),
        buttons: buttons
            .iter()
            .map(|b| (b.label().clone(), cx.focus_handle()))
            .collect(),
        cancel,
        pressed: None,
        astray: None,
        miscount: Miscount::default(),
        again,
        scroll: ScrollHandle::new(),
    });
    #[cfg(feature = "navigation-trial")]
    cx.set_global(Open(view.downgrade()));
    #[cfg(axio_appkit)]
    let words = format!("{title} {}", detail.unwrap_or_default());
    view.update(cx, |_, cx| {
        super::ui::watch_front(window, cx, Decision::start_again);
        cx.on_next_frame(window, move |_, _, cx| {
            // VoiceOver may name only the button that has the keyboard, and it
            // says this after that.
            #[cfg(axio_appkit)]
            super::transcript::announce(&words);
            // The scroll extent is known after layout.
            cx.notify()
        })
    });
    handle.with_view(view, window, cx)
}

/// Whether a click or a tap of a key was meant for the question, which was
/// `shown` for so long when it went down. It can come up under a pointer that
/// still clicks what was there before, like the question before this one. The
/// click that brings the window to the front was meant for the window.
fn meant(event: &ClickEvent, shown: Option<Duration>) -> bool {
    let first = event.first_focus();
    let read = shown.is_some_and(|shown| shown >= question::READ);
    // Letting go of any button ends in a click if the left one is down.
    let left = event.standard_click();
    read && (event.is_keyboard() || (event.click_count() == 1 && !first && left))
}

/// Whether a key belongs to somebody who still writes elsewhere. Those that
/// move, scroll and answer are for the question. Every other one is not, and
/// neither is a shortcut, which can paste.
fn writes(key: &Keystroke) -> bool {
    let shift = Modifiers::shift();
    match key.key.as_str() {
        "tab" => key.modifiers != shift && key.modifiers.modified(),
        "enter" | "space" | "escape" | "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
            key.modifiers.modified()
        }
        _ => true,
    }
}

#[derive(Debug, PartialEq)]
enum Tab {
    Moves,
    /// Somebody still writes elsewhere.
    Astray,
    Nothing,
}

/// What a Tab does that finds the question there for so long. One that is down
/// since before the question was not meant for it.
fn tab(repeats: bool, shown: Duration) -> Tab {
    if repeats {
        Tab::Nothing
    } else if shown < question::READ {
        Tab::Astray
    } else {
        Tab::Moves
    }
}

/// Somebody who counts the presses of Tab expects the keyboard elsewhere after
/// one that moved nothing, and still does after the next one.
#[derive(Default)]
struct Miscount {
    skipped: bool,
    since: Option<Instant>,
}

impl Miscount {
    fn tab(&mut self, does: &Tab, at: Instant) {
        // One that went astray moves nothing either, and has a time of its own.
        if *does == Tab::Astray {
            return;
        }
        let skips = *does == Tab::Nothing;
        if std::mem::replace(&mut self.skipped, skips) || skips {
            self.since = Some(at);
        }
    }

    /// How long the keyboard had surely been where it is seen when a key went
    /// down. Only the button that does nothing takes one that came too soon.
    fn shown(&self, at: Instant) -> Duration {
        self.since
            .map_or(Duration::MAX, |since| at.saturating_duration_since(since))
    }
}

/// The shortcut for Stop answers its own question when it is pressed anew. The
/// press that opened it can still be down, and its repeats must not.
struct Again {
    /// How long the shortcut has to be up before a press is a new one. This is
    /// nothing on macOS. AppKit keeps the release to itself while Command is
    /// down, but it marks each repeat.
    pause: Option<Duration>,
    /// When it last came up since the question is there.
    up: Option<Instant>,
}

impl Again {
    /// X11 marks no repeat, and can send a release right before each of them.
    const PAIR: Duration = Duration::from_millis(100);

    fn on(system: &str) -> Self {
        let pause = if system == "X11" {
            Self::PAIR
        } else {
            Duration::ZERO
        };
        Self {
            pause: (!cfg!(target_os = "macos")).then_some(pause),
            up: None,
        }
    }

    fn is_shortcut(key: &Keystroke, keymap: &gpui::Keymap) -> bool {
        let mut own = keymap.bindings_for_action(&StopAgent);
        own.any(|own| own.match_keystrokes(std::slice::from_ref(key)) == Some(false))
    }

    /// Whether this key is the one of the shortcut, whatever else is held. Another
    /// one can have been down since before it.
    fn is_period(key: &Keystroke) -> bool {
        key.key == "."
    }

    /// If in doubt it is not. Then the next press is.
    fn is_new(&mut self, repeats: bool, at: Instant) -> bool {
        // It is down again now, whichever press this is.
        let up = self.up.take();
        let rested = |pause| up.is_some_and(|up| at - up >= pause);
        !repeats && self.pause.is_none_or(rested)
    }
}

struct Decision {
    since: Instant,
    title: String,
    detail: String,
    buttons: Vec<(gpui::SharedString, FocusHandle)>,
    cancel: usize,
    /// How long the question had been there when the mouse went down on an
    /// answer. A press that does not count leaves nothing here, however long it
    /// is held, and neither does one that a key or another press came into.
    pressed: Option<Duration>,
    /// When a key or a press last came in that was not meant for the question.
    astray: Option<Instant>,
    miscount: Miscount,
    /// Only for the question whether a turn stops.
    again: Option<Again>,
    scroll: ScrollHandle,
}

impl EventEmitter<PromptResponse> for Decision {}

impl Focusable for Decision {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.buttons[self.cancel].1.clone()
    }
}

impl Decision {
    // The mouse went down on an answer. That would take the keyboard along, and
    // the next Return would give the answer that the click did not.
    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        let shown = self.since.elapsed();
        let counts = event.button == MouseButton::Left
            && event.click_count == 1
            && !super::ui::brings_to_front(event, window)
            && shown >= question::READ;
        self.pressed = counts.then_some(shown);
        if !counts {
            self.go_astray(window, cx);
        }
    }

    /// How long the question had been there when a key went down.
    fn shown(&self, at: Instant) -> Duration {
        #[cfg(feature = "navigation-trial")]
        if super::runner::front::LOOKED.get() {
            return question::READ;
        }
        at.saturating_duration_since(self.since)
    }

    // Nobody read it behind another window. A press from there was not made on
    // it either, and the answer that has the keyboard was chosen before.
    fn start_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.since = Instant::now();
        self.pressed = None;
        if let Some(again) = &mut self.again {
            // The other window can have got the release.
            again.up = None;
        }
        question::came_back(cx);
        self.go_astray(window, cx);
    }

    // The keyboard goes back to the button that does nothing, and keys that come
    // right after are not meant for the question either.
    fn go_astray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.astray = Some(Instant::now());
        window.focus(&self.buttons[self.cancel].1, cx);
    }

    fn cycle(&self, reverse: bool, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.buttons.len();
        let current = self
            .buttons
            .iter()
            .position(|(_, focus)| focus.is_focused(window));
        let next = current.map_or(self.cancel, |i| {
            (i + if reverse { count - 1 } else { 1 }) % count
        });

        window.focus(&self.buttons[next].1, cx);
    }
}

/// Scrolls with a key that does that, or says that it is another one.
pub fn scroll_key(scroll: &ScrollHandle, key: &str) -> bool {
    let (page, most) = (scroll.bounds().size.height, scroll.max_offset().y);
    let mut offset = scroll.offset();
    let Some(y) = scrolled(key, offset.y, page, most) else {
        return false;
    };
    offset.y = y;
    scroll.set_offset(offset);
    true
}

fn scrolled(key: &str, from: Pixels, page: Pixels, most: Pixels) -> Option<Pixels> {
    let dy = match key {
        "up" => px(32.),
        "down" => -px(32.),
        "pageup" => page,
        "pagedown" => -page,
        "home" => most,
        "end" => -most,
        _ => return None,
    };
    Some((from + dy).clamp(-most, px(0.)))
}

#[test]
fn keys_reach_both_ends_of_a_list_and_no_further() {
    let (page, most) = (px(208.), px(104.));
    let press = |key: &str, times: usize, from: Pixels| {
        (0..times).fold(from, |y, _| scrolled(key, y, page, most).unwrap())
    };
    for (key, times) in [("end", 1), ("pagedown", 1), ("down", 4), ("down", 9)] {
        assert_eq!(press(key, times, px(0.)), -most, "{key}");
    }
    for (key, times) in [("home", 1), ("pageup", 1), ("up", 4), ("up", 9)] {
        assert_eq!(press(key, times, -most), px(0.), "{key}");
    }
    assert_eq!(press("down", 1, px(0.)), px(-32.));
    assert_eq!(scrolled("enter", px(0.), page, most), None);
}

impl Render for Decision {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !super::ui::in_front(window) {
            self.start_again(window, cx);
        }
        // A completed load behind the dialog may have moved keyboard focus.
        if !self
            .buttons
            .iter()
            .any(|(_, focus)| focus.is_focused(window))
        {
            window.focus(&self.buttons[self.cancel].1, cx);
        }
        let size = window.viewport_size();
        let body = div()
            .id("decision-detail")
            .min_h_0()
            .max_h((size.height * 0.5).min(px(400.)))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .text_size(type_size(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
            .when(!self.detail.is_empty(), |s| {
                s.child(
                    div()
                        .mt(px(10.))
                        .text_color(TEXT_SECONDARY)
                        .child(self.detail.clone()),
                )
            });
        let buttons = self
            .buttons
            .iter()
            .enumerate()
            .map(|(index, (label, focus))| {
                let button = div()
                    .id(("decision-button", index))
                    .track_focus(focus)
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .border_2()
                    .border_color(CLEAR)
                    .focus(|s| s.border_color(FOCUS_RING))
                    .bg(ACTION_SECONDARY)
                    .hover(|s| s.bg(SURFACE_HOVER))
                    .active(|s| s.bg(SURFACE_ACTIVE))
                    .cursor_pointer()
                    .rounded(px(7.))
                    .px(px(12.))
                    .py(px(7.))
                    .child(label.clone())
                    .when(index != self.cancel, |button| {
                        button.on_any_mouse_down(cx.listener(|view, event, window, cx| {
                            view.press(event, window, cx);
                        }))
                    })
                    .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                        // A press counts from when it went down. A key held since
                        // before the button had the keyboard was not meant for it.
                        let keyboard = event.is_keyboard();
                        let press = view.pressed.take();
                        let tap = question::tapped_at(cx)
                            .map(|at| view.shown(at).min(view.miscount.shown(at)));
                        let meant = meant(event, if keyboard { tap } else { press });
                        // The space between two words is no answer either.
                        let astray =
                            keyboard && view.astray.is_some_and(|at| at.elapsed() < question::READ);
                        if !astray && (index == view.cancel || meant) {
                            question::used(event, cx);
                            cx.emit(PromptResponse(index));
                        }
                        cx.stop_propagation();
                    }));
                question::for_readers(button)
            });
        let actions = div()
            .flex()
            .flex_wrap()
            .flex_shrink_0()
            .justify_end()
            .gap(px(8.))
            .children(buttons);
        #[cfg(feature = "window-trial")]
        let actions =
            actions.on_children_prepainted(super::window_trial::interaction::measure_buttons);
        let panel = div();
        #[cfg(feature = "window-trial")]
        let panel = {
            let scroll = self.scroll.clone();
            panel.on_children_prepainted(move |items, _, _| {
                super::window_trial::interaction::measure_decision(items, &scroll)
            })
        };
        let panel = panel
            .id("decision")
            .role(Role::AlertDialog)
            .aria_label(self.title.clone())
            .aria_description(self.detail.clone())
            .flex()
            .flex_col()
            .w((size.width - px(40.)).min(px(650.)))
            .max_h(size.height - px(32.))
            .rounded(px(12.))
            .bg(SURFACE_PANEL)
            .border_1()
            .border_color(BORDER_STRONG)
            .p(px(18.))
            .gap(px(10.))
            .text_size(type_size(14.))
            .text_color(TEXT_PRIMARY)
            .child(body)
            .when(self.scroll.max_offset().y > px(0.), |panel| {
                let hint = if self.scroll.max_offset().y + self.scroll.offset().y > px(0.) {
                    "More below · Page Down to read"
                } else {
                    "End of details · Page Up to review"
                };
                panel.child(
                    div()
                        .text_color(TEXT_SECONDARY)
                        .text_size(type_size(13.))
                        .child(hint),
                )
            })
            .child(actions);
        question::followed(div())
            .key_context("Decision")
            .absolute()
            .inset_0()
            .size_full()
            .occlude()
            .bg(rgba(0x00000090))
            .flex()
            .items_center()
            .justify_center()
            .child(panel)
            .capture_any_mouse_down(cx.listener(|view, _, _, _| view.pressed = None))
            .capture_key_down(cx.listener(|view, _, _, _| view.pressed = None))
            .capture_key_up(cx.listener(|view, e: &gpui::KeyUpEvent, _, _| {
                if let Some(again) = view
                    .again
                    .as_mut()
                    .filter(|_| Again::is_period(&e.keystroke))
                {
                    again.up = Some(Instant::now());
                }
            }))
            .on_modifiers_changed(cx.listener(|view, e: &gpui::ModifiersChangedEvent, _, _| {
                if let Some(again) = view.again.as_mut().filter(|_| !e.modifiers.control) {
                    again.up = Some(Instant::now());
                }
            }))
            .on_key_down(cx.listener(|view, e: &gpui::KeyDownEvent, window, cx| {
                let key = &e.keystroke;
                let own = Again::is_shortcut(key, &cx.key_bindings().borrow());
                // With Alt it is another shortcut, but the period is down again.
                let down = |_: &&mut Again| own || Again::is_period(key);
                if let Some(again) = view.again.as_mut().filter(down) {
                    let new = again.is_new(e.is_held, Instant::now());
                    if own {
                        if new {
                            cx.emit(PromptResponse(view.buttons.len() - 1));
                        } else {
                            view.go_astray(window, cx);
                        }
                        cx.stop_propagation();
                        return;
                    }
                }
                if writes(key) {
                    // A question can open after a look at the disk, in the middle
                    // of a word. A Tab from there chose no button.
                    view.go_astray(window, cx);
                    // The system may still want a shortcut, such as ⌘H.
                    if !(key.modifiers.platform || key.modifiers.control) {
                        cx.stop_propagation();
                    }
                    return;
                }
                if key.key == "tab" {
                    let does = tab(
                        e.is_held || question::tab_repeats(cx),
                        view.shown(Instant::now()),
                    );
                    view.miscount.tab(&does, Instant::now());
                    match does {
                        Tab::Moves => view.cycle(key.modifiers.shift, window, cx),
                        Tab::Astray => view.go_astray(window, cx),
                        Tab::Nothing => {}
                    }
                    cx.stop_propagation();
                    return;
                }
                if key.modifiers != Default::default() {
                    return;
                }
                if key.key == "escape" {
                    cx.emit(PromptResponse(view.cancel));
                } else if scroll_key(&view.scroll, &key.key) {
                    cx.notify();
                } else {
                    return;
                }
                cx.stop_propagation();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys;
    use gpui::{MouseClickEvent, MouseUpEvent};

    // The system's dialog can start the keyboard on a button that does
    // something, and it knows neither a held key nor a click that came too soon.
    #[test]
    fn every_question_is_asked_from_this_file() {
        let around = found_in(&["src", "tests"], |path, text| {
            let mut calls = text.split(".prompt(").skip(1);
            let system = ["PromptLevel", "PromptButton", "prompt_builder"];
            !path.ends_with("decision.rs")
                && (calls.any(|rest| !rest.starts_with(')'))
                    || system.iter().any(|name| text.contains(name)))
        });
        assert!(around.is_empty(), "they ask the system: {around:#?}");
    }

    // One of the Mac's trial programs has no `window_trial`. What a trial plays
    // for the app belongs in `runner`, which both have.
    #[test]
    fn the_app_only_lets_a_window_trial_measure() {
        // In two parts, or this file would find itself.
        let from = ["window_trial", "::"].concat();
        let decides = |text: &str| {
            let mut uses = text.split(&from).skip(1);
            uses.any(|rest| {
                let end = rest.find(|c: char| !c.is_alphanumeric() && !"_:".contains(c));
                let name = rest[..end.unwrap_or(rest.len())].rsplit("::").next();
                !name.is_some_and(|name| name.starts_with("measure_"))
            })
        };
        assert!(decides(&format!("if{from}interaction::FRONT.get()")));
        assert!(!decides(&format!("{from}interaction::measure_page)")));
        let around = found_in(&["src"], |_, text| decides(text));
        assert!(around.is_empty(), "a trial plays there: {around:#?}");
    }

    // The files in which `finds` says yes. Their text comes without spaces.
    fn found_in(
        folders: &[&str],
        finds: impl Fn(&std::path::Path, &str) -> bool,
    ) -> Vec<std::path::PathBuf> {
        let mut around = Vec::new();
        let mut folders: Vec<_> = folders.iter().map(std::path::PathBuf::from).collect();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|it| it == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    let text: String = text.split_whitespace().collect();
                    if finds(&path, &text) {
                        around.push(path);
                    }
                }
            }
        }
        around.sort();
        around
    }

    // Tab and Return can be the first two keys after a word that somebody was
    // writing when the question came up.
    #[test]
    fn a_tab_moves_only_once_the_question_could_be_read() {
        let soon = question::READ - Duration::from_millis(1);
        for (repeats, shown, does) in [
            (false, Duration::ZERO, Tab::Astray),
            (false, soon, Tab::Astray),
            (false, question::READ, Tab::Moves),
            (true, soon, Tab::Nothing),
            (true, question::READ, Tab::Nothing),
        ] {
            assert_eq!(tab(repeats, shown), does, "{repeats} {shown:?}");
        }
    }

    #[test]
    fn no_answer_comes_right_after_a_tab_that_moved_nothing() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut miscount = Miscount::default();
        miscount.tab(&Tab::Moves, at(0));
        let answers = |miscount: &Miscount, ms| {
            // It counts from when the key went down, however long it is held.
            meant(&ClickEvent::default(), Some(miscount.shown(at(ms))))
        };
        assert!(answers(&miscount, 50), "a Tab alone made it wait");
        miscount.tab(&Tab::Nothing, at(120));
        assert!(!answers(&miscount, 350) && !answers(&miscount, 819));
        assert!(answers(&miscount, 820));
        // The next one, however late, doesn't end where it was counted to.
        miscount.tab(&Tab::Moves, at(1000));
        assert!(!answers(&miscount, 1699) && answers(&miscount, 1700));
        miscount.tab(&Tab::Moves, at(2000));
        assert!(answers(&miscount, 2000), "it never ends");
        // One that came before the question could be read doesn't move either.
        miscount.tab(&Tab::Nothing, at(3000));
        miscount.tab(&Tab::Astray, at(3230));
        miscount.tab(&Tab::Moves, at(4030));
        assert!(!answers(&miscount, 4180), "the step after it was forgotten");
        assert!(answers(&miscount, 4730));
    }

    #[test]
    fn the_shortcut_that_opened_a_question_answers_it_when_it_is_pressed_anew() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let after = |pause| Again { pause, up: None };
        let mut mac = after(None);
        assert!(!mac.is_new(true, at(500)), "it is held");
        assert!(mac.is_new(false, at(600)), "a new press was lost");

        for pause in [Duration::ZERO, Again::PAIR] {
            let mut again = after(Some(pause));
            for ms in [500, 530, 60_000] {
                assert!(!again.is_new(false, at(ms)), "it never came up, {ms}");
            }
            again.up = Some(at(60_000));
            assert!(!again.is_new(true, at(61_000)), "a repeat with a mark");
            again.up = Some(at(60_000));
            assert!(again.is_new(false, at(60_100)), "a new press was lost");
            // It has no end.
            again.up = Some(at(60_000));
            assert!(again.is_new(false, at(900_000)));
        }
    }

    #[test]
    fn a_repeat_that_comes_as_a_release_and_a_press_is_no_new_press() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut again = Again {
            pause: Some(Again::PAIR),
            up: None,
        };
        for ms in (500..3000).step_by(30) {
            for later in [0, 20, 99] {
                again.up = Some(at(ms));
                assert!(!again.is_new(false, at(ms + later)), "at {ms}");
            }
        }
        again.up = Some(at(3000));
        assert!(again.is_new(false, at(3100)), "a new press was lost");
    }

    #[test]
    fn a_release_before_a_repeat_says_nothing_about_the_next_one() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut again = Again {
            pause: Some(Again::PAIR),
            up: None,
        };
        // GPUI drops the release before a repeat, unless the two come apart.
        again.up = Some(at(500));
        for ms in (501..2000).step_by(30) {
            assert!(!again.is_new(false, at(ms)), "it is held, {ms}");
        }
        again.up = Some(at(2000));
        assert!(again.is_new(false, at(2150)), "a new press was lost");
    }

    #[test]
    fn only_the_shortcut_itself_and_ctrl_say_that_it_came_up() {
        let mut keymap = gpui::Keymap::default();
        keymap.add_bindings(keys::bindings());
        let is = |key| Again::is_shortcut(&Keystroke::parse(key).unwrap(), &keymap);
        assert!(is(keys::hint("cmd-.", "ctrl-.")));
        for key in [".", "ctrl-alt-.", "cmd-shift-.", "cmd-,", "enter", "escape"] {
            assert!(!is(key), "{key}");
        }
        assert!(Again::is_period(&Keystroke::parse(".").unwrap()));
        assert!(Again::is_period(&Keystroke::parse("ctrl-.").unwrap()));
        // It can have been down since before the shortcut.
        for key in ["a", "enter", "space", "ctrl-a"] {
            assert!(!Again::is_period(&Keystroke::parse(key).unwrap()), "{key}");
        }
    }

    #[test]
    fn an_answer_is_what_its_button_says_and_nothing_else() {
        let offers = || vec![None, Some('a'), Some('b')];
        assert_eq!(meant_by(Some(1), offers()), Some('a'));
        assert_eq!(meant_by(Some(2), offers()), Some('b'));
        // The same number, once the question had one button less.
        let fewer = || vec![None, Some('b')];
        assert_eq!(meant_by(Some(1), fewer()), Some('b'));
        for nothing in [None, Some(0), Some(2)] {
            assert_eq!(meant_by(nothing, fewer()), None);
        }
    }

    #[test]
    fn every_key_that_is_not_for_the_question_counts_as_writing() {
        let writes = |key| writes(&Keystroke::parse(key).unwrap());
        for key in [
            "x",
            "shift-x",
            "7",
            "é",
            "alt-q",
            "cmd-v",
            "ctrl-v",
            "cmd-z",
            "backspace",
            "shift-left",
            "shift-down",
            "shift-space",
            "shift-enter",
            "cmd-enter",
            "ctrl-tab",
            "f5",
            "left",
            "right",
        ] {
            assert!(writes(key), "{key}");
        }
        for key in [
            "space",
            "enter",
            "tab",
            "shift-tab",
            "escape",
            "up",
            "down",
            "pageup",
            "pagedown",
            "home",
            "end",
        ] {
            assert!(!writes(key), "{key}");
        }
    }

    #[test]
    fn a_click_meant_for_the_question_before_does_not_answer() {
        let click = |click_count| {
            let up = MouseUpEvent {
                click_count,
                ..Default::default()
            };
            ClickEvent::Mouse(MouseClickEvent {
                up,
                ..Default::default()
            })
        };
        let read = question::READ;
        assert!(!meant(&click(2), Some(read * 2)), "a double click answered");
        assert!(!meant(&click(1), Some(read / 2)), "it was not read yet");
        assert!(!meant(&click(1), None), "a click without a press answered");
        assert!(meant(&click(1), Some(read)));
        let mut first = MouseClickEvent::default();
        (first.down.first_mouse, first.up.click_count) = (true, 1);
        let first = ClickEvent::Mouse(first);
        assert!(
            !meant(&first, Some(read * 2)),
            "the click to the front answered"
        );
        let mut other = MouseClickEvent::default();
        (other.up.button, other.up.click_count) = (MouseButton::Right, 1);
        let other = ClickEvent::Mouse(other);
        assert!(!meant(&other, Some(read)), "another button came up");
        // Tab can have moved the keyboard to an answer already.
        let key = ClickEvent::default();
        assert!(key.is_keyboard() && meant(&key, Some(read)));
        assert!(!meant(&key, Some(read / 2)), "a key came too soon");
        assert!(!meant(&key, None), "a held key answered");
    }
}

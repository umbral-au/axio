//! A tip: the name of a control and the keys that run its command, beside it after a short wait.
use super::*;
use gpui::{Anchor, Bounds, Entity, Pixels, SharedString, WeakEntity, anchored};
use std::{cell::Cell, rc::Rc, sync::Arc};

/// Gives a control a tip. `name` is also its spoken name, and the keys are the ones that run its
/// command where the keyboard is, so what is shown, what is said and what works are the same.
///
/// ```ignore
/// tip(control, "Hide sidebar", &Command::Sidebar, cx)
/// ```
pub(crate) fn tip(
    control: Stateful<Div>,
    name: impl Into<SharedString>,
    cmd: &Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    let name = name.into();
    let control = control
        .aria_label(name.clone())
        .when_some(keys::shown(cmd, cx), |control, keys| {
            control.aria_description(keys.spoken)
        });
    with_tip(control, name, Some(cmd.clone()), cx)
}

/// The same for a control whose text says all but its keys: a tip where it has keys, else only the name.
pub(crate) fn keys_tip(
    control: Stateful<Div>,
    name: impl Into<SharedString>,
    cmd: &Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    if keys::shown(cmd, cx).is_some() {
        tip(control, name, cmd, cx)
    } else {
        control.aria_label(name.into())
    }
}

/// Gives a label, which runs no command, the same tip. Its `aria_label` stays the text it shows, and
/// `words` are the description read after that. The keyboard does not stop at it.
///
/// ```ignore
/// label_tip(muted("Half full").id("room").aria_label("Half full"), "50 of 100 pages", cx)
/// ```
pub(crate) fn label_tip(
    label: Stateful<Div>,
    words: impl Into<SharedString>,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    words_tip(label.role(Role::Label), words, cx)
}

/// The same for a control that has its name already and says more in its tip than its name and keys.
pub(crate) fn words_tip(
    control: Stateful<Div>,
    words: impl Into<SharedString>,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    let words = words.into();
    let control = control.aria_description(words.clone());
    with_tip(control, words, None, cx)
}

fn with_tip(
    control: Stateful<Div>,
    name: SharedString,
    cmd: Option<Command>,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    let (control, at) = measured(control);
    let app = cx.weak_entity();
    control.tooltip(move |_, cx| {
        let tip = Tip {
            chat: app
                .upgrade()
                .map(|app| app.read(cx).project().chat().own.clone()),
            app: app.clone(),
            name: name.clone(),
            cmd: cmd.clone(),
            at: at.clone(),
        };
        let tip: Entity<_> = cx.new(|_| tip);
        tip.into()
    })
}

/// Where a control stands in the window, known once it was drawn. Call this after its other children.
pub(super) fn measured(control: Stateful<Div>) -> (Stateful<Div>, Rc<Cell<Bounds<Pixels>>>) {
    let at = Rc::<Cell<Bounds<Pixels>>>::default();
    let drawn = at.clone();
    let place = canvas(move |bounds, _, _| drawn.set(bounds), |_, _, _, _| {});
    let control = control.child(place.absolute().top_0().left_0().size_full());
    (control, at)
}

struct Tip {
    app: WeakEntity<Axio>,
    chat: Option<Arc<()>>,
    name: SharedString,
    cmd: Option<Command>,
    at: Rc<Cell<Bounds<Pixels>>>,
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // It must not cover what somebody has to read. What it says about one chat may be wrong for the
        // next, whose label stands in the same place.
        let quiet = self.app.upgrade().is_none_or(|app| {
            let app = app.read(cx);
            let now = &app.project().chat().own;
            let here = self
                .chat
                .as_ref()
                .is_some_and(|chat| Arc::ptr_eq(chat, now));
            !here || app.awaits_answer(window)
        });
        let keys = self.cmd.as_ref().and_then(|cmd| keys::shown(cmd, cx));
        let name = div().child(self.name.clone());
        let keys = keys.map(|keys| (keys.shown.clone(), muted(keys.shown)));
        // Its words as they are drawn, for a trial that has them written out.
        #[cfg(feature = "navigation-trial")]
        let name =
            name.on_children_prepainted(runner::watch(format!("tip-name {}", self.name).into()));
        #[cfg(feature = "navigation-trial")]
        let keys = keys.map(|(shown, keys)| {
            let id = format!("tip-keys {shown}").into();
            (shown, keys.on_children_prepainted(runner::watch(id)))
        });
        let words = row()
            .gap(px(8.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(SURFACE_RAISED)
            .border_1()
            .border_color(BORDER_STRONG)
            .shadow_md()
            .text_color(TEXT_PRIMARY)
            .text_size(type_size(12.))
            .child(name)
            .children(keys.map(|(_, keys)| keys));
        #[cfg(feature = "navigation-trial")]
        let words = words.on_children_prepainted(runner::watch("tip".into()));
        // GPUI puts a tip at the pointer, over the control. Above it, a tip leaves the line below the
        // message box free, which says whether Axio asks before it sends. At the top edge of the window
        // GPUI moves it below.
        div().when(!quiet, |tip| {
            tip.child(
                anchored()
                    .attach(self.at.get(), Anchor::TopCenter)
                    .anchor(Anchor::BottomCenter)
                    .offset(point(px(0.), px(-6.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(words),
            )
        })
    }
}

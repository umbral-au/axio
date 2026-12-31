//! Tells someone who looks elsewhere that an agent needs them, failed or is
//! done. Each of the three is off until the user switches it on, and only
//! that lets the system ask for its permission.
use crate::*;
use drafts::notifications::Unsaved;
use gpui::{AnyWindowHandle, Task, WeakEntity};
use std::time::{Duration, Instant};
pub use system::Permission;
use system::System;
use watch::{Look, Step, Watch};

mod system;
#[cfg(test)]
mod tests;
mod watch;

#[cfg(feature = "navigation-trial")]
pub type Os = system::Made;
#[cfg(not(feature = "navigation-trial"))]
pub type Os = system::Real;

pub fn os() -> Os {
    #[cfg(feature = "navigation-trial")]
    return system::Made::default();
    #[cfg(not(feature = "navigation-trial"))]
    system::Real
}

/// Sets the notifications of this start of Axio apart from earlier ones.
pub fn name() -> String {
    format!("axio-{}-{}", drafts::now(), std::process::id())
}

const OFFER: &str = "Axio can tell you when an agent needs you. Switch it on in Settings.";
const NEWER: &str = "A newer version of Axio saved when to notify you, and Axio leaves that as it is. What you choose here lasts until Axio closes.";
// The answer to the system's question is looked for this often. After two
// minutes it can take until tomorrow, and is looked for less often.
const POLL: Duration = Duration::from_millis(250);
const POLLS: usize = 480;
const LATE: Duration = Duration::from_secs(1);

/// The most urgent first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Needs,
    Failed,
    Done,
}
pub const KINDS: [Kind; 3] = [Kind::Needs, Kind::Failed, Kind::Done];

impl Kind {
    pub fn row(self) -> &'static str {
        match self {
            Self::Needs => "Tell me when an agent needs me",
            Self::Failed => "Tell me when an agent fails",
            Self::Done => "Tell me when an agent is done",
        }
    }
}

/// What the user chose, and whether Axio has offered it.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Choice {
    pub on: [bool; 3],
    pub offered: bool,
}

impl From<[bool; 3]> for Choice {
    fn from(on: [bool; 3]) -> Self {
        Self { on, offered: false }
    }
}

impl Choice {
    pub fn any(self) -> bool {
        self.on.contains(&true)
    }
}

/// How a row in Settings stands, which is what a press on it does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stands {
    /// A press switches it, and this is how it is now.
    Switch(bool),
    /// The system has not answered. A press takes it back or asks again.
    Open,
    /// A press leads to the system's settings.
    Elsewhere,
    /// Nothing can be shown here, so a press does nothing.
    Never,
}

/// What pressing a row does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pressed {
    Off,
    /// Looks up the permission. `hear` has what follows.
    Looks,
    /// Only the system's settings can change it.
    Settings,
}

/// What came of a press.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Heard {
    Asks,
    On,
    /// The user allowed it without a press in Axio.
    Granted,
    Denied,
    Unavailable,
}

impl Heard {
    pub fn says(self) -> &'static str {
        match self {
            Self::Asks => "Answer the question from macOS.",
            // Nobody says there whether anything shows them.
            Self::On | Self::Granted if cfg!(target_os = "linux") => {
                "While Axio is open, it sends notifications to your desktop."
            }
            Self::On | Self::Granted => "Axio will tell you while it is open.",
            Self::Denied => {
                "macOS doesn’t let Axio show notifications. Allow them in System Settings, then come back."
            }
            Self::Unavailable if cfg!(target_os = "macos") => {
                "This copy of Axio can’t show notifications."
            }
            Self::Unavailable if cfg!(windows) => "Axio can’t show notifications on Windows yet.",
            Self::Unavailable => "Axio found no session bus to send notifications to.",
        }
    }
}

/// Where a click leads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    /// The chat of this turn.
    Chat(u64),
    Activity,
}

pub struct TellMe<S> {
    pub system: S,
    choice: Choice,
    // Pressed, or on before, and the system does not allow it.
    wanted: [bool; 3],
    // The number of the last answer from the system that was taken in, and
    // what it was.
    heard: u64,
    now: Permission,
    // The number of the last look.
    due: u64,
    // The look for the row that the user pressed, until they were told what
    // came of it.
    pressed: Option<u64>,
    // The system's own question is open.
    asks: bool,
    // The user left while an agent worked.
    left: bool,
    // How often the open answer was looked for, while a loop does so.
    polls: Option<usize>,
    // An answer changed what Settings has to show.
    fresh: bool,
    // The choice is in its file.
    kept: bool,
    // The tag of the last click that was not followed yet.
    clicked: Option<String>,
    watch: Watch,
    // What was up when the last switch went off.
    dropped: Vec<String>,
}

impl<S: System> TellMe<S> {
    pub fn new(system: S, name: String) -> Self {
        let (heard, now) = system.permission();
        Self {
            system,
            choice: Choice::default(),
            wanted: [false; 3],
            heard,
            now,
            due: heard,
            pressed: None,
            asks: false,
            left: false,
            polls: None,
            fresh: false,
            kept: true,
            clicked: None,
            watch: Watch::new(name),
            dropped: Vec::new(),
        }
    }
    pub fn choice(&self) -> Choice {
        self.choice
    }
    /// What an earlier window kept.
    pub fn restore(&mut self, choice: Choice) {
        self.choice = choice;
        if choice.any() {
            self.watch.expect();
            self.system.sweep();
        }
        self.returned();
    }

    /// The user may have changed the system's settings meanwhile.
    pub fn returned(&mut self) {
        if self.choice.any() || self.wanted.contains(&true) {
            self.due = self.system.look(false);
        }
    }

    pub fn press(&mut self, kind: Kind) -> Pressed {
        let k = kind as usize;
        if self.now == Permission::Denied && (self.choice.on[k] || self.wanted[k]) {
            return Pressed::Settings;
        }
        if self.choice.on[k] {
            self.choice.on[k] = false;
            self.settle();
            return Pressed::Off;
        }
        self.wanted[k] = true;
        self.asks = false;
        self.due = self.system.look(false);
        self.pressed = Some(self.due);
        Pressed::Looks
    }

    /// Takes in the next answer from the system. It lets the system ask only
    /// after a press, and once for each.
    pub fn hear(&mut self) -> Option<Heard> {
        if !self.waits() {
            return None;
        }
        let (number, now) = self.system.permission();
        if number <= self.heard {
            return None;
        }
        self.heard = number;
        self.now = now;
        self.fresh = true;
        if self.pressed.is_some_and(|look| number < look) {
            // It is from before the press, and the next one may differ.
            self.settle();
            return None;
        }
        let heard = match now {
            Permission::Unread => None,
            Permission::Unasked if self.asks => None,
            Permission::Unasked if self.pressed.is_some() => {
                self.asks = true;
                self.due = self.system.look(true);
                Some(Heard::Asks)
            }
            Permission::Unasked => {
                // The system forgot, as it does for a new build of the app.
                self.want(self.choice.on);
                self.choice.on = [false; 3];
                None
            }
            Permission::Allowed => {
                self.asks = false;
                let pressed = self.pressed.take().is_some();
                let wanted = std::mem::take(&mut self.wanted);
                for kind in KINDS {
                    self.choice.on[kind as usize] |= wanted[kind as usize];
                }
                let heard = if pressed { Heard::On } else { Heard::Granted };
                wanted.contains(&true).then_some(heard)
            }
            Permission::Denied => {
                self.asks = false;
                self.pressed.take().map(|_| Heard::Denied)
            }
            Permission::Unavailable => {
                self.asks = false;
                self.wanted = [false; 3];
                self.pressed.take().map(|_| Heard::Unavailable)
            }
        };
        self.settle();
        heard
    }

    // With nothing to tell, nobody looks at the chats, and what is up goes.
    fn settle(&mut self) {
        let can = matches!(self.now, Permission::Allowed | Permission::Unread);
        if !can || !self.choice.any() {
            self.dropped.extend(self.watch.pause());
        }
    }

    fn want(&mut self, more: [bool; 3]) {
        for kind in KINDS {
            self.wanted[kind as usize] |= more[kind as usize];
        }
    }

    /// Whether an answer from the system is due.
    pub fn waits(&self) -> bool {
        self.asks || self.heard < self.due
    }

    /// Whether a loop has to start that looks for the answer. One is enough.
    pub fn listens(&mut self) -> bool {
        self.waits() && self.polls.replace(0).is_none()
    }

    /// How long until that loop looks again, or nothing once it can end.
    pub fn poll(&mut self) -> Option<Duration> {
        if !self.waits() {
            self.polls = None;
            return None;
        }
        let polls = self.polls.get_or_insert(0);
        *polls += 1;
        Some(if *polls > POLLS { LATE } else { POLL })
    }

    /// How a row in Settings stands, and its words.
    pub fn row(&self, kind: Kind) -> (Stands, &'static str) {
        let (on, wanted) = (self.choice.on[kind as usize], self.wanted[kind as usize]);
        match self.now {
            Permission::Unavailable => (Stands::Never, "Not available"),
            Permission::Denied if on || wanted => {
                (Stands::Elsewhere, "Blocked: open System Settings")
            }
            Permission::Unasked if wanted && self.asks => (Stands::Open, "Waiting for macOS"),
            Permission::Unasked if wanted && self.pressed.is_none() => {
                (Stands::Open, "Choose again to be asked")
            }
            Permission::Unread if on => (Stands::Open, "Checking with macOS"),
            _ if on && !self.kept => (Stands::Switch(true), "On until Axio closes"),
            _ if on => (Stands::Switch(true), "On"),
            _ => (Stands::Switch(false), "Off"),
        }
    }

    #[cfg(any(test, feature = "window-trial"))]
    pub fn hint(&self, kind: Kind) -> &'static str {
        self.row(kind).1
    }

    /// Whether Settings has to be drawn again.
    pub fn refreshed(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }

    /// Whether the choice outlasts this start of Axio.
    pub fn keeps(&mut self, kept: bool) {
        self.kept = kept;
    }

    /// The user takes the whole choice back.
    pub fn forget(&mut self) {
        self.choice = Choice::default();
        self.wanted = [false; 3];
        self.pressed = None;
        self.asks = false;
        self.due = self.heard;
        self.kept = true;
        self.settle();
    }

    /// Whether anything has to be looked at in the chats.
    pub fn watches(&self) -> bool {
        self.choice.any() && self.now == Permission::Allowed
    }

    /// Somebody clicked a notification.
    pub fn click(&mut self, tag: &str) {
        self.clicked = Some(tag.into());
    }

    /// Where the last click leads now, if the window is `free` for it. An
    /// Activity that is `listed` already stays as it is.
    fn follows(&mut self, free: bool, listed: bool, looks: &[Look]) -> Option<Place> {
        let tag = self.clicked.as_ref()?;
        let chat = self.watch.follow(tag, looks);
        let there = chat.is_none() && listed;
        if !free && !there {
            return None;
        }
        self.clicked = None;
        (!there).then(|| chat.map_or(Place::Activity, Place::Chat))
    }

    /// Whether an offer could still help.
    pub fn may_offer(&self) -> bool {
        let has = self.choice.any() || self.wanted.contains(&true) || self.choice.offered;
        !has && self.now != Permission::Unavailable
    }

    /// The user goes to another app.
    pub fn leaves(&mut self, working: bool) {
        self.left |= working;
    }

    /// Whether to offer it now, which happens once.
    pub fn offer(&mut self) -> bool {
        let now = std::mem::take(&mut self.left) && self.may_offer();
        self.choice.offered |= now;
        now
    }

    fn watch(&mut self, now: Instant, looks: &[Look]) -> Vec<Step> {
        let gone = std::mem::take(&mut self.dropped).into_iter();
        let mut steps: Vec<_> = gone.map(Step::TakeAway).collect();
        if self.watches() {
            let on = self.choice.on;
            steps.extend(self.watch.look(now, looks, |kind| on[kind as usize]));
        }
        steps
    }

    /// All that is up, before Axio closes.
    fn clear(&mut self) -> Vec<String> {
        let mut up = std::mem::take(&mut self.dropped);
        up.extend(self.watch.clear());
        up
    }
}

#[cfg(feature = "window-trial")]
impl TellMe<system::Made> {
    /// As if Axio had started with this permission.
    pub fn starts(&mut self, now: Permission) {
        self.system = system::Made::new(now, now);
        (self.heard, self.due, self.now) = (0, 0, now);
    }
}

/// The last click before there was a window to follow it.
struct Clicks<W> {
    // One that no window has followed.
    last: Option<String>,
    window: Option<W>,
}

impl<W: Clone> Clicks<W> {
    /// The window that follows this click, or nothing while there is none.
    fn click(&mut self, tag: &str) -> Option<W> {
        if self.window.is_none() {
            self.last = Some(tag.into());
        }
        self.window.clone()
    }
    /// The window is there. Returns the click that waited for it.
    fn ready(&mut self, window: W) -> Option<String> {
        self.window = Some(window);
        self.last.take()
    }
}

/// What outlives the window, or is there before it.
struct Here {
    clicks: Clicks<(AnyWindowHandle, WeakEntity<Axio>)>,
    // Removals that the system may not have been told about.
    removals: Vec<Task<()>>,
}

impl Default for Here {
    fn default() -> Self {
        let (last, window) = (None, None);
        Self {
            clicks: Clicks { last, window },
            removals: Vec::new(),
        }
    }
}

impl gpui::Global for Here {}

/// Takes clicks from the start on, as one of them can have started Axio. It
/// does that whatever the user chose, and asks nobody for a permission.
pub fn launch(cx: &mut App) {
    let system = os();
    if system.permission().1 != Permission::Unavailable {
        system.listen(clicked, cx);
    }
    cx.on_app_quit(|cx| told(std::mem::take(&mut cx.default_global::<Here>().removals)))
        .detach();
}

fn clicked(tag: &str, cx: &mut App) {
    let Some((window, app)) = cx.default_global::<Here>().clicks.click(tag) else {
        return;
    };
    let _ = window.update(cx, |_, window, cx| {
        app.update(cx, |app, cx| app.follow_notification(tag, window, cx))
    });
}

/// Ends once the system was told about each removal. GPUI waits for that when
/// Axio quits, but not for long.
pub async fn told<T: Future<Output = ()>>(removals: Vec<T>) {
    for removal in removals {
        removal.await;
    }
}

/// Keeps removals until the system was told, as Axio may quit right after.
pub fn leave(removals: Vec<Task<()>>, cx: &mut App) {
    let kept = &mut cx.default_global::<Here>().removals;
    kept.retain(|removal| !removal.is_ready());
    kept.extend(removals);
}

/// How many removals a quit would wait for now.
#[cfg(feature = "window-trial")]
pub fn kept(cx: &mut App) -> usize {
    cx.default_global::<Here>().removals.len()
}

impl Axio {
    pub fn load_notifications(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = (window.window_handle(), cx.weak_entity());
        if let Some(tag) = cx.default_global::<Here>().clicks.ready(here) {
            self.tell_me.click(&tag);
        }
        match drafts::notifications::load() {
            Ok(choice) => self.tell_me.restore(choice),
            Err(why) => {
                // Nothing is saved without a press, not even an offer.
                self.tell_me.choice.offered = true;
                self.fail(match why {
                    Unsaved::Newer => NEWER,
                    Unsaved::Failed => {
                        "Could not read when Axio may notify you. Choose it again in Settings."
                    }
                });
            }
        }
        self.hear_permission(window, cx);
    }

    /// Somebody pressed one of the rows in Settings.
    pub fn press_notifications(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        match self.tell_me.press(kind) {
            Pressed::Settings => self.tell_me.system.open_settings(cx),
            Pressed::Off => {
                self.tell("Axio won’t tell you about that.");
                self.keep_notifications(true);
            }
            Pressed::Looks => self.hear_permission(window, cx),
        }
    }

    fn keep_notifications(&mut self, pressed: bool) {
        let kept = drafts::notifications::save(Some(self.tell_me.choice()), pressed);
        self.tell_me.keeps(kept.is_ok());
        match kept {
            Ok(()) => {}
            Err(Unsaved::Newer) => self.fail(NEWER),
            Err(Unsaved::Failed) => self.fail("Axio couldn’t save when to notify you, so it counts until you close Axio. Check the data folder."),
        }
    }

    pub fn forget_notifications(&mut self) {
        self.tell_me.forget();
    }

    // Takes in what the system answers, for as long as an answer is due.
    fn hear_permission(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.heard_permission(window, cx);
        if !self.tell_me.listens() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(Some(wait)) = this.update_in(cx, |app, window, cx| {
                app.heard_permission(window, cx);
                app.tell_me.poll()
            }) {
                cx.background_executor().timer(wait).await;
            }
        })
        .detach();
    }

    fn heard_permission(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One answer can lead to the next at once.
        while let Some(heard) = self.tell_me.hear() {
            match heard {
                Heard::Denied | Heard::Unavailable => self.fail(heard.says()),
                Heard::Asks => self.tell(heard.says()),
                Heard::On | Heard::Granted => {
                    self.tell(heard.says());
                    self.keep_notifications(heard == Heard::On);
                }
            }
        }
        if self.tell_me.refreshed() {
            // Before anything else can happen in a chat. The first look only
            // learns how all stands, and a covered window may not draw soon.
            self.watch_agents(window, cx);
            cx.notify();
        }
    }

    fn looks(&self, window: &Window) -> Vec<Look> {
        let shown = self.shows_chat(window);
        let shown = shown.then(|| (self.index, self.project().selected));
        let open = self.projects.iter().enumerate().flat_map(|(i, p)| {
            let chats = p.work.chats.iter().enumerate();
            chats.map(move |(n, chat)| (chat, shown == Some((i, n))))
        });
        let away = self.returned.iter().map(|turn| (&turn.chat, false));
        open.chain(away)
            .filter_map(|(chat, visible)| Look::new(chat, visible))
            .collect()
    }

    /// Shows and takes away notifications for what changed in the chats. A
    /// covered window may not draw, so the work loop calls this as well.
    pub fn watch_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let looks = match self.tell_me.watches() {
            true => self.looks(window),
            false => Vec::new(),
        };
        for step in self.tell_me.watch(Instant::now(), &looks) {
            let system = &self.tell_me.system;
            match step {
                Step::Show { tag, title, body } => system.show(&tag, &title, &body, cx),
                Step::TakeAway(tag) => leave(vec![system.take_away(&tag, cx)], cx),
            }
        }
        if self.notifications_gather() {
            self.watch_work(window, cx);
        }
    }

    /// Whether the work loop has to go on for a notification that waits.
    pub fn notifications_gather(&self) -> bool {
        self.tell_me.watch.gathers()
    }

    /// Somebody clicked a notification.
    pub fn follow_notification(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.tell_me.system.come_forward(window, cx);
        self.tell_me.click(tag);
        self.follow_click(window, cx);
    }

    // Opens the chat of the last click if that still is what the notification
    // said, and Activity otherwise.
    fn follow_click(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (free, listed) = (self.free(window), self.lists_activity());
        let looks = self.looks(window);
        let goes = match self.tell_me.follows(free, listed, &looks) {
            Some(Place::Chat(turn)) => Command::Activity(activity::Command::Returned(turn)),
            Some(Place::Activity) => Command::Activity(activity::Command::List),
            None => return,
        };
        self.act(goes, window, cx);
    }

    // The page, or the list with its search and filters.
    pub fn lists_activity(&self) -> bool {
        match (&self.picker, &self.page) {
            (Some(picker), _) => picker.activity_filter().is_some(),
            (None, page) => page
                .as_ref()
                .is_some_and(|open| matches!(open.page, page::Page::Activity)),
        }
    }

    // Whether another chat can open without ending anything the user does,
    // and all from the last window is there.
    pub(crate) fn free(&self, window: &Window) -> bool {
        let text = self.field.text();
        let types = self.picker.as_ref().is_some_and(|p| p.holds(&text))
            || (self.input.is_some() && !text.is_empty())
            || self
                .settings_page()
                .is_some_and(|s| !s.search.text().is_empty());
        !types
            && !self.speaks()
            && self.finds_in().is_none()
            && !self.decision_pending(window)
            && !self.opening()
            && self.arrivals.is_none()
    }

    /// Follows a click that had to wait, once nothing is in its way.
    pub fn await_click(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // It goes on waiting for Find in a file that made way for the chat,
        // because somebody can be typing there.
        let finds = self.find.surface.is_some();
        if self.tell_me.clicked.is_some() && !finds && self.free(window) {
            cx.defer_in(window, |app, window, cx| app.follow_click(window, cx));
        }
    }

    /// Nothing stays on the screen once Axio is closed.
    pub fn clear_notifications(&mut self, cx: &App) -> Vec<Task<()>> {
        let up = self.tell_me.clear().into_iter();
        up.map(|tag| self.tell_me.system.take_away(&tag, cx))
            .collect()
    }

    pub fn left_for_another_app(&mut self) {
        if self.tell_me.may_offer() {
            let working = self.chats().any(|chat| chat.agent.running());
            self.tell_me.leaves(working);
        }
    }

    pub fn back_from_another_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send_key.came();
        question::came_back(cx);
        self.tell_me.returned();
        self.hear_permission(window, cx);
        self.offer_notifications(window);
    }

    fn offer_notifications(&mut self, window: &Window) {
        // The line at the foot may still say something else.
        let quiet = self.notice.text.is_empty() && !self.decision_pending(window);
        if quiet && self.tell_me.offer() && drafts::notifications::offers() {
            self.tell(OFFER);
            self.notice.offers = true;
        }
    }

    /// Makes an offer that had to wait, such as for the line about what
    /// happened while Axio was closed. The next key would clear it, so it
    /// waits for an empty prompt too.
    pub fn await_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The trial's window stays hidden, so it is never the active one.
        let front = window.is_window_active() || cfg!(feature = "navigation-trial");
        if self.tell_me.left
            && front
            && self.notice.text.is_empty()
            && self.notice.problem.is_none()
            && !self.covered()
            && self.input.is_none()
            && self.editor.text().is_empty()
            && self.free(window)
        {
            cx.defer_in(window, |app, window, cx| {
                app.offer_notifications(window);
                cx.notify();
            });
        }
    }

    /// Opens Settings with only the rows about notifications.
    pub fn choose_notifications(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.act(
            Command::Settings(settings::Command::Visit(Kind::Needs.row().into())),
            window,
            cx,
        );
    }
}

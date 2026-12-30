//! The system's side of a notification.
use gpui::{App, Task, Window};

/// Whether the system lets Axio show notifications.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
// Only macOS has all five.
#[cfg_attr(any(not(axio_appkit), feature = "navigation-trial"), allow(dead_code))]
pub enum Permission {
    /// Not looked up yet.
    Unread,
    /// The system has not asked the user.
    Unasked,
    Allowed,
    Denied,
    Unavailable,
}

pub trait System {
    /// The number of the newest look that was answered, and its answer.
    /// Reading it asks nobody.
    fn permission(&self) -> (u64, Permission);
    /// Looks up the permission and returns the number of this look. Only with
    /// `ask` may the system ask the user. Their answer has a higher number.
    fn look(&self, ask: bool) -> u64;
    fn open_settings(&self, cx: &App);
    /// Calls `clicked` with the tag of each notification that is clicked.
    fn listen(&self, clicked: impl Fn(&str, &mut App) + 'static, cx: &App);
    fn show(&self, tag: &str, title: &str, body: &str, cx: &App);
    /// Done once the system was told.
    fn take_away(&self, tag: &str, cx: &App) -> Task<()>;
    /// Takes away what an Axio that is gone left behind.
    fn sweep(&self);
    fn come_forward(&self, window: &Window, cx: &App);
}

/// A system for the tests. It shows and asks nothing, and says what it was
/// told to do.
#[cfg(any(test, feature = "navigation-trial"))]
pub struct Made {
    begun: std::cell::Cell<u64>,
    answer: std::cell::Cell<(u64, Permission)>,
    /// How often the permission was read.
    pub reads: std::cell::Cell<usize>,
    /// Looks are only answered by `answers`.
    pub late: std::cell::Cell<bool>,
    /// What the next look finds.
    pub finds: std::cell::Cell<Permission>,
    /// What the user answers, or nothing while they don't.
    pub replies: std::cell::Cell<Option<Permission>>,
    log: std::cell::RefCell<Vec<String>>,
}

#[cfg(any(test, feature = "navigation-trial"))]
impl Default for Made {
    fn default() -> Self {
        Self::new(Permission::Unavailable, Permission::Unavailable)
    }
}

#[cfg(any(test, feature = "navigation-trial"))]
impl Made {
    pub fn new(now: Permission, finds: Permission) -> Self {
        Self {
            begun: Default::default(),
            answer: (0, now).into(),
            reads: Default::default(),
            late: Default::default(),
            finds: finds.into(),
            replies: Default::default(),
            log: Default::default(),
        }
    }

    /// What it was told to do since the last call.
    #[cfg(any(test, feature = "window-trial"))]
    pub fn log(&self) -> Vec<String> {
        self.log.take()
    }

    #[cfg(feature = "window-trial")]
    pub fn shows(&self) -> usize {
        self.count("show ")
    }

    #[cfg(feature = "window-trial")]
    pub fn taken(&self) -> usize {
        self.count("take away ")
    }

    #[cfg(feature = "window-trial")]
    fn count(&self, what: &str) -> usize {
        let log = self.log.borrow();
        log.iter().filter(|line| line.starts_with(what)).count()
    }

    fn note(&self, what: impl Into<String>) {
        self.log.borrow_mut().push(what.into());
    }

    fn begin(&self) -> u64 {
        self.begun.set(self.begun.get() + 1);
        self.begun.get()
    }

    /// The answer to look `number` arrives. The newest look counts.
    pub fn answers(&self, number: u64, permission: Permission) {
        if number > self.answer.get().0 {
            self.answer.set((number, permission));
        }
    }

    /// The user answers the system's question, or changes its settings.
    #[cfg(any(test, feature = "window-trial"))]
    pub fn says(&self, permission: Permission) {
        self.finds.set(permission);
        self.answers(self.begin(), permission);
    }
}

#[cfg(any(test, feature = "navigation-trial"))]
impl System for Made {
    fn permission(&self) -> (u64, Permission) {
        self.reads.set(self.reads.get() + 1);
        self.answer.get()
    }
    fn look(&self, ask: bool) -> u64 {
        self.note(if ask { "ask" } else { "look" });
        let number = self.begin();
        match self.replies.get() {
            _ if self.late.get() => {}
            Some(reply) if ask => {
                self.finds.set(reply);
                self.answers(self.begin(), reply);
            }
            None if ask => {}
            _ => self.answers(number, self.finds.get()),
        }
        number
    }
    fn open_settings(&self, _: &App) {
        self.note("settings");
    }
    fn listen(&self, _: impl Fn(&str, &mut App) + 'static, _: &App) {
        self.note("listen");
    }
    fn show(&self, tag: &str, title: &str, body: &str, _: &App) {
        self.note(format!("show {tag}: {title}. {body}"));
    }
    fn take_away(&self, tag: &str, _: &App) -> Task<()> {
        self.note(format!("take away {tag}"));
        Task::ready(())
    }
    fn sweep(&self) {
        self.note("sweep");
    }
    fn come_forward(&self, _: &Window, _: &App) {
        self.note("forward");
    }
}

#[cfg(not(feature = "navigation-trial"))]
pub struct Real;

#[cfg(all(axio_appkit, not(feature = "navigation-trial")))]
unsafe extern "C" {
    fn axio_notifications_available() -> bool;
    fn axio_notifications_answer() -> u64;
    fn axio_notifications_look(ask: bool) -> u64;
    fn axio_notifications_sweep(stale: extern "C" fn(*const std::ffi::c_char) -> bool);
}

#[cfg(not(feature = "navigation-trial"))]
impl System for Real {
    #[cfg(axio_appkit)]
    fn permission(&self) -> (u64, Permission) {
        // SAFETY: both read a value and take no pointer.
        let (here, answer) =
            unsafe { (axio_notifications_available(), axio_notifications_answer()) };
        let permission = match answer % 8 {
            _ if !here => Permission::Unavailable,
            0 => Permission::Unread,
            1 => Permission::Unasked,
            2 => Permission::Allowed,
            3 => Permission::Denied,
            _ => Permission::Unavailable,
        };
        (answer / 8, permission)
    }
    #[cfg(axio_appkit)]
    fn look(&self, ask: bool) -> u64 {
        // SAFETY: takes no pointer and does its work on a queue of its own.
        unsafe { axio_notifications_look(ask) }
    }

    // Linux has no such permission, and Windows nothing that was tried.
    #[cfg(not(axio_appkit))]
    fn permission(&self) -> (u64, Permission) {
        let there = cfg!(target_os = "linux") && session_bus(|name| std::env::var_os(name));
        let permission = if there {
            Permission::Allowed
        } else {
            Permission::Unavailable
        };
        (LOOKS.load(Relaxed), permission)
    }
    #[cfg(not(axio_appkit))]
    fn look(&self, _: bool) -> u64 {
        LOOKS.fetch_add(1, Relaxed) + 1
    }

    fn open_settings(&self, cx: &App) {
        if cfg!(target_os = "macos") {
            cx.open_url("x-apple.systempreferences:com.apple.preference.notifications");
        }
    }

    fn listen(&self, clicked: impl Fn(&str, &mut App) + 'static, cx: &App) {
        cx.on_system_notification_response(move |response, cx| clicked(&response.tag, cx));
    }
    // GPUI does the rest on each system. On macOS its first notification asks
    // for the permission, so nothing may be shown before the user gave it.
    fn show(&self, tag: &str, title: &str, body: &str, cx: &App) {
        #[cfg(target_os = "linux")]
        cx.set_app_identity("au.umbral.axio.desktop", "Axio");
        cx.show_system_notification(gpui::SystemNotification {
            tag: tag.to_owned().into(),
            title: title.to_owned().into(),
            body: body.to_owned().into(),
            actions: Vec::new(),
        });
    }
    fn take_away(&self, tag: &str, cx: &App) -> Task<()> {
        cx.dismiss_system_notification(tag)
    }
    fn sweep(&self) {
        // SAFETY: the function stays, and is safe to call on any thread.
        #[cfg(axio_appkit)]
        unsafe {
            axio_notifications_sweep(gone)
        }
    }
    fn come_forward(&self, window: &Window, cx: &App) {
        cx.activate(true);
        window.activate_window();
    }
}

#[cfg(all(not(axio_appkit), not(feature = "navigation-trial")))]
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
#[cfg(all(not(axio_appkit), not(feature = "navigation-trial")))]
static LOOKS: AtomicU64 = AtomicU64::new(0);

/// Whether this session has the bus that notifications go over.
#[cfg(any(test, all(not(axio_appkit), not(feature = "navigation-trial"))))]
pub fn session_bus(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    set("DBUS_SESSION_BUS_ADDRESS").is_some()
        || set("XDG_RUNTIME_DIR").is_some_and(|dir| std::path::Path::new(&dir).join("bus").exists())
}

/// Whether the Axio that showed `tag` is gone, so nobody else would take it
/// away. The tag has its process, as `name` and `Watch` make it.
#[cfg(any(test, all(axio_appkit, not(feature = "navigation-trial"))))]
pub fn stale(tag: &str, alive: impl Fn(u32) -> bool) -> bool {
    let mut parts = tag.split('-');
    let ours = parts.next() == Some("axio");
    let [started, process, count] = [(); 3].map(|()| parts.next()?.parse::<u64>().ok());
    let known = ours && started.is_some() && count.is_some() && parts.next().is_none();
    let process = process.and_then(|process| u32::try_from(process).ok());
    known && process.is_some_and(|process| !alive(process))
}

#[cfg(all(axio_appkit, not(feature = "navigation-trial")))]
extern "C" fn gone(tag: *const std::ffi::c_char) -> bool {
    // SAFETY: the caller passes the text of a string it holds.
    let tag = unsafe { std::ffi::CStr::from_ptr(tag) };
    // SAFETY: signal 0 only asks whether the process is there. A refusal says
    // that it is, and so does a number too big for one.
    let there = |process| unsafe { libc::kill(process, 0) } == 0
        || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH);
    tag.to_str()
        .is_ok_and(|tag| stale(tag, |process| i32::try_from(process).map_or(true, there)))
}

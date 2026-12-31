//! Shows and hides the panel and types into its shell.
use super::*;
use changes::{Activity, outdates};
#[cfg(unix)]
use places::own_data;
#[cfg(unix)]
use work::executable;

/// Typed at the shell prompt for the user to read and run. It ends without
/// Return, so nothing runs until they press it. Startup files can put another
/// `axio` first on PATH or behind an alias, so this names the bundled one. The
/// terminal does not inherit a data folder that was chosen for the app.
#[cfg(unix)]
pub fn doctor(engine: &Path, data: Option<&Path>) -> Option<Vec<u8>> {
    let word = |path: &Path| {
        let path = path.to_str().filter(|p| !p.chars().any(char::is_control))?;
        let plain = |c: char| c.is_ascii_alphanumeric() || "/._-".contains(c);
        Some(if path.chars().all(plain) {
            path.to_owned()
        } else {
            format!("'{}'", path.replace('\'', r"'\''"))
        })
    };
    let engine = word(engine)?;
    Some(match data {
        Some(data) => format!("AXIO_DIR={} {engine} doctor", word(data)?).into_bytes(),
        None => format!("{engine} doctor").into_bytes(),
    })
}

impl Axio {
    pub fn show_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.index == 0 {
            self.pick(true, window, cx);
            return;
        }
        if self.work().shell().is_none() && !self.launch_shell(false) {
            cx.notify();
            return;
        }
        self.work_mut().panel = true;
        window.focus(&self.terminal_focus, cx);
        self.watch_work(window, cx);
        cx.notify();
    }

    pub fn toggle_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.work().panel {
            self.work_mut().panel = false;
            self.work_mut().expanded = false;
            if self.project().dock.is_some() && self.compact(window) {
                self.focus_surface(window, cx);
            } else {
                self.focus_editor(window, cx);
            }
        } else {
            self.show_terminal(window, cx)
        }
    }

    pub fn send_keys(&mut self, input: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        // A Return that is still held must not run text that came without it.
        self.work_mut().terminals.last_key = None;
        let submitted = outdates(Activity::Typed(input));
        self.project_mut().changes.stale |= submitted;
        if let Some(shell) = self.work_mut().shell_mut() {
            if let Err(e) = shell.send(input) {
                self.fail(e.to_string())
            } else {
                shell.pump();
                let refresh =
                    submitted && matches!(self.project().dock, Some(Dock::Files | Dock::Editor));
                self.work_mut().terminals.sent(input, refresh);
                self.notice.settle();
            }
            window.focus(&self.terminal_focus, cx);
            cx.notify();
        }
    }

    // Opens the terminal with the setup check typed at an idle prompt.
    pub(super) fn check_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.work().shell().is_some_and(|t| !t.running()) && !self.launch_shell(true) {
            return;
        }
        self.show_terminal(window, cx);
        match self.work().shell() {
            // ConPTY doesn't expose the foreground process group. Never type
            // into a program that could be reading a password.
            #[cfg(windows)]
            Some(_) => self.tell("At the shell prompt, type axio doctor to check your setup."),
            #[cfg(unix)]
            Some(shell) if shell.idle() => {
                let engine = executable().ok().filter(|p| p.is_file());
                match engine.and_then(|p| doctor(&p, own_data().as_deref())) {
                    Some(typed) => match self.work_mut().terminals.put_command(&typed) {
                        Ok(()) => self.notice.settle(),
                        Err(e) => self.fail(e.to_string()),
                    },
                    None => self.fail("Could not find the bundled engine."),
                }
            }
            #[cfg(unix)]
            Some(_) => self.fail("The terminal is busy. Check setup again once it is free."),
            None => {}
        }
    }

    pub(crate) fn end_composition(&mut self) {
        self.grid_press = None;
        self.grid_link = false;
        // Focus belongs to the window. A project switch can precede its blur event.
        for project in &mut self.projects {
            project.work.terminals.last_key = None;
            if let Some(shell) = project.work.shell_mut() {
                shell.selected.release();
                shell.mark = Default::default();
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn the_setup_check_is_typed_but_never_submitted() {
    let typed = doctor(Path::new("/opt/Axio.app/axio"), None).unwrap();
    assert_eq!(typed, b"/opt/Axio.app/axio doctor");
    assert!(!outdates(Activity::Typed(&typed)));
    let quoted = doctor(Path::new("/a friend's/$x/axio"), None).unwrap();
    assert_eq!(quoted, br"'/a friend'\''s/$x/axio' doctor");
    let own = doctor(Path::new("/opt/axio"), Some(Path::new("/data/Axio Two"))).unwrap();
    assert_eq!(own, b"AXIO_DIR='/data/Axio Two' /opt/axio doctor");
    for hidden in ["/a\nb/axio", "/a\x1bb/axio"] {
        assert!(doctor(Path::new(hidden), None).is_none(), "{hidden:?}");
        assert!(doctor(Path::new("/opt/axio"), Some(Path::new(hidden))).is_none());
    }
}

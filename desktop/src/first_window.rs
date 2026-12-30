//! Tells the launch check of a package that the first window was drawn. The
//! check starts the app with `ASK`. See `check_launch` in package.py.
use gpui::Window;
use std::ffi::OsString;
use std::io::Write;

const ASK: &str = "--report-first-window";
const REPORT: &str = "Axio drew its first window.";

/// Whether this was the only thing the app was started with.
pub fn asked(args: impl Iterator<Item = OsString>) -> bool {
    args.skip(1).eq([OsString::from(ASK)])
}

/// Call this for a window that has opened.
pub fn report(window: &Window) {
    // GPUI calls this before it draws a frame, so the second call comes after
    // the first frame went to the system.
    window.on_next_frame(|window, _| window.on_next_frame(|_, _| say(std::io::stdout())));
}

fn say(mut out: impl Write) {
    // Nobody may be reading any more, which is no reason to stop the app.
    let _ = writeln!(out, "{REPORT}").and_then(|()| out.flush());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_launch_check_gets_a_report() {
        let asked = |args: &[&str]| asked(args.iter().map(OsString::from));
        assert!(asked(&["axio-desktop", ASK]));
        for args in [
            &[][..],
            &["axio-desktop"],
            &[ASK],
            &["axio-desktop", "shore"],
            &["axio-desktop", "shore", ASK],
            &["axio-desktop", ASK, "shore"],
            &["axio-desktop", "--report-first-window=/tmp/file"],
        ] {
            assert!(!asked(args), "{args:?}");
        }
    }

    #[test]
    fn the_report_is_one_fixed_line() {
        let mut out = Vec::new();
        say(&mut out);
        assert_eq!(out, b"Axio drew its first window.\n");
    }

    #[test]
    fn a_closed_output_does_not_stop_the_app() {
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        }
        say(Closed);
    }
}

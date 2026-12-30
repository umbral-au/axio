//! How a program that the app starts takes an interrupt and the end of the app.

/// Gives a child the default SIGINT. An ignored signal stays ignored across
/// exec, and a script's background job starts the app that way. The engine
/// would then go on ignoring it, and Stop could not end a turn cleanly.
#[cfg(unix)]
pub fn default_interrupt(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: signal is async-signal-safe, as code between fork and exec must be.
    unsafe {
        cmd.pre_exec(|| {
            if libc::signal(libc::SIGINT, libc::SIG_DFL) == libc::SIG_ERR {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Gives the engine a session of its own, so closing the app, or the terminal
/// that started it, does not end the turn.
#[cfg(unix)]
pub fn own_session(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| match libc::setsid() {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
}

/// A Windows process already outlives the one that started it, but it also
/// gets every handle that is marked for children. Unmark the app's own output,
/// or whoever reads it would wait until the turn ends.
#[cfg(windows)]
pub fn own_session(_cmd: &mut std::process::Command) {
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: this changes a flag of the app's own handle and is refused
        // if the app has no such stream.
        unsafe { SetHandleInformation(GetStdHandle(stream), HANDLE_FLAG_INHERIT, 0) };
    }
}

#[cfg(windows)]
pub fn default_interrupt(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
}

// Runs `start` while this process ignores SIGINT, as it does when a script
// starts the app as a background job. Tests that change it take turns.
#[cfg(all(unix, test))]
pub fn ignoring_interrupts<T>(start: impl FnOnce() -> T) -> T {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let previous = unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
    let result = start();
    unsafe { libc::signal(libc::SIGINT, previous) };
    result
}

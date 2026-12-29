//! What a program started that has left its process group. Coding agents give
//! each command a group or a session of its own, so to end the agent's group
//! ends none of those.
//!
//! Such a process can only be found through the one that started it, so this
//! has to look from time to time while the program works. One whose parent
//! ended between two looks is not found. On Windows a job holds all that was
//! started, wherever it went, and there is nothing to find here.

use std::time::{Duration, Instant};

use super::{Dialogue, POLL};

/// The most that is kept track of.
const MOST: usize = 4096;

/// A process, told by when it began from a later one with its number.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Process {
    id: i32,
    /// `None` for one that the system says nothing about, as it is another
    /// user's.
    began: Option<u64>,
}

impl Process {
    fn find(id: i32) -> Option<Process> {
        let began = system::began(id)?;
        Some(Process { id, began })
    }

    fn lives(&self) -> bool {
        Process::find(self.id).as_ref() == Some(self)
    }
}

/// All that a program started, as far as it was found.
#[derive(Debug)]
pub struct Strays {
    program: Process,
    known: Vec<Process>,
    killed: bool,
}

#[derive(Clone, Copy)]
enum Signal {
    Stop,
    Kill,
}

impl Strays {
    /// `None` if the program has already ended.
    pub fn of(program: &Dialogue) -> Option<Strays> {
        let program = Process::find(program.id()?)?;
        Some(Strays {
            program,
            known: Vec::new(),
            killed: false,
        })
    }

    /// Looks for what was started since the last time.
    pub fn look(&mut self) {
        self.known.retain(Process::lives);
        let mut parents = self.known.clone();
        parents.push(self.program);
        while let Some(parent) = parents.pop() {
            for id in system::children(parent.id) {
                if self.known.len() == MOST {
                    return;
                }
                // The number may have gone to another one by now.
                let child = Process::find(id).filter(|_| parent.lives());
                if let Some(child) = child
                    && !self.known.contains(&child)
                {
                    self.known.push(child);
                    parents.push(child);
                }
            }
        }
    }

    /// Waits until none of them runs any more, for at most `limit`. Returns
    /// whether that is so.
    pub fn wait(&mut self, limit: Duration) -> bool {
        let start = Instant::now();
        loop {
            self.look();
            if self.known.is_empty() {
                return true;
            }
            if start.elapsed() >= limit {
                return false;
            }
            std::thread::sleep(POLL);
        }
    }

    /// Asks them to stop, without waiting for it.
    pub fn stop(&mut self) {
        self.signal(Signal::Stop);
    }

    /// Asks them to stop and kills what is left after `grace`. Returns whether
    /// all of them have ended.
    pub fn end(&mut self, grace: Duration) -> bool {
        self.stop();
        self.wait(grace) || {
            self.killed = true;
            self.signal(Signal::Kill);
            self.wait(grace)
        }
    }

    /// Whether any was killed, since a request to stop was not enough.
    pub fn killed(&self) -> bool {
        self.killed
    }

    fn signal(&mut self, signal: Signal) {
        self.look();
        for process in self.known.iter().filter(|it| it.lives()) {
            system::send(process.id, signal);
        }
    }
}

#[cfg(unix)]
mod system {
    use super::Signal;

    pub(super) fn send(id: i32, signal: Signal) {
        // SAFETY: kill only sends a signal.
        unsafe {
            match signal {
                // One that is stopped has to go on to end.
                Signal::Stop => {
                    libc::kill(id, libc::SIGTERM);
                    libc::kill(id, libc::SIGCONT);
                }
                Signal::Kill => {
                    libc::kill(id, libc::SIGKILL);
                }
            }
        }
    }

    /// When a process began, or `None` once it has ended, also if its parent
    /// has yet to hear of that.
    #[cfg(target_os = "macos")]
    pub(super) fn began(id: i32) -> Option<Option<u64>> {
        let mut found = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
        let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let flavor = libc::PROC_PIDTBSDINFO;
        // SAFETY: the buffer has the size it is said to have, and is only
        // read when the system filled all of it.
        let found = unsafe {
            (libc::proc_pidinfo(id, flavor, 0, found.as_mut_ptr().cast(), size) == size)
                .then(|| found.assume_init())
        };
        match found {
            Some(found) => Some(Some(
                found.pbi_start_tvsec * 1_000_000 + found.pbi_start_tvusec,
            )),
            None => {
                let denied = std::io::Error::last_os_error();
                (denied.raw_os_error() == Some(libc::EPERM)).then_some(None)
            }
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn children(of: i32) -> Vec<i32> {
        let mut found = vec![0_i32; super::MOST];
        let size = size_of_val(found.as_slice()) as libc::c_int;
        // SAFETY: the buffer has the size it is said to have.
        let count = unsafe { libc::proc_listchildpids(of, found.as_mut_ptr().cast(), size) };
        found.truncate(usize::try_from(count).unwrap_or(0));
        found
    }

    /// The parent of a process and when it began, or `None` once it has ended.
    #[cfg(target_os = "linux")]
    fn about(id: i32) -> Option<(i32, u64)> {
        let about = std::fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
        // The name before this can hold anything, also a bracket.
        let (_, about) = about.rsplit_once(')')?;
        let mut about = about.split_whitespace();
        let ended = matches!(about.next()?, "Z" | "X");
        let parent = about.next()?.parse().ok()?;
        // The 22nd field of all, and the parent was the fourth.
        let began = about.nth(17)?.parse().ok()?;
        (!ended).then_some((parent, began))
    }

    #[cfg(target_os = "linux")]
    pub(super) fn began(id: i32) -> Option<Option<u64>> {
        about(id).map(|(_, began)| Some(began))
    }

    #[cfg(target_os = "linux")]
    pub(super) fn children(of: i32) -> Vec<i32> {
        let mut found = Vec::new();
        // Each thread has those that it started itself.
        let threads = std::fs::read_dir(format!("/proc/{of}/task"));
        for thread in threads.into_iter().flatten().flatten() {
            match std::fs::read_to_string(thread.path().join("children")) {
                Ok(ids) => {
                    let ids = ids.split_whitespace();
                    found.extend(ids.filter_map(|id| id.parse::<i32>().ok()));
                }
                // Not every kernel has this list. A thread may also be gone.
                Err(_) if thread.path().exists() => return by_parent(of),
                Err(_) => {}
            }
        }
        found
    }

    /// The same without the kernel's list, from the parent of each process.
    #[cfg(target_os = "linux")]
    pub(super) fn by_parent(of: i32) -> Vec<i32> {
        let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
        let ids = all.filter_map(|entry| entry.file_name().to_str()?.parse().ok());
        ids.filter(|id| about(*id).is_some_and(|(parent, _)| parent == of))
            .collect()
    }
}

#[cfg(windows)]
mod system {
    use super::Signal;

    pub(super) fn began(_: i32) -> Option<Option<u64>> {
        None
    }

    pub(super) fn children(_: i32) -> Vec<i32> {
        Vec::new()
    }

    pub(super) fn send(_: i32, _: Signal) {}
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::{Said, Spec};
    use super::*;
    use crate::{Config, Runtime};

    /// Starts a shell with a job in a group of its own. Not every `/bin/sh`
    /// gives it one without a terminal.
    fn shell(runtime: &Runtime, line: &str) -> Dialogue {
        let spec = Spec::new("/bin/bash", std::env::temp_dir()).arg("-c");
        let spec = spec.arg(format!("set -m; {line}"));
        let shell = runtime.start_dialogue(spec).unwrap();
        let start = Instant::now();
        while !matches!(shell.read(Duration::from_millis(50)), Said::Bytes(_)) {
            assert!(start.elapsed() < Duration::from_secs(20), "it says nothing");
        }
        shell
    }

    #[test]
    fn what_left_the_group_is_found_and_ended() {
        let runtime = Runtime::start(Config::default()).unwrap();
        // With the output open, the end of the shell would wait for it.
        for (line, killed) in [
            ("/bin/sleep 60 >/dev/null 2>&1 & echo up; wait", false),
            // It does not stop when asked, and what it started is found too.
            (
                "/bin/sh -c \"trap '' TERM; echo up; exec >/dev/null 2>&1; \
                 while :; do /bin/sleep 0.1; done\" & wait",
                true,
            ),
        ] {
            let shell = shell(&runtime, line);
            let mut strays = Strays::of(&shell).unwrap();
            assert!(!strays.wait(Duration::ZERO), "{line}");
            shell.stop();
            assert!(shell.wait(Duration::from_secs(10)));
            // The end of the group did not reach it.
            assert!(!strays.wait(Duration::ZERO), "{line}");
            let left: Vec<Process> = strays.known.clone();
            assert!(strays.end(Duration::from_millis(500)), "{line}");
            assert_eq!(strays.killed(), killed, "{line}");
            assert!(!left.iter().any(Process::lives));
            assert!(Strays::of(&shell).is_none());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_kernel_without_the_list_of_children_tells_the_same() {
        let runtime = Runtime::start(Config::default()).unwrap();
        let shell = shell(&runtime, "/bin/sleep 60 >/dev/null 2>&1 & echo up; wait");
        let id = shell.id().unwrap();
        let listed = system::children(id);
        assert_eq!(listed.len(), 1);
        assert_eq!(system::by_parent(id), listed);
        assert!(system::by_parent(listed[0]).is_empty());
        let mut strays = Strays::of(&shell).unwrap();
        strays.look();
        shell.stop();
        assert!(strays.end(Duration::from_secs(10)));
    }

    #[test]
    fn a_program_that_started_nothing_leaves_nothing() {
        let runtime = Runtime::start(Config::default()).unwrap();
        let shell = shell(&runtime, "echo up; read line");
        let mut strays = Strays::of(&shell).unwrap();
        assert!(strays.wait(Duration::ZERO));
        shell.stop();
        assert!(shell.wait(Duration::from_secs(10)));
        assert!(strays.end(Duration::ZERO) && !strays.killed());
    }

    #[test]
    fn a_later_process_with_the_same_number_is_another_one() {
        let own = Process::find(std::process::id() as i32).unwrap();
        assert!(own.lives());
        let earlier = Process {
            began: own.began.map(|at| at - 1),
            ..own
        };
        assert!(!earlier.lives());
    }
}

//! Each child leads a new session, so it and everything it starts share a
//! process group of its own and have no controlling terminal. A command
//! that tries to prompt on the terminal fails instead of stopping, and
//! cannot write over Axio's display.
//!
//! The I/O thread ends each group itself. If Axio dies first, however it
//! dies, the [watcher](watcher) ends the groups instead. Each child
//! registers its group with the watcher before it runs its program.

use std::io;

use tokio::process::{Child, Command};

mod watcher;

pub(super) use watcher::Ticket;

pub(super) fn prepare(command: &mut Command) -> io::Result<Ticket> {
    let ticket = Ticket::new()?;
    let registration = ticket.registration();
    // SAFETY: the closure runs in the child between fork and exec and calls
    // only setsid, signal, getpid and send, which are async-signal-safe. The
    // ticket keeps the socket it sends on open until after the spawn.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            // Axio may have started with interrupts ignored, which a child
            // inherits. A command that relies on them would never stop.
            if libc::signal(libc::SIGINT, libc::SIG_DFL) == libc::SIG_ERR {
                return Err(io::Error::last_os_error());
            }
            registration.send()
        });
    }
    Ok(ticket)
}

/// The child's process group, named by the child's process id.
///
/// The group id stays reserved while any member is alive, even after the
/// child itself has been reaped, so signals reach only this group. Once
/// the group is empty its id is reused only after the process ids wrap,
/// and the group is not signalled again once it is known to be empty.
/// The watcher forgets the group at that point too, or once the group has
/// been killed, after which nothing is left that a signal could end.
pub(super) struct Group {
    id: libc::pid_t,
    empty: bool,
    ticket: Option<Ticket>,
}

impl Group {
    pub(super) fn adopt(child: &Child, ticket: Ticket) -> io::Result<Group> {
        let id = child
            .id()
            .ok_or_else(|| io::Error::other("the child has no process id"))?;
        Ok(Group {
            id: libc::pid_t::try_from(id).map_err(io::Error::other)?,
            empty: false,
            ticket: Some(ticket),
        })
    }

    /// Sends `signal` to every member. False once no member is left.
    fn signal(&mut self, signal: libc::c_int) -> bool {
        if self.empty {
            return false;
        }
        // SAFETY: killpg only sends a signal.
        if unsafe { libc::killpg(self.id, signal) } == 0 {
            return true;
        }
        // EPERM means a member exists that Axio may not signal.
        if io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            self.empty = true;
            self.ticket = None;
        }
        !self.empty
    }

    /// Asks every member to stop, continuing stopped members so they can.
    pub(super) fn terminate(&mut self) {
        if self.signal(libc::SIGTERM) {
            self.signal(libc::SIGCONT);
        }
    }

    pub(super) fn kill(&mut self) {
        self.signal(libc::SIGKILL);
    }

    /// True once no member is left. Members that have exited but are not
    /// yet reaped still count.
    pub(super) fn is_empty(&mut self) -> bool {
        !self.signal(0)
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        // The ticket is dropped after this, so the watcher forgets the
        // group only once it has been killed.
        self.kill();
    }
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::process::Stdio;
    use std::task::Poll;
    use std::time::Duration;

    use tokio::time::sleep;

    use super::super::{Capture, Handoff, Limits, Watch, poll_ended};
    use super::*;

    #[test]
    fn a_group_is_known_to_be_empty_while_an_output_is_still_open() {
        let io = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        io.block_on(async {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", "exit 0"]).stdin(Stdio::null());
            let ticket = prepare(&mut command).unwrap();
            let mut child = command.spawn().unwrap();
            let mut group = Group::adopt(&child, ticket).unwrap();
            let status = child.wait().await;
            let handoff = Handoff::new(Capture::new(Limits::default()));
            // Somebody outside the group has it.
            let (output, _open) = tokio::io::duplex(1);
            let mut wait = pin!(std::future::pending());
            let mut watch = Watch {
                wait: wait.as_mut(),
                status: Some(status),
                pipes: [Some(Box::pin(output)), None],
                buffer: Box::new([0; 1]),
                handoff: &handoff,
                notify: false,
            };
            let mut check = pin!(sleep(Duration::ZERO));
            let mut limit = pin!(sleep(Duration::from_secs(10)));
            std::future::poll_fn(|cx| {
                watch.poll(cx);
                let ended = poll_ended(&watch, &mut group, check.as_mut(), cx);
                assert!(ended.is_pending(), "the output is open");
                if group.empty {
                    return Poll::Ready(());
                }
                assert!(limit.as_mut().poll(cx).is_pending(), "nobody asked");
                Poll::Pending
            })
            .await;
            assert!(group.ticket.is_none(), "the watcher still holds it");
        });
    }
}

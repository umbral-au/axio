// Reads what a turn's engine wrote, while it writes and after it ended.
use super::super::LIMIT;
use super::{Lock, SHOWN, State};
use crate::disk;
use axio_protocol::folder::RECORD;
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    time::Duration,
};

pub enum Output {
    Line(Vec<u8>),
    Problem(&'static str),
    // What the engine printed to its error output, and whether all of it.
    Printed(Vec<u8>, bool),
}

/// Sends each line of the record, from its start until the engine has ended
/// or `over` says that it has.
pub fn follow(mut lock: Lock, dir: &Path, over: Arc<AtomicBool>, tx: &SyncSender<Output>) {
    let Ok(record) = disk::read(&dir.join(RECORD)) else {
        let _ = tx.send(Output::Problem(super::super::INVALID));
        return;
    };
    let mut record = BufReader::new(record);
    let mut line = Vec::new();
    let mut ended = false;
    let mut wait = 4;
    loop {
        let room = LIMIT + 1 - line.len();
        let read = record
            .by_ref()
            .take(room as u64)
            .read_until(b'\n', &mut line);
        if read.is_err() || line.len() > LIMIT {
            let problem = if read.is_err() {
                super::super::INVALID
            } else {
                super::super::OVERLONG
            };
            let _ = tx.send(Output::Problem(problem));
            break;
        }
        if line.last() == Some(&b'\n') {
            if tx.send(Output::Line(std::mem::take(&mut line))).is_err() {
                return;
            }
            wait = 4;
        } else if ended {
            // The engine died while it wrote what is left.
            break;
        } else {
            // Look once more after it ended, since it wrote before that.
            ended = over.load(Ordering::Acquire) || lock.state() == State::Ended;
            if !ended {
                std::thread::sleep(Duration::from_millis(wait));
                wait = (wait * 2).min(50);
            }
        }
    }
    if let Ok(errors) = disk::read(&dir.join("errors")) {
        let whole = errors.metadata().is_ok_and(|meta| meta.len() <= SHOWN);
        let mut bytes = Vec::new();
        let _ = errors.take(SHOWN).read_to_end(&mut bytes);
        let _ = tx.send(Output::Printed(bytes, whole));
    }
}

// What the list of open projects says after a chat could not be read, and after
// a project was removed just before a crash. Each launch is its own process.
use super::access::{answer, until};
use super::interaction::draw;
use super::place::opened;
use super::{AsyncApp, Axio, Command, WindowHandle, history};
use crate::drafts::data_dir;
use crate::{chats, settings};

const SAVED: &str = "low-tide";

pub async fn run(mode: &str, handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    match mode {
        "--begin" => begin(handle, cx).await,
        "--unread" => unread(handle, cx).await,
        "--remove" => remove(handle, cx).await,
        "--removed" => opened(handle, cx, 1).await,
        mode => panic!("unknown mode {mode}"),
    }
}

fn act(handle: WindowHandle<Axio>, cx: &mut AsyncApp, command: Command) {
    handle
        .update(cx, |app, w, cx| app.act(command, w, cx))
        .unwrap();
    draw(handle, cx);
}

fn close(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    handle
        .update(cx, |app, w, cx| {
            assert!(app.may_close(w, cx), "quitting asked about kept work");
        })
        .unwrap();
}

// The process ends here, with no close, quit or cleanup.
fn kill() -> ! {
    eprintln!("Place passed.");
    eprintln!("Window script completed.");
    std::process::exit(0);
}

fn session(app: &Axio) -> Option<&str> {
    app.project().chat().agent.session.as_deref()
}

async fn open_saved(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let command = chats::Command::Restore(2, SAVED.into());
    act(handle, cx, Command::Chats(command));
    history::wait_loaded(handle, cx).await;
    handle
        .read_with(cx, |app, _| assert_eq!(session(app), Some(SAVED)))
        .unwrap();
}

async fn begin(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let root = data_dir().unwrap().with_file_name("restarts");
    act(handle, cx, Command::Settings(settings::Command::KeepPlace));
    answer(handle, cx, 1).await;
    for folder in ["shore", "reef"] {
        handle
            .update(cx, |app, w, cx| {
                assert!(app.open(&root.join(folder), w, cx));
                app.display(w, cx);
            })
            .unwrap();
        history::wait_loaded(handle, cx).await;
    }
    open_saved(handle, cx).await;
    close(handle, cx);
}

// The saved chat could not be read. Once it is back, someone finds it in the
// list and opens it by hand.
async fn unread(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    opened(handle, cx, 2).await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!((app.index, session(app)), (2, None));
        })
        .unwrap();
    let data = data_dir().unwrap();
    let name = format!("{SAVED}.jsonl");
    std::fs::rename(data.join(&name), data.join("sessions").join(&name)).unwrap();
    act(handle, cx, Command::Chats(chats::Command::LoadSaved(2)));
    history::wait_loaded(handle, cx).await;
    handle
        .read_with(cx, |app, _| {
            let rows = app.project().visible_saved("", false);
            assert!(rows.iter().any(|row| row.id == SAVED), "nobody can find it");
        })
        .unwrap();
    open_saved(handle, cx).await;
    close(handle, cx);
}

// The process ends as soon as the project has gone.
async fn remove(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    opened(handle, cx, 2).await;
    handle
        .update(cx, |app, w, cx| app.manage_drafts(true, w, cx))
        .unwrap();
    draw(handle, cx);
    answer(handle, cx, 1).await;
    until(handle, cx, "the end of the project", |app| {
        app.notice.text == "Project removed from this window."
    })
    .await;
    kill();
}

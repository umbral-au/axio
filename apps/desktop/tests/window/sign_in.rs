// Signs in to ChatGPT through the real buttons and questions, starting from a
// message that has no model. A made-up tool stands in for the one that opens
// the browser, so nothing leaves the device.
use super::access::{answer, choose, clear_draft, next_question, until};
use super::interaction::draw;
use super::pictures::{act, says, told};
use super::{AsyncApp, Axio, Command, WindowHandle, list_key, stay};
use crate::runner::press;
use crate::{chats, models, settings, turns};
use std::path::{Path, PathBuf};

const DRAFT: &str = "Which reef is this?";
const QUESTION: &str = "Sign in with ChatGPT";

fn picker(handle: WindowHandle<Axio>, cx: &mut AsyncApp) -> Vec<(String, String)> {
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.project().chat().note, DRAFT);
            let list = &app.picker.as_ref().unwrap().entries;
            list.iter()
                .map(|e| (e.label.clone(), e.hint.clone()))
                .collect()
        })
        .unwrap()
}

/// Agrees to open the browser and waits for the stand-in to notice.
async fn open(handle: WindowHandle<Axio>, cx: &mut AsyncApp, tool: &Path) {
    let log = tool.with_file_name("asked");
    let before = std::fs::read_to_string(&log).unwrap_or_default();
    next_question(handle, cx, QUESTION).await;
    answer(handle, cx, 1).await;
    until(handle, cx, "the browser", |app| {
        app.signing_in.as_ref().is_some_and(|a| a.waiting())
            && std::fs::read_to_string(&log).is_ok_and(|now| now.len() > before.len())
    })
    .await;
    let now = std::fs::read_to_string(&log).unwrap();
    assert_eq!(&now[before.len()..], "auth login chatgpt --app\n");
    draw(handle, cx);
}

async fn ended(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    until(handle, cx, "the sign-in to end", |app| {
        app.signing_in.is_none()
    })
    .await;
    draw(handle, cx);
}

fn pick(handle: WindowHandle<Axio>, cx: &mut AsyncApp, row: usize) {
    for _ in 0..row {
        list_key(handle, cx, "down");
    }
    crate::runner::read_list(handle, cx);
    list_key(handle, cx, "enter");
}

/// The model chosen last goes to the next project and the next start of Axio,
/// until the user clears their settings.
fn remembered(handle: WindowHandle<Axio>, cx: &mut AsyncApp, tool: &Path) {
    let folder = tool.with_file_name("next project");
    std::fs::create_dir(&folder).unwrap();
    handle
        .update(cx, |app, w, cx| {
            let (from, chosen) = (app.index, app.project().chat().agent.choice.clone());
            assert!(chosen.model.is_some());
            app.capture();
            assert!(app.open(&folder, w, cx));
            assert_eq!(app.project().chat().agent.choice, chosen);
            app.agents.last = Default::default();
            app.load_last_choice();
            assert_eq!(app.agents.last, chosen);
            app.act(
                Command::Settings(settings::Command::ClearPreferences),
                w,
                cx,
            );
            assert_eq!(app.agents.last, Default::default());
            app.load_last_choice();
            assert_eq!(app.agents.last, Default::default());
            app.act(Command::Chats(chats::Command::Project(from)), w, cx);
            assert_eq!(app.project().chat().agent.choice, chosen);
        })
        .unwrap();
    draw(handle, cx);
}

pub async fn run(handle: WindowHandle<Axio>, cx: &mut AsyncApp) {
    let tool = PathBuf::from(std::env::var_os("AXIO_TRIAL_SIGN_IN").unwrap());
    let browser = |says: &str| std::fs::write(tool.with_file_name(says), "").unwrap();
    handle
        .update(cx, |app, w, cx| {
            app.focus_editor(w, cx);
            app.editor.raw.borrow_mut().insert(DRAFT);
            app.act(Command::Turns(turns::Command::Ask), w, cx);
        })
        .unwrap();
    // A message without a model leads to the list, and the plan is on top.
    until(handle, cx, "the models", |app| app.picker.is_some()).await;
    says(handle, cx, "Nothing was sent").await;
    let rows = picker(handle, cx);
    assert_eq!(rows[0].0, "Default model");
    assert_eq!(rows[1].0, "Sign in with ChatGPT…");
    let openai = rows.iter().position(|(m, _)| m.starts_with("openai:"));
    let openai = openai.unwrap();
    assert_eq!(rows[openai].1, "Needs an OpenAI API key");
    draw(handle, cx);
    list_key(handle, cx, "down");
    list_key(handle, cx, "enter");

    // The first try is called off with the button under the prompt.
    open(handle, cx, &tool).await;
    press(handle, cx, "stop-sign-in");
    ended(handle, cx).await;
    told(handle, cx, "cancelled. Nothing was changed").await;

    // The second is declined in the browser.
    act(handle, cx, Command::Settings(settings::Command::SignIn));
    open(handle, cx, &tool).await;
    browser("refuse");
    ended(handle, cx).await;
    says(handle, cx, "was declined").await;

    // The next try takes the place of that message. Asking again while it waits
    // offers to stop it, and Enter keeps it.
    act(handle, cx, Command::Settings(settings::Command::SignIn));
    open(handle, cx, &tool).await;
    handle
        .read_with(cx, |app, _| assert_eq!(app.notice.problem, None))
        .unwrap();
    act(handle, cx, Command::Settings(settings::Command::SignIn));
    next_question(handle, cx, "Waiting for your browser").await;
    answer(handle, cx, 0).await;
    browser("approve");
    ended(handle, cx).await;
    until(handle, cx, "the models", |app| app.picker.is_some()).await;
    says(handle, cx, "Signed in to ChatGPT. Choose a model").await;

    // Web search ends with the model that the user agreed to pay for it.
    pick(handle, cx, openai);
    handle
        .update(cx, |app, _, _| {
            let agent = &mut app.project_mut().chat_mut().agent;
            assert!(agent.offers_web_search());
            agent.set_web_search(true);
        })
        .unwrap();
    act(handle, cx, Command::Models(models::Command::Open));
    until(handle, cx, "the models", |app| app.picker.is_some()).await;
    // There is no arrow press before choosing the first row this time.
    // Give the two Return taps the same separation as in the other lists.
    cx.background_executor()
        .timer(std::time::Duration::from_millis(120))
        .await;
    pick(handle, cx, 0);
    told(handle, cx, "Web search is off now: ").await;

    // A model that needs a key offers the plan next to the key.
    act(handle, cx, Command::Models(models::Command::Open));
    until(handle, cx, "the models", |app| app.picker.is_some()).await;
    pick(handle, cx, openai);
    handle
        .read_with(cx, |app, _| {
            let model = app.project().chat().agent.choice.model.as_deref();
            assert!(model.unwrap().starts_with("openai:"), "{model:?}");
        })
        .unwrap();
    remembered(handle, cx, &tool);
    stay::models(handle, cx, openai).await;
    stay::rows(handle, cx).await;
    act(handle, cx, Command::Turns(turns::Command::Ask));
    next_question(handle, cx, "OpenAI API key").await;
    choose(handle, cx, 2);
    next_question(handle, cx, QUESTION).await;
    answer(handle, cx, 0).await;

    // One that still waits ends with the app. The check script looks at that.
    act(handle, cx, Command::Settings(settings::Command::SignIn));
    open(handle, cx, &tool).await;
    handle
        .read_with(cx, |app, _| {
            assert_eq!(app.editor.text(), DRAFT);
            assert!(!app.work().running() && app.project().chat().agent.history.is_empty());
        })
        .unwrap();
    clear_draft(handle, cx);
    eprintln!("Sign-in passed.");
}

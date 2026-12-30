mod activity;
mod agent;
mod areas;
mod ask;
mod attention;
mod changes;
mod chats;
mod closing;
mod commits;
#[cfg(feature = "voice-local")]
mod conversation;
mod decision;
mod dictate;
mod dictation_key;
mod drafts;
#[cfg(axio_appkit)]
mod editor;
mod files;
#[cfg(not(axio_appkit))]
mod portable;
mod process;
#[cfg(feature = "navigation-trial")]
#[path = "../tests/window/runner.rs"]
mod runner;
#[cfg(feature = "window-trial")]
#[path = "../tests/window/trial.rs"]
mod window_trial;
#[cfg(not(axio_appkit))]
use portable as editor;
mod find;
mod first_window;
mod group;
mod keys;
mod markdown;
mod meanwhile;
mod models;
mod notify;
mod page;
mod picker;
mod pictures;
mod places;
mod project;
mod prompt;
mod question;
mod recovery;
mod rules;
mod saved;
mod search;
mod settings;
#[cfg(unix)]
mod shell;
#[cfg(feature = "voice-local")]
mod speech;
mod speech_model;
mod state;
mod storage;
mod symbols;
mod syntax;
#[cfg(any(test, feature = "window-trial"))]
#[path = "../tests/tables/mod.rs"]
mod tables;
mod terminal;
mod theme;
mod transcript;
mod turn_files;
mod turns;
mod ui;
mod voice;
mod work;
mod workspace;
mod worktrees;
mod writing;

use axio_files::disk;
use dictation::Ended;
use editor::Editor;
use gpui::{
    App, Bounds, Context, Focusable, KeyBinding, Menu, MenuItem, OsAction, PathPromptOptions,
    PromptButton, PromptLevel, QuitMode, Window, WindowBounds, WindowOptions, actions, point,
    prelude::*, px, size,
};
use models::choice;
use project::{Dock, Project};
use settings::{api_key, sign_in};
use std::path::{Path, PathBuf};

actions!(
    axio,
    [
        JumpLatest,
        AddOutput,
        OpenOutput,
        SubmitField,
        QuickOpen,
        SwitchWorktree,
        InsertPath,
        PreviewProjectReplace,
        ApplyProjectReplace,
        Commands,
        Settings,
        Shortcuts,
        NewFile,
        NewFolder,
        MoveFile,
        DeleteFile,
        NextReview,
        NextUnread,
        PickNext,
        PickPrevious,
        PickPageUp,
        PickPageDown,
        PickSelected,
        PrioritizeFollowUp,
        RemoveFollowUp,
        ShowTerminal,
        TallerTerminal,
        ShorterTerminal,
        ResetTerminal,
        ShowFiles,
        ShowChanges,
        FindChat,
        MoveLinesUp,
        MoveLinesDown,
        DuplicateLines,
        ToggleLineComment,
        StartChat,
        CancelField,
        AskAgent,
        StopAgent,
        LargerText,
        SmallerText,
        DefaultText,
        Narrower,
        Wider,
        Open,
        Save,
        SaveAll,
        CloseOtherSaved,
        CopyTo,
        ActivityList,
        DraftRecovery,
        CloseProject,
        RemoveProject,
        SaveDraft,
        RecoverDraft,
        Recover,
        GoToLine,
        GoToSymbol,
        LocationBack,
        LocationForward,
        NextFile,
        PreviousFile,
        CloseFile,
        ReopenFile,
        FocusChat,
        FocusFile,
        FocusNext,
        FocusPrevious,
        ActivateLink,
        NextRegion,
        PreviousRegion,
        Reload,
        Review,
        Sidebar,
        Close,
        CloseWindow,
        Quit,
        Cut,
        Copy,
        Paste,
        SelectAll,
        Undo,
        Redo
    ]
);

actions!(axio, [HoldDictate, HeldSpace, CancelVoice]);
#[cfg(feature = "voice-local")]
actions!(axio, [DemoDictate, DemoQuestion, DemoStatus]);

#[derive(Clone)]
enum Command {
    Settings(settings::Command),
    Chats(chats::Command),
    Files(files::Command),
    Prompt(prompt::Command),
    ProjectSearch(search::Command),
    Commits(commits::Command),
    ProjectEdit(picker::search::replace::Action),
    Commands,
    Shortcuts,
    Worktrees(worktrees::Command),
    Changes(changes::Command),
    Activity(activity::Command),
    LargerText,
    SmallerText,
    DefaultText,
    ResetLayout,
    Voice(voice::Command),
    Find(find::Command),
    Terminal(terminal::Command),
    Turns(turns::Command),
    Models(models::Command),
    CancelField,
    HideDock,
    Dismiss,
    Sample,
    Sidebar,
    Narrower,
    Wider,
    Close,
    CloseWindow,
    Step(bool),
    Region(bool),
    Refresh,
}

impl Command {
    fn changes_text_size(&self) -> bool {
        matches!(
            self,
            Self::LargerText | Self::SmallerText | Self::DefaultText
        )
    }
}

#[derive(PartialEq, Copy, Clone)]
enum Field {
    Search,
    Rename,
}

// The line at the foot of the window.
#[derive(Default)]
struct Notice {
    text: String,
    problem: Option<String>,
    // The text offers notifications, with a button beside it.
    offers: bool,
}
impl Notice {
    // Typing and each action clear a confirmation. An error stays until the
    // user dismisses it, so it can still be read.
    fn settle(&mut self) {
        self.text.clear();
        self.offers = false;
    }
    fn confirm(&mut self, text: String) {
        self.offers = false;
        self.text = text;
    }
    fn failure(&mut self, text: String) {
        self.settle();
        self.problem = Some(text);
    }
}

const KEPT_WORDS: &str = "The draft changed, so your words weren’t inserted.";
const NOTHING_LEFT: &str = "Nothing left to insert.";

enum VoiceMessage {
    #[cfg(feature = "voice-local")]
    Status,
    Text(String),
    Kept,
    Microphone(dictate::Access),
    // What the speech model needs, or how far it has arrived.
    Model,
}

struct Axio {
    recent: Vec<drafts::recent::Entry>,
    place: Option<drafts::Place>,
    // Another window holds the list of open projects, or it can't be read.
    place_unavailable: bool,
    /// What the user chose last, for the first chat of the next project.
    last_choice: choice::Choice,
    projects: Vec<Project>,
    // Turns that an earlier window started in projects not open here.
    returned: Vec<meanwhile::Returned>,
    arrivals: Option<meanwhile::Arrivals>,
    index: usize,
    voice: voice::Session,
    speech: dictate::Speech,
    signing_in: Option<sign_in::Attempt>,
    sign_in_problem: Option<String>,
    #[cfg(feature = "voice-local")]
    voice_controls: bool,
    recording: bool,
    #[cfg(feature = "voice-local")]
    replies: conversation::Replies,
    voice_message: Option<VoiceMessage>,
    // Dictated words whose place in the draft changed. Held in memory only.
    kept_words: Option<String>,
    writing: writing::Writing,
    space_key: bool,
    space: dictation_key::Space,
    modifiers: gpui::Modifiers,
    editor: Editor,
    document: Editor,
    find: find::Find,
    pulls: changes::pull_request::Pulls,
    field: Editor,
    picker: Option<picker::Picker>,
    transcript: transcript::Transcript,
    // The question an agent asks, once its whole text is on screen.
    asked: Option<question::Shown>,
    // What the conversation view last showed, to skip unchanged redraws.
    shown: u64,
    reader: Option<(usize, usize, Option<saved::Cursor>)>,
    input: Option<Field>,
    archived: bool,
    manage: bool,
    tabs_scroll: gpui::ScrollHandle,
    shelf: pictures::Shelf,
    /// Half of the space until somebody drags the edge.
    dock_width: Option<gpui::Pixels>,
    sidebar: bool,
    unwrapped: bool,
    quiet: bool,
    // New terminals skip the startup files of the user's shell.
    bare_shell: bool,
    text_size: theme::TextSize,
    sidebar_width: gpui::Pixels,
    notice: Notice,
    closing: bool,
    sample: Option<PathBuf>,
    focus: gpui::FocusHandle,
    terminal_focus: gpui::FocusHandle,
    terminal_height: Option<gpui::Pixels>,
    grid_origin: std::rc::Rc<std::cell::Cell<gpui::Point<gpui::Pixels>>>,
    grid_press: Option<ui::TerminalPress>,
    grid_link: bool,
    sidebar_focus: gpui::FocusHandle,
    chat_browser: ui::Browser,
    page: Option<page::Open>,
    file_browser: ui::Browser,
    dock_focus: gpui::FocusHandle,
    confirming: bool,
    restoring_files: bool,
    creating_worktree: bool,
    setting_up: Option<picker::setup::SetUp>,
    file_offer: std::rc::Rc<std::cell::RefCell<Option<Vec<PathBuf>>>>,
    path_drop: Option<gpui::Task<()>>,
    git_check: Option<std::sync::Arc<()>>,
    // The newest model check. Unlike a prompt, it blocks nothing.
    checking: Option<std::sync::Arc<picker::models::Check>>,
    watching: bool,
    badge: attention::Badge,
    tell_me: notify::TellMe<notify::Os>,
}

impl Axio {
    fn project(&self) -> &Project {
        &self.projects[self.index]
    }
    fn project_mut(&mut self) -> &mut Project {
        &mut self.projects[self.index]
    }
    // Keys the app answers itself wherever a native view has the keyboard.
    // The key context decides whether Tab is bound where the view sits.
    #[cfg(axio_appkit)]
    fn reserve(text: areas::Text, native: &gpui::NativeView) {
        for area in areas::AREAS {
            area.reserve(text, native);
        }
        native.reserve_action::<JumpLatest>();
        native.reserve_action::<QuickOpen>();
        native.reserve_action::<SwitchWorktree>();
        native.reserve_action::<InsertPath>();
        native.reserve_action::<Commands>();
        native.reserve_action::<Settings>();
        native.reserve_action::<NewFile>();
        native.reserve_action::<NewFolder>();
        native.reserve_action::<MoveFile>();
        native.reserve_action::<DeleteFile>();
        native.reserve_action::<NextReview>();
        native.reserve_action::<NextUnread>();
        native.reserve_action::<ShowFiles>();
        native.reserve_action::<ShowChanges>();
        native.reserve_action::<FindChat>();
        native.reserve_action::<AddOutput>();
        native.reserve_action::<OpenOutput>();
        native.reserve_action::<StartChat>();
        native.reserve_action::<Undo>();
        native.reserve_action::<Redo>();
        native.reserve_action::<Open>();
        native.reserve_action::<ShowTerminal>();
        native.reserve_action::<TallerTerminal>();
        native.reserve_action::<ShorterTerminal>();
        native.reserve_action::<ResetTerminal>();
        native.reserve_action::<AskAgent>();
        native.reserve_action::<StopAgent>();
        native.reserve_action::<Reload>();
        native.reserve_action::<Save>();
        native.reserve_action::<SaveAll>();
        native.reserve_action::<CloseOtherSaved>();
        native.reserve_action::<CopyTo>();
        native.reserve_action::<ActivityList>();
        native.reserve_action::<DraftRecovery>();
        native.reserve_action::<CloseProject>();
        native.reserve_action::<RemoveProject>();
        native.reserve_action::<SaveDraft>();
        native.reserve_action::<RecoverDraft>();
        native.reserve_action::<Recover>();
        native.reserve_action::<GoToLine>();
        native.reserve_action::<GoToSymbol>();
        native.reserve_action::<LocationBack>();
        native.reserve_action::<LocationForward>();
        native.reserve_action::<NextFile>();
        native.reserve_action::<PreviousFile>();
        native.reserve_action::<CloseFile>();
        native.reserve_action::<ReopenFile>();
        native.reserve_action::<FocusChat>();
        native.reserve_action::<FocusFile>();
        native.reserve_action::<FocusNext>();
        native.reserve_action::<FocusPrevious>();
        native.reserve_action::<NextRegion>();
        native.reserve_action::<PreviousRegion>();
        native.reserve_action::<Review>();
        native.reserve_action::<Sidebar>();
        native.reserve_action::<LargerText>();
        native.reserve_action::<SmallerText>();
        native.reserve_action::<DefaultText>();
        native.reserve_action::<Narrower>();
        native.reserve_action::<Wider>();
        native.reserve_action::<Close>();
        native.reserve_action::<CloseWindow>();
        native.reserve_action::<Quit>();
    }
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(not(target_os = "macos"))]
        window.set_window_title("Axio");
        let editor = Editor::new(window, cx);
        #[cfg(axio_appkit)]
        {
            #[cfg(feature = "voice-local")]
            {
                editor.view.reserve_action::<DemoDictate>();
                editor.view.reserve_action::<DemoQuestion>();
                editor.view.reserve_action::<DemoStatus>();
            }
            editor.view.reserve_action::<CancelVoice>();
            editor.view.reserve_action::<HoldDictate>();
            editor.view.reserve_action::<HeldSpace>();
        }
        {
            cx.observe_window_activation(window, |app, window, cx| {
                if !window.is_window_active() {
                    app.drop_voice();
                    // The other window receives these keys coming up.
                    app.space.reset();
                    app.modifiers = Default::default();
                    #[cfg(feature = "voice-local")]
                    app.interrupt_reply();
                    cx.notify();
                }
            })
            .detach();
        }
        cx.observe_window_activation(window, Self::switched_window)
            .detach();
        Self::end_with_other_keys(cx);
        let document = Editor::new(window, cx);
        #[cfg(axio_appkit)]
        {
            document.view.reserve_action::<MoveLinesUp>();
            document.view.reserve_action::<MoveLinesDown>();
            document.view.reserve_action::<DuplicateLines>();
            document.view.reserve_action::<ToggleLineComment>();
        }
        let field = Editor::new(window, cx);
        let find = find::Find::new(window, cx);
        for view in [&editor, &document, &field] {
            #[cfg(axio_appkit)]
            let is_file = std::ptr::eq(view, &document);
            let is_composer = std::ptr::eq(view, &editor);
            #[cfg(axio_appkit)]
            let native = &view.view;
            #[cfg(axio_appkit)]
            Self::reserve(
                if is_file {
                    areas::Text::File
                } else {
                    areas::Text::Other
                },
                native,
            );
            #[cfg(axio_appkit)]
            if std::ptr::eq(view, &field) {
                native.reserve_action::<SubmitField>();
                native.reserve_action::<CancelField>();
                native.reserve_action::<PickNext>();
                native.reserve_action::<PickPrevious>();
                native.reserve_action::<PickPageUp>();
                native.reserve_action::<PickPageDown>();
                native.reserve_action::<PickSelected>();
                native.reserve_action::<PreviewProjectReplace>();
                native.reserve_action::<ApplyProjectReplace>();
                native.reserve_action::<PrioritizeFollowUp>();
                native.reserve_action::<RemoveFollowUp>();
            }
            let changes = view.changes.clone();
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    let edited = changes.next().await;
                    if this
                        .update_in(cx, |app, window, cx| {
                            if edited && app.picker.is_some() {
                                app.update_picker(0, window, cx);
                            } else if edited {
                                app.find_in_edited_file();
                                app.capture();
                                #[cfg(axio_appkit)]
                                if is_file
                                    && app.project().editing()
                                    && !app.project().review
                                    && let Some(buf) = app.project().current()
                                {
                                    app.document.highlight(&app.file_key(), &buf.text);
                                }
                                app.notice.settle();
                                window.set_window_edited(app.projects.iter().any(Project::dirty));
                            }
                            #[cfg(axio_appkit)]
                            if is_composer && let Some(paths) = app.editor.take_drop() {
                                app.act(
                                    Command::Prompt(prompt::Command::DropPaths(paths)),
                                    window,
                                    cx,
                                );
                            }
                            if is_composer {
                                let pasted = app.editor.take_pictures(cx);
                                if !pasted.is_empty() {
                                    app.add_pictures(pasted, cx);
                                }
                            }
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        let transcript = transcript::Transcript::new(window, cx);
        #[cfg(axio_appkit)]
        Self::reserve(areas::Text::Other, &transcript.view);
        #[cfg(axio_appkit)]
        transcript.view.reserve_action::<ActivateLink>();
        let links = transcript.links.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let followed = links.next().await;
                let alive = this.update_in(cx, |app, window, cx| {
                    for href in followed {
                        app.follow(&href, window, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |app, cx| app.may_close(window, cx))
                .unwrap_or(true)
        });
        cx.on_release(|app, cx| {
            let removals = app.clear_notifications(cx);
            notify::leave(removals, cx);
        })
        .detach();
        // The platform may terminate the app without requesting a window
        // close. Capture the last keystroke synchronously while views exist.
        cx.on_app_quit(|app, cx| {
            app.cancel_voice();
            app.speech.model.stop();
            app.signing_in = None;
            app.pulls.stop();
            #[cfg(feature = "voice-local")]
            app.interrupt_reply();
            app.stop_agents();
            let removals = app.clear_notifications(cx);
            if app.place.is_some()
                || app
                    .projects
                    .iter()
                    .any(|p| p.drafts.is_some() || p.queues.is_some())
            {
                app.capture();
                app.close_place();
                for p in &mut app.projects {
                    p.finish_recovery();
                }
            }
            #[cfg(unix)]
            {
                app.close_shells();
                shell::cancel();
            }
            notify::told(removals)
        })
        .detach();
        let sample = std::env::current_exe()
            .ok()
            .and_then(|p| {
                p.ancestors()
                    .nth(if cfg!(target_os = "macos") { 4 } else { 1 })
                    .map(|p| p.join("Nocturne"))
            })
            .filter(|p| p.join("guide.json").is_file());
        let mut app = Self {
            recent: drafts::data_dir()
                .and_then(|d| drafts::recent::load(&d, drafts::now()))
                .unwrap_or_default(),
            place: None,
            place_unavailable: false,
            last_choice: Default::default(),
            projects: vec![Project::default()],
            returned: Vec::new(),
            arrivals: None,
            index: 0,
            speech: dictate::Speech::new(),
            signing_in: None,
            sign_in_problem: None,
            #[cfg(not(feature = "voice-local"))]
            voice: voice::Session::default(),
            #[cfg(feature = "voice-local")]
            voice: voice::Session::conversational(),
            #[cfg(feature = "voice-local")]
            replies: conversation::Replies::default(),
            #[cfg(feature = "voice-local")]
            voice_controls: !cfg!(feature = "voice-integrated"),
            recording: false,
            voice_message: None,
            kept_words: None,
            writing: Default::default(),
            space_key: false,
            space: Default::default(),
            modifiers: Default::default(),
            editor,
            document,
            find,
            pulls: Default::default(),
            field,
            picker: None,
            transcript,
            asked: None,
            shown: 0,
            reader: None,
            input: None,
            archived: false,
            manage: false,
            tabs_scroll: gpui::ScrollHandle::default(),
            shelf: pictures::Shelf::new(cx),
            dock_width: None,
            sidebar: true,
            unwrapped: false,
            quiet: false,
            bare_shell: false,
            text_size: theme::TextSize::default(),
            sidebar_width: px(242.),
            notice: Notice::default(),
            closing: false,
            sample,
            focus: cx.focus_handle(),
            terminal_focus: cx.focus_handle().tab_stop(true),
            terminal_height: None,
            grid_origin: Default::default(),
            grid_press: None,
            grid_link: false,
            sidebar_focus: cx.focus_handle(),
            chat_browser: ui::Browser::new(cx),
            page: None,
            file_browser: ui::Browser::new(cx),
            dock_focus: cx.focus_handle(),
            confirming: false,
            restoring_files: false,
            creating_worktree: false,
            setting_up: None,
            file_offer: Default::default(),
            path_drop: None,
            git_check: None,
            checking: None,
            watching: false,
            badge: attention::Badge::default(),
            tell_me: notify::TellMe::new(notify::os(), notify::name()),
        };
        app.load_preferences();
        app.load_words();
        app.load_last_choice();
        app.load_notifications(window, cx);
        let reopen = app.find_place(cx);
        app.pick_up_turns(cx);
        cx.background_executor()
            .spawn(async {
                if let (Ok(exe), Ok(data)) = (work::executable(), drafts::data_dir()) {
                    saved::delete::finish(&exe, &data);
                }
            })
            .detach();
        if let Some(path) = std::env::args_os()
            .skip(1)
            .find(|s| !s.to_string_lossy().starts_with('-'))
            && app.open(&PathBuf::from(path), window, cx)
            && let Some(panes) = app.project().panes
        {
            app.apply_panes(panes);
        }
        if reopen {
            app.reopen(window, cx);
        }
        cx.on_blur(&app.terminal_focus, window, |app, _, cx| {
            app.end_composition();
            cx.notify();
        })
        .detach();
        cx.on_focus_lost(window, Self::keep_keyboard).detach();
        app.display(window, cx);
        if app.expects_turns() {
            app.watch_work(window, cx);
        }
        app
    }
    // A confirmation never hides an error the user has not dismissed.
    fn tell(&mut self, text: impl Into<String>) {
        self.notice.confirm(text.into());
        #[cfg(axio_appkit)]
        transcript::announce(&self.notice.text);
    }
    fn fail(&mut self, text: impl Into<String>) {
        let text = text.into();
        #[cfg(axio_appkit)]
        transcript::announce(&text);
        self.notice.failure(text);
    }
    fn capture_prompt(&mut self) {
        let cursor = self.editor.cursor();
        let note = self.editor.text();
        let chat = self.project_mut().chat_mut();
        chat.note = note;
        chat.cursor = cursor;
        if chat.note.is_empty() {
            chat.drop_draft();
        }
    }
    fn capture(&mut self) {
        self.capture_prompt();
        self.capture_layout();
        self.project_mut().record_visit();
        if self.project().editing() && !self.project().review {
            let selection = self.document.location();
            self.capture_file();
            self.project_mut().remember_selection(selection);
        }
    }
    fn capture_file(&mut self) {
        let text = self.document.text();
        self.project_mut().edit(text);
        if let Some(base) = self.document.take_base() {
            let p = self.project_mut();
            let buffer = p.buffers.get_mut(p.active.as_ref().unwrap()).unwrap();
            buffer.original = base;
            buffer.recovered_base = None;
            buffer.keep_history = true;
            p.check_disk();
        }
    }
    fn sync_saved_file(&self) {
        let p = self.project();
        if p.editing()
            && !p.review
            && p.current()
                .is_some_and(|b| !b.dirty() && b.conflict.is_none())
        {
            self.document.mark_saved();
        }
    }
    fn fill_chat(&self, cx: &mut Context<Self>) {
        let chat = self.project().chat();
        self.editor.set(
            &chat.note,
            if self.index == 0 {
                (0, "Draft")
            } else {
                (3, "Agent prompt")
            },
            chat.cursor,
            &format!("chat {} {}", self.index, self.project().selected),
            cx,
        );
        self.editor.set_prompts(&chat.recall());
    }
    fn display_chat(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.fill_chat(cx);
        self.focus_editor(window, cx);
    }
    fn file_key(&self) -> String {
        let name = self.project().active.as_deref().unwrap_or_default();
        format!("file {} {name}", self.index)
    }
    fn display(&self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.project();
        self.display_chat(window, cx);
        if p.editing() {
            let buf = p.current().unwrap();
            if let Some(i) = p
                .tabs
                .iter()
                .position(|path| Some(path) == p.active.as_ref())
            {
                self.tabs_scroll.scroll_to_item(i);
            }
            if p.review {
                self.document
                    .review(project::diff(buf.baseline(), &buf.text), cx);
            } else {
                let cursor = p
                    .positions
                    .get(p.active.as_ref().unwrap())
                    .copied()
                    .unwrap_or(0);
                self.document
                    .set(&buf.text, (1, "File editor"), cursor, &self.file_key(), cx);
                // Save All may have written this file while another tab was active.
                self.sync_saved_file();
                self.document.wrap(!self.unwrapped);
            }
        }
        self.focus_surface(window, cx);
        // Native editors may attach on the following frame. Don't take
        // focus back if a keyboard or pointer action already moved it.
        let original = window.focused(cx);
        let this = cx.weak_entity();
        window.on_next_frame(move |window, cx| {
            let _ = this.update(cx, |app, cx| {
                if !app.terminal_focus.is_focused(window)
                    && original.is_some_and(|focus| focus.is_focused(window))
                {
                    app.focus_surface(window, cx);
                }
            });
        });
        window.set_window_edited(self.projects.iter().any(Project::dirty));
        cx.notify();
    }
    fn focus_surface(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &self.page {
            window.focus(&open.list.focus, cx);
        } else if self.work().expanded {
            window.focus(&self.terminal_focus, cx);
        } else if self.project().editing() {
            window.focus(&self.document.view.focus_handle(cx), cx);
            self.document.focus_text();
        } else {
            // In a narrow window the side pane covers the prompt. Use a
            // persistent target there, since the controls in the pane can be
            // replaced on the next draw.
            match self.project().dock.filter(|_| self.compact(window)) {
                Some(Dock::Files) => window.focus(&self.file_browser.focus, cx),
                Some(Dock::Changes) => window.focus(&self.dock_focus, cx),
                _ => self.focus_editor(window, cx),
            }
        }
    }
    // A click focuses a control, and what it does can remove that control.
    // Shortcuts and menus start from the focused element, so with nothing
    // drawn there none of them would reach the app. GPUI calls this only then.
    fn keep_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.picker {
            // A Return that still waits for its results counts only while the
            // field keeps the keyboard.
            picker.pending_open = None;
            window.focus(&self.field.view.focus_handle(cx), cx);
            self.field.focus_text();
        } else {
            self.focus_surface(window, cx);
        }
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
    }
    // The regions on screen, in reading order.
    fn regions(&self, window: &Window) -> Vec<keys::Region> {
        use keys::Region::*;
        if self.page.is_some() {
            // It takes the place of the chat and of the panes.
            let sidebar = self.sidebar.then_some(Sidebar);
            return sidebar.into_iter().chain([Chat]).collect();
        }
        let expanded = self.work().expanded;
        let dock = self.project().dock.is_some();
        let mut shown = Vec::new();
        if self.sidebar {
            shown.push(Sidebar);
        }
        if !expanded && (!dock || !self.compact(window)) {
            shown.push(Chat);
        }
        if !expanded && dock {
            shown.push(Dock);
        }
        if self.work().panel {
            shown.push(Terminal);
        }
        shown
    }
    fn region(&self, window: &Window, cx: &App) -> keys::Region {
        if self.terminal_focus.is_focused(window) {
            keys::Region::Terminal
        } else if self.sidebar_focus.contains_focused(window, cx) {
            keys::Region::Sidebar
        } else if self.dock_focus.contains_focused(window, cx) {
            keys::Region::Dock
        } else {
            keys::Region::Chat
        }
    }
    fn focus_region(&self, region: keys::Region, window: &mut Window, cx: &mut Context<Self>) {
        let first_control = |handle: &gpui::FocusHandle, window: &mut Window, cx: &mut App| {
            // A region's own handle comes just before its controls in tab order.
            window.focus(handle, cx);
            window.focus_next(cx);
        };
        match region {
            keys::Region::Sidebar => first_control(&self.sidebar_focus, window, cx),
            keys::Region::Chat => self.focus_editor(window, cx),
            keys::Region::Dock if self.project().editing() => {
                window.focus(&self.document.view.focus_handle(cx), cx);
                self.document.focus_text();
            }
            keys::Region::Dock => first_control(&self.dock_focus, window, cx),
            keys::Region::Terminal => window.focus(&self.terminal_focus, cx),
        }
    }
    // This window came to the front or went behind another one.
    fn switched_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One behind another may not draw, so start again here.
        self.asked = None;
        if window.is_window_active() {
            self.back_from_another_app(window, cx);
            self.refresh_visible(window, cx);
            for i in 1..self.projects.len() {
                self.refresh_branch(i, cx);
            }
        } else {
            self.left_for_another_app();
            self.grid_link = false;
            self.grid_press = None;
            cx.notify();
        }
    }
    fn decision_pending(&self, window: &Window) -> bool {
        self.closing || self.confirming || self.restoring_files || window.has_active_prompt()
    }
    fn open(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match Project::open(path) {
            Ok(mut p) => {
                // Finish both lookups while the previous project still owns them.
                self.close_find();
                self.finish_picker();
                self.page = None;
                self.index = if let Some(i) = self
                    .projects
                    .iter()
                    .position(|existing| existing.root == p.root)
                {
                    i
                } else {
                    p.check_recovery();
                    self.add_project(p, window, cx)
                };
                let home = group::home(&self.projects, self.index);
                self.projects[home].collapsed = false;
                self.refresh_branch(self.index, cx);
                if changes::worktrees::lost::lost(&self.project().root) {
                    self.show_way_back(window, cx);
                }
                self.project_mut().review = false;
                self.sidebar = true;
                true
            }
            Err(e) => {
                self.fail(e.to_string());
                false
            }
        }
    }
    fn pick(&mut self, terminal: bool, window: &mut Window, cx: &mut Context<Self>) {
        let move_draft = !terminal && self.index == 0 && !self.project().chat().note.is_empty();
        if !ask::allowed() {
            return;
        }
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                if move_draft {
                    "Move draft here"
                } else {
                    "Open project"
                }
                .into(),
            ),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = selection.await;
            let _ = this.update_in(cx, move |app, window, cx| match result {
                Ok(Ok(Some(paths))) if !paths.is_empty() => {
                    app.capture();
                    let opened = app.open(&paths[0], window, cx);
                    if opened && !project::in_git(&app.project().root) {
                        app.tell("This folder isn't in Git: a command's changes have no simple way back.");
                    }
                    if move_draft && app.index!=0 && opened {
                        let (scratch,rest)=app.projects.split_at_mut(1);
                        let target=&mut rest[app.index-1];
                        let moved=target.take_draft(&mut scratch[0]);
                        target.dock=None;
                        target.work.expanded=false;
                        if !moved{
                            app.tell("This project has a draft. Your first draft is still in Scratchpad.");
                        }
                    }
                    app.display(window, cx);
                    if terminal && app.index != 0 && opened {
                        app.show_terminal(window, cx);
                    }
                }
                Ok(Ok(_)) => {}
                _ => {
                    app.fail("Could not open the folder picker.");
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn copy_to(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.project();
        let chat = p.selected;
        let note = matches!(cmd, Command::Prompt(prompt::Command::SaveDraft)) || !p.editing();
        let clear = note && matches!(cmd, Command::Files(files::Command::Save));
        let text = if note {
            p.chat().note.clone()
        } else {
            p.current().unwrap().text.clone()
        };
        if text.is_empty() && note {
            self.fail("Write a draft first.");
            return;
        }
        let root = if self.index != 0 {
            p.root.clone()
        } else {
            std::env::home_dir().unwrap_or_default()
        };
        if !ask::allowed() {
            return;
        }
        let path = cx.prompt_for_new_path(&root, Some(if !note { "copy.txt" } else { "Notes.md" }));
        let target = self.index;

        cx.spawn_in(window, async move |this, cx| {
            let result = path.await;
            let _ = this.update_in(cx, move |app, window, cx| {
                app.capture();
                if target != 0 && app.projects[target].root != root {
                    return;
                }
                match result {
                    Ok(Ok(Some(path))) => match project::save_copy(&path, &text) {
                        Ok(()) => {
                            if clear && app.projects[target].work.chats[chat].note == text {
                                app.projects[target].work.chats[chat].clear_draft();
                                if target == app.index && app.project().selected == chat {
                                    app.display_chat(window, cx);
                                }
                            }
                            if target != 0 {
                                let _ = app.projects[target].browse(Path::new(""));
                            }
                            app.tell(if note {
                                "Draft saved to a new file."
                            } else {
                                "Copy saved. Original buffer kept."
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                            app.fail("That name already exists. Choose a new name.")
                        }
                        Err(e) => app.fail(e.to_string()),
                    },
                    Ok(Ok(None)) => {}
                    _ => app.fail("Could not open the save panel."),
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn reload_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.project_mut().reload() {
            Ok(()) => {
                self.project_mut().review = false;
                self.document.forget(&self.file_key());
                self.display(window, cx);
                self.tell("Reloaded from disk");
            }
            Err(e) => self.fail(format!("Could not reload. Edits kept. {e}")),
        }
        cx.notify();
    }
    fn confirm_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(buf) = self.project().current() else {
            return;
        };
        if !buf.dirty() {
            self.reload_file(window, cx);
            return;
        }
        if self.decision_pending(window) {
            return;
        }
        let index = self.index;
        let active = self.project().active.clone();
        let draft = buf.text.clone();
        let answer = decision::ask_or(
            "Keep edits",
            "Discard edits and reload this file?",
            "This replaces only the current file’s unsaved edits with the version on disk.",
            vec![("Discard and reload", ())],
            window,
            cx,
        );
        self.confirming = true;
        cx.spawn_in(window, async move |this, cx| {
            let discard = answer.await.is_some();
            let _ = this.update_in(cx, move |app, window, cx| {
                app.confirming = false;
                if !discard {
                    return;
                }
                app.capture();
                if app.index == index
                    && app.project().active == active
                    && app.project().current().is_some_and(|b| b.text == draft)
                {
                    app.reload_file(window, cx)
                }
            });
        })
        .detach();
    }
    fn target(&self) -> voice::Target {
        voice::Target {
            project: self.index,
            chat: self.project().selected,
            stamp: self.editor.draft_stamp(),
            turn: self.project().chat().agent.target(),
            project_turn: self.project().visible_turn(),
        }
    }

    fn voice_allowed(&self, window: &Window) -> bool {
        #[cfg(feature = "voice-local")]
        if !self.voice.by_key()
            && (!self.voice_controls
                || self.index == 0
                || self.project().chat().agent.asks().is_some())
        {
            return false;
        }
        self.can_dictate(window)
    }

    // The key edits a draft just as typing does, also in the scratchpad and
    // while an agent waits for an answer. It can't give that answer.
    fn can_dictate(&self, window: &Window) -> bool {
        // The trial's window stays hidden, so it is never the active one.
        (window.is_window_active() || cfg!(feature = "navigation-trial"))
            && !self.decision_pending(window)
            && self.input.is_none()
            && !self.covered()
            && !self.work().expanded
            && !(self.project().dock.is_some() && self.compact(window))
    }

    fn voice_input(&mut self, input: voice::Input, window: &mut Window, cx: &mut Context<Self>) {
        use voice::Input;
        #[cfg(feature = "voice-local")]
        if self.voice.hands_free.is_some() {
            use voice::Control;
            match voice::HandsFree::control(input, self.replies.busy()) {
                Control::End => {
                    self.notice.settle();
                    self.cancel_voice();
                    self.interrupt_reply();
                    self.voice_message("Conversation ended. Mic off.".into());
                }
                Control::SpeakNow if self.voice_allowed(window) => self.speak_now(window, cx),
                // An announcement could reach the open microphone.
                Control::Unsupported(reason) if self.voice.active.is_some() => {
                    self.notice.confirm(reason.into());
                }
                Control::Unsupported(reason) => self.tell(reason),
                Control::SpeakNow | Control::Ignore => {}
            }
            return;
        }
        let allowed = self.voice_allowed(window)
            || matches!(input, Input::KeyDown) && self.can_dictate(window);
        if !allowed {
            self.drop_voice();
            return;
        }
        #[cfg(feature = "voice-local")]
        if matches!(input, Input::Toggle(_)) && speech::microphone() {
            if self.voice.active.is_some() {
                self.drop_voice();
            } else {
                self.voice_message("Hold a voice button to use the microphone.".into());
            }
            return;
        }
        // A pointer press leaves focus where it was, for example in the
        // transcript. The keyboard route has already returned to the prompt.
        #[cfg(feature = "voice-local")]
        if matches!(input, Input::Press(_))
            && self.voice.active.is_none()
            && self.editor.draft_stamp() == 0
        {
            self.focus_editor(window, cx);
        }
        let previous = self.voice.active;
        #[cfg(feature = "voice-local")]
        if matches!(
            input,
            Input::Press(_) | Input::Toggle(_) | Input::Typed | Input::Cancel | Input::KeyDown
        ) {
            self.interrupt_reply();
        }
        #[cfg(feature = "voice-local")]
        let draft = matches!(input, Input::Typed).then(|| self.editor.text());
        #[cfg(not(feature = "voice-local"))]
        let draft: Option<String> = None;
        let effect = self
            .voice
            .handle(input, self.target(), draft.as_deref().unwrap_or_default());
        match (previous, self.voice.active) {
            (None, Some(h)) => {
                #[cfg(feature = "voice-local")]
                self.listen(h.id, window, cx);
                #[cfg(not(feature = "voice-local"))]
                self.dictate(h.id, window, cx);
            }
            (Some(h), None) => self.end_input(h.id, false),
            (Some(old), Some(h)) if h.released && !old.released => self.end_input(h.id, true),
            _ => {}
        }
        if matches!(input, Input::Cancel) {
            self.cancel_voice();
            self.voice_message("Cancelled.".into());
        } else {
            self.apply_voice(effect, draft.is_some(), Ended::Released, window, cx);
        }
    }

    // Whether the user dictates, or talks with Axio or listens to it.
    fn speaks(&self) -> bool {
        #[cfg(feature = "voice-local")]
        if self.replies.busy() {
            return true;
        }
        self.voice.loss().is_some()
    }

    fn cancel_voice(&mut self) {
        #[cfg(feature = "voice-local")]
        if self.voice.hands_free.is_some() {
            self.notice.settle();
        }
        if let Some(h) = self.voice.active {
            self.end_input(h.id, false);
        }
        self.voice.cancel();
    }

    fn end_input(&mut self, id: u64, release: bool) {
        self.recording = false;
        if !self.speech.end(id, release) {
            #[cfg(feature = "voice-local")]
            speech::end(id, release);
        }
    }

    // Stop input that the user did not cancel, and say so. Once it has
    // stopped there is nothing left to report again.
    fn drop_voice(&mut self) {
        if self.voice.transcribing() {
            return;
        }
        self.stop_voice();
    }

    fn stop_voice(&mut self) {
        let Some(lost) = self.voice.loss() else {
            return;
        };
        let shortcut = self.voice.brief();
        self.cancel_voice();
        if shortcut {
            return;
        }
        // This announcement can cut off the one for the review that caused it.
        let review = self.project().chat().agent.asks().is_some();
        self.voice_message(if review {
            format!("An agent needs you. {lost}")
        } else {
            lost.into()
        });
    }

    #[cfg(feature = "voice-local")]
    fn speak_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.voice.hands_free.is_some() && self.replies.busy() {
            self.notice.settle();
            self.interrupt_reply();
            self.focus_editor(window, cx);
        }
    }

    fn voice_message(&mut self, message: String) {
        #[cfg(axio_appkit)]
        transcript::announce(&message);
        self.voice_message = Some(VoiceMessage::Text(message));
    }

    fn keep_words(&mut self, heard: &str) {
        let words = self.writing.write(heard, "", 0..0);
        if words.is_empty() {
            self.voice_message(NOTHING_LEFT.into());
            return;
        }
        self.kept_words = Some(words);
        #[cfg(axio_appkit)]
        transcript::announce(KEPT_WORDS);
        self.voice_message = Some(VoiceMessage::Kept);
    }

    fn apply_voice(
        &mut self,
        effect: voice::Effect<'_>,
        _typed: bool,
        ended: Ended,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        use voice::Effect;
        let message = match effect {
            Effect::None => return,
            Effect::Insert(target, heard) => {
                let words = self
                    .editor
                    .prompt_range()
                    .map(|at| self.writing.write(heard, &self.editor.text(), at));
                match words {
                    Some(words) if words.is_empty() => NOTHING_LEFT.into(),
                    Some(words) if self.editor.insert(target, &words) => {
                        self.capture_prompt();
                        voice::insert_feedback(ended)
                    }
                    _ => {
                        self.keep_words(heard);
                        return;
                    }
                }
            }
            Effect::Keep(heard) => {
                self.keep_words(heard);
                return;
            }
            #[cfg(feature = "voice-local")]
            Effect::EndConversation(why) => {
                self.notice.settle();
                match why {
                    Some(why) => format!("Conversation ended. Mic off. {}", why.message()),
                    None => "Conversation ended. Mic off.".into(),
                }
            }
            #[cfg(feature = "voice-local")]
            Effect::Talk(question) => {
                self.converse(question, _typed, _window, _cx);
                return;
            }
            #[cfg(feature = "voice-local")]
            Effect::Status => {
                let status = work::workspace_status(&self.projects, self.index);
                self.read_aloud(&status.replace(" · ", ". "), _window, _cx);
                #[cfg(axio_appkit)]
                transcript::announce(&status);
                self.voice_message = Some(VoiceMessage::Status);
                return;
            }
            #[cfg(feature = "voice-local")]
            Effect::ViewRun(id) => {
                if let Some(chat) = self
                    .work()
                    .chats
                    .iter()
                    .position(|c| c.agent.target() == Some(id))
                {
                    self.act(
                        Command::Chats(chats::Command::Show(self.index, chat)),
                        _window,
                        _cx,
                    );
                }
                return;
            }
            #[cfg(feature = "voice-local")]
            Effect::ConfirmStop(id) => {
                self.voice_message = None;
                self.confirm_stop(id, _window, _cx);
                return;
            }
            Effect::Cancelled(lost) => lost.into(),
            Effect::Refused(why) => why.message().into(),
        };
        self.voice_message(message);
    }

    fn set_text_size(&mut self, size: theme::TextSize) {
        if self.text_size == size {
            return;
        }
        self.text_size = size;
        #[cfg(axio_appkit)]
        {
            for editor in [&self.editor, &self.document, &self.field]
                .into_iter()
                .chain(areas::texts(self))
                .chain(self.pulls.editors())
            {
                editor.set_scale(size.factor());
            }
            self.transcript.set_scale(size.factor());
        }
    }

    fn prepare(&mut self, cmd: &Command) {
        self.grid_press = None;
        self.grid_link = false;
        let rules = cmd.rules(&rules::Open::now(self));
        if rules.before == rules::Before::Nothing {
            return;
        }
        #[cfg(feature = "voice-local")]
        {
            if self.voice.hands_free.is_some() {
                self.interrupt_reply();
            }
            if rules.stops_reply {
                self.interrupt_reply();
            }
        }
        {
            // Kept words stay on offer until they are copied or dismissed.
            if !matches!(self.voice_message, Some(VoiceMessage::Kept)) {
                self.voice_message = None;
            }
            self.drop_voice();
        }
        if rules.before == rules::Before::Dictation {
            return;
        }
        if self.find.surface.is_some() && !rules.keeps_find {
            self.close_find();
        }
        self.capture();
        self.notice.settle();
        if !matches!(rules.field, rules::OnField::Stays) {
            if self.input == Some(Field::Search) && matches!(rules.field, rules::OnField::Clears) {
                self.end_message_search();
            }
            self.input = None;
        }
        if !rules.keeps_manage {
            self.manage = false;
        }
    }

    fn end_composition(&mut self) {
        self.grid_press = None;
        self.grid_link = false;
        // Focus belongs to the window. A project switch can precede its blur event.
        for project in &mut self.projects {
            if let Some(shell) = project.work.shell_mut() {
                shell.selected.release();
                shell.mark = Default::default();
            }
        }
    }
    fn line_target(&self) -> Option<project::lines::Target> {
        let p = self.project();
        if !p.editing() || p.review || self.work().expanded {
            return None;
        }
        Some(project::lines::Target {
            project: self.index,
            path: p.active.clone()?,
            revision: self.document.revision(),
            selection: self.document.location()?,
        })
    }
    fn act(&mut self, cmd: Command, window: &mut Window, cx: &mut Context<Self>) {
        if self.restoring_files {
            self.tell("Wait for the file restore to finish.");
            cx.notify();
            return;
        }
        let cmd = self.pull_key(cmd, window, cx);
        let cmd = cmd.of().and_then(|own| own.stands_for(self)).unwrap_or(cmd);
        // A different command cancels pending reads, never an approved write.
        self.git_check = None;
        self.file_offer.take();
        self.path_drop = None;
        if let Command::Prompt(prompt::Command::DropPaths(paths)) = cmd {
            self.drop_paths(paths, window, cx);
            return;
        }
        if let Command::Changes(changes::Command::ReviewCommit(message)) = cmd {
            self.review_commit(message, window, cx);
            return;
        }
        if let Command::Turns(turns::Command::SendDecline(run, request)) = cmd {
            self.confirm_decline(run, request, window, cx);
            return;
        }
        if let Command::Turns(turns::Command::DeclineNote(run, request)) = cmd {
            if self.decision_pending(window) {
                return;
            }
            if self.decline_target(run, request).is_none() {
                self.tell("This request is no longer waiting.");
                cx.notify();
                return;
            }
        }
        if !self.terminal_action_current(&cmd, window) {
            return;
        }
        if let Command::Worktrees(worktrees::Command::Visit(row)) = cmd {
            self.visit_worktree(row, window, cx);
            return;
        }
        if let Command::Worktrees(worktrees::Command::ReviewRemoval(row)) = cmd {
            self.review_removal(row, window, cx);
            return;
        }
        if let Command::Worktrees(worktrees::Command::PickBase(at)) = cmd {
            self.pick_base(at, window, cx);
            return;
        }
        if let Command::Worktrees(worktrees::Command::ReviewTask(at, name)) = cmd {
            self.review_task(at, name, window, cx);
            return;
        }
        if matches!(
            cmd,
            Command::Worktrees(worktrees::Command::Switch)
                | Command::Worktrees(worktrees::Command::Remove)
                | Command::Worktrees(worktrees::Command::SetUp)
                | Command::Worktrees(worktrees::Command::Branches(_))
        ) && (self.index == 0 || self.decision_pending(window))
        {
            if self.index == 0 {
                self.tell("Open a Git project to use branches and worktrees.");
                cx.notify();
            }
            return;
        }
        if matches!(cmd, Command::CancelField)
            && self
                .picker
                .as_ref()
                .and_then(|p| p.preview.as_ref())
                .is_some_and(|panel| panel.confirming())
        {
            self.cancel_project_review(window, cx);
            return;
        }
        // Check before prepare can cancel a hold, clear the input or silence a reply.
        if let Command::Files(files::Command::JumpToSymbol(jump)) = &cmd
            && !self.check_symbol(jump, window, cx)
        {
            return;
        }
        if matches!(cmd, Command::Files(files::Command::GoToSymbol)) {
            if self.decision_pending(window) {
                return;
            }
            if self.line_target().is_none() {
                self.tell("Open a file and finish composing text to go to a symbol.");
                cx.notify();
                return;
            }
        }
        if let Command::Files(files::Command::EditLines(_, target)) = &cmd
            && (self.decision_pending(window) || self.line_target().as_ref() != Some(target))
        {
            return;
        }
        if let Command::Prompt(prompt::Command::MoveDraftTo(target)) = &cmd
            && !self.current_transfer(target)
        {
            return;
        }
        if matches!(
            cmd,
            Command::Prompt(prompt::Command::MoveDraft)
                | Command::Prompt(prompt::Command::MoveDraftTo(_))
                | Command::Worktrees(worktrees::Command::Send)
        ) {
            if self.decision_pending(window)
                || !self.project_composer()
                || self.checking.is_some()
                || self.editor.prompt_range().is_none()
            {
                return;
            }
            if self.voice.active.is_some() {
                return;
            }
            #[cfg(feature = "voice-local")]
            if self.recording || self.voice.hands_free.is_some() {
                return;
            }
        }
        if matches!(cmd, Command::Changes(changes::Command::CommentLine(_))) {
            if self.index == 0 || self.work().expanded || self.decision_pending(window) {
                return;
            }
            if self.voice.active.is_some() {
                self.tell("Finish the voice input before commenting on a line.");
                cx.notify();
                return;
            }
            #[cfg(feature = "voice-local")]
            if self.recording || self.voice.hands_free.is_some() {
                self.tell("Finish the voice input before commenting on a line.");
                cx.notify();
                return;
            }
        }
        if matches!(cmd, Command::Prompt(prompt::Command::InsertPath))
            && (!self.project_composer()
                || self.decision_pending(window)
                || self.editor.prompt_range().is_none())
        {
            self.tell("Finish editing and focus a project prompt to insert a path.");
            cx.notify();
            return;
        }
        #[cfg(feature = "voice-local")]
        if matches!(cmd, Command::Turns(turns::Command::Ask))
            && self.voice_controls
            && self.input.is_none()
            && !work::scripted()
            && !self.agent_draft_ready()
        {
            self.tell("Agent sends need an enabled, idle draft.");
            return;
        }
        if let Command::Terminal(terminal::Command::AddOutput(target))
        | Command::Terminal(terminal::Command::OpenOutput(target))
        | Command::Terminal(terminal::Command::OpenOutputAt(target, _)) = &cmd
        {
            if *target != self.output_target(cx)
                || self.index == 0
                || !self.work().panel
                || self.covered()
                || self.input.is_some()
                || self.decision_pending(window)
                || self
                    .work()
                    .shell()
                    .is_none_or(|shell| !shell.mark.borrow().text.is_empty())
            {
                return;
            }
            if self.voice.active.is_some() {
                return;
            }
            #[cfg(feature = "voice-local")]
            if self.recording || self.voice.hands_free.is_some() {
                return;
            }
            if self.find.waits_for_output() {
                self.tell("Find a match or clear the search before using the terminal selection.");
                cx.notify();
                return;
            }
        }
        if let Command::Prompt(prompt::Command::LoadFollowUp(item))
        | Command::Prompt(prompt::Command::MakeNext(item))
        | Command::Prompt(prompt::Command::RemoveFollowUp(item)) = &cmd
            && (self.index == 0
                || !self.project().chat().contains_queued(item)
                || !self
                    .picker
                    .as_ref()
                    .is_some_and(|p| p.shows_queued(item.index, &self.field.text())))
        {
            return;
        }
        if let Command::Files(files::Command::Create(owner, path)) = &cmd
            && (self.index != *owner
                || !self
                    .picker
                    .as_ref()
                    .is_some_and(|p| p.creating == Some(*owner))
                || self.field.text() != *path)
        {
            return;
        }
        if !self.naming_current(&cmd) {
            return;
        }
        let row = matches!(
            cmd,
            Command::Files(files::Command::Move) | Command::Files(files::Command::Delete)
        )
        .then(|| self.focused_row(window, cx))
        .flatten();
        if let Command::Files(files::Command::JumpTo(owner, path, line, column)) = &cmd
            && (*owner != self.index
                || !self.project().editing()
                || self.project().review
                || self.project().active.as_ref() != Some(path)
                || !self.picker.as_ref().is_some_and(|p| p.go_to.is_some())
                || picker::line_column(&self.field.text()) != Some((*line, *column)))
        {
            return;
        }
        if cmd.of().is_some_and(|own| !own.ready(self, window, cx)) {
            return;
        }
        let position = match &cmd {
            Command::Files(files::Command::OpenAt(_, line, column)) => Some((*line, *column)),
            Command::Files(files::Command::Open(_)) => {
                self.picker.as_ref().and_then(|p| p.position)
            }
            _ => None,
        };
        let search = (matches!(
            cmd,
            Command::Chats(chats::Command::Show(..))
                | Command::Chats(chats::Command::Restore(..))
                | Command::Chats(chats::Command::SearchSaved)
                | Command::Chats(chats::Command::SearchMessages)
                | Command::Chats(chats::Command::SavedPage(..))
        ) && self.input == Some(Field::Search))
        .then(|| self.field.text().trim().to_owned())
        .filter(|s| !s.is_empty());
        let rules = cmd.rules(&rules::Open::now(self));
        let ends = rules.list == rules::OnList::Ends;
        if self.picker.is_some() && (ends || rules.list == rules::OnList::Closes) {
            self.dismiss_picker(window, cx);
            if ends {
                return;
            }
        }
        let keep_settings = rules.list == rules::OnList::Refreshes;
        if self.uncover(rules.page, window, cx) {
            return;
        }
        if matches!(
            cmd,
            Command::Files(files::Command::LocationBack)
                | Command::Files(files::Command::LocationForward)
        ) && !self.project().navigation.can_go(matches!(
            cmd,
            Command::Files(files::Command::LocationForward)
        )) {
            self.tell(
                if matches!(cmd, Command::Files(files::Command::LocationForward)) {
                    "No later editor location."
                } else {
                    "No earlier editor location."
                },
            );
            cx.notify();
            return;
        }
        self.prepare(&cmd);
        // Tab switches and reply links already dispatch File or FileAt.
        let from = rules
            .records_place
            .then(|| self.project().place())
            .flatten();
        let previous_project = self.index;
        let was_terminal = self.terminal_focus.is_focused(window);
        let reveal_editor = rules.reveals_editor;
        let previous_files = (self.project().dock == Some(Dock::Files)).then_some(self.index);
        let reveal =
            self.project().editing() && matches!(cmd, Command::Files(files::Command::Toggle));
        let mut reload = false;
        match cmd {
            Command::Voice(voice::Command::Input(input)) => self.voice_input(input, window, cx),
            Command::Voice(voice::Command::KeptWords(copy)) => {
                self.voice_message = None;
                if let Some(words) = self.kept_words.take()
                    && copy
                {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(words));
                    self.tell("Dictated words copied.");
                }
                self.focus_editor(window, cx);
            }
            Command::Voice(voice::Command::AllowMicrophone(shown)) => {
                self.allow_microphone(shown, window, cx)
            }
            Command::Voice(voice::Command::Model) => self.speech_model(window, cx),
            Command::Voice(voice::Command::FetchModel(start)) => {
                self.fetch_model(start, window, cx)
            }
            Command::Voice(voice::Command::ToggleKey) => self.toggle_dictation_key(),
            Command::Voice(voice::Command::ToggleStyle) => self.toggle_dictation_style(),
            Command::Voice(voice::Command::NextSpelling) => self.next_spelling(),
            Command::Voice(voice::Command::Words) => self.open_picker(cmd, window, cx),
            Command::Voice(voice::Command::EditWord(word)) => self.edit_word(&word, cx),
            Command::Voice(voice::Command::AddWord(word)) => self.change_word(&word, true, cx),
            Command::Voice(voice::Command::RemoveWord(word)) => self.change_word(&word, false, cx),
            #[cfg(feature = "voice-local")]
            Command::Voice(voice::Command::StartConversation) => {
                self.start_conversation(window, cx)
            }
            #[cfg(feature = "voice-local")]
            Command::Voice(voice::Command::SpeakNow) => self.speak_now(window, cx),
            #[cfg(feature = "voice-local")]
            Command::Voice(voice::Command::Setup) => self.voice_setup(window, cx),
            #[cfg(feature = "voice-local")]
            Command::Voice(voice::Command::Toggle) => {
                if cfg!(feature = "voice-integrated") && !self.decision_pending(window) {
                    self.interrupt_reply();
                    self.drop_voice();
                    self.voice_controls = !self.voice_controls;
                    self.tell(if self.voice_controls {
                        "Local voice selected. Mic off until you hold a button or start a conversation."
                    } else {
                        "Agent selected. Voice off. Sending requires confirmation."
                    });
                    self.focus_editor(window, cx);
                }
            }
            #[cfg(feature = "voice-local")]
            Command::Voice(voice::Command::ToggleInterruption) => {
                self.voice.wait_for_playback = !self.voice.wait_for_playback;
            }
            #[cfg(feature = "voice-local")]
            Command::Voice(voice::Command::ToggleShortReplies) => {
                self.replies.short = !self.replies.short;
            }
            #[cfg(feature = "voice-local")]
            Command::Voice(voice::Command::ToggleReplies) => {
                self.replies.muted = !self.replies.muted;
                self.replies.quiet();
                if !keep_settings {
                    self.focus_editor(window, cx);
                }
            }
            Command::Find(cmd) => self.run_find(cmd, window, cx),
            Command::ProjectSearch(cmd) => self.run_search(cmd, window, cx),
            // Picking one ends before this.
            Command::Commits(_) => self.open_commits(window, cx),
            Command::Chats(chats::Command::Refresh) => {
                self.read_saved_page(workspace::SavedRead::Refresh, window, cx)
            }
            Command::Chats(chats::Command::Latest) => {
                self.act(Command::Prompt(prompt::Command::Draft), window, cx);
                if let Some(cursor) = &self.project().chat().saved_cursor
                    && cursor.page < cursor.pages
                {
                    self.read_saved_page(workspace::SavedRead::Page(cursor.pages), window, cx);
                } else {
                    self.transcript.latest();
                }
            }
            Command::Files(files::Command::Create(_, name)) => {
                match self.project_mut().create_file(&name) {
                    Ok(()) => {
                        self.dismiss_picker(window, cx);
                        self.document.forget(&self.file_key());
                        self.tell(format!("Created {name}"));
                        reload = true;
                    }
                    Err(error) => self.fail(format!("Could not create the file. {error}")),
                }
            }
            Command::Files(files::Command::CreateFolder(_, name)) => {
                self.create_folder(&name, window, cx)
            }
            Command::Files(files::Command::MoveTo(_, target, to)) => {
                self.confirm_move(target, to, window, cx)
            }
            Command::Files(files::Command::QuickOpen)
            | Command::Files(files::Command::New)
            | Command::Files(files::Command::NewFolder)
                if self.index == 0 =>
            {
                self.pick(false, window, cx)
            }
            Command::Files(files::Command::Move)
            | Command::Files(files::Command::MoveRow(_))
            | Command::Files(files::Command::Delete)
            | Command::Files(files::Command::DeleteRow(_))
                if self.index == 0 =>
            {
                self.tell("Open a project first.")
            }
            Command::Files(files::Command::Move) => self.manage_focused(false, row, window, cx),
            Command::Files(files::Command::Delete) => self.manage_focused(true, row, window, cx),
            Command::Files(files::Command::MoveRow(path)) => self.name_file(&path, window, cx),
            Command::Files(files::Command::DeleteRow(path)) => {
                self.confirm_delete(&path, window, cx)
            }
            Command::Files(files::Command::JumpToSymbol(jump)) => {
                let selection = self.project().current().and_then(|buffer| {
                    project::Selection::from_bytes(&buffer.text, jump.range, false)
                });
                self.dismiss_picker(window, cx);
                if !selection.is_some_and(|at| self.document.restore_location(at)) {
                    self.tell("Couldn’t select that symbol. Try Find in File.");
                }
                self.focus_surface(window, cx);
            }
            Command::Files(files::Command::JumpTo(_, _, line, column)) => {
                if self.document.jump_to(line, column) {
                    self.dismiss_picker(window, cx);
                    self.focus_surface(window, cx);
                } else if let Some(picker) = &mut self.picker {
                    picker.reject_position();
                    self.field.select_all();
                }
            }
            Command::ProjectEdit(action) => self.project_edit(action, window, cx),
            Command::Worktrees(worktrees::Command::Send) => self.send_in_worktree(window, cx),
            Command::Worktrees(worktrees::Command::RemoveThis) => {
                self.check_removal(None, window, cx)
            }
            Command::Worktrees(worktrees::Command::GetBack) => self.show_way_back(window, cx),
            Command::Worktrees(worktrees::Command::ChangeSetUp(change)) => {
                self.change_set_up(change, window, cx)
            }
            Command::Worktrees(worktrees::Command::ShowSetUp) => self.show_set_up(window, cx),
            Command::Worktrees(worktrees::Command::SetUpAct(act)) => {
                self.set_up_act(act, window, cx)
            }
            Command::Prompt(prompt::Command::MoveDraftTo(target)) => {
                self.move_to_chat(&target, window, cx)
            }
            Command::Prompt(prompt::Command::DropPaths(_)) => unreachable!(),
            Command::Prompt(prompt::Command::AddPicture) => self.choose_pictures(window, cx),
            Command::Prompt(prompt::Command::RemovePicture(digest)) => {
                self.remove_picture(&digest, window, cx)
            }
            Command::Prompt(prompt::Command::PlacePath(path)) => self.place_path(&path, window, cx),
            Command::Worktrees(worktrees::Command::Visit(_))
            | Command::Worktrees(worktrees::Command::ReviewRemoval(_))
            | Command::Turns(turns::Command::SendDecline(..))
            | Command::Worktrees(worktrees::Command::PickBase(_))
            | Command::Changes(changes::Command::ReviewCommit(_))
            | Command::Worktrees(worktrees::Command::ReviewTask(..)) => unreachable!(),
            Command::Changes(changes::Command::IndexFile(target)) => {
                self.review_file((*target).clone(), window, cx)
            }
            Command::Turns(turns::Command::DeclineNote(..))
            | Command::Terminal(terminal::Command::Rename(_))
            | Command::Changes(changes::Command::CommitStaged)
            | Command::Worktrees(worktrees::Command::Switch)
            | Command::Worktrees(worktrees::Command::Remove)
            | Command::Worktrees(worktrees::Command::SetUp)
            | Command::Worktrees(worktrees::Command::Branches(_))
            | Command::Files(files::Command::QuickOpen)
            | Command::Prompt(prompt::Command::MoveDraft)
            | Command::Prompt(prompt::Command::InsertPath)
            | Command::Files(files::Command::GoToLine)
            | Command::Files(files::Command::GoToSymbol)
            | Command::Commands
            | Command::Settings(settings::Command::Open)
            | Command::Shortcuts
            | Command::Prompt(prompt::Command::FollowUps)
            | Command::Chats(chats::Command::RecentProjects)
            | Command::Files(files::Command::New)
            | Command::Files(files::Command::NewFolder)
            | Command::Changes(changes::Command::Lines)
            | Command::Activity(activity::Command::Filter(_)) => self.open_picker(cmd, window, cx),
            Command::Activity(activity::Command::List) => {
                self.toggle_page(page::Page::Activity, window, cx)
            }
            Command::Chats(chats::Command::Pick) => self.pick(false, window, cx),
            Command::Settings(settings::Command::SavePreferences)
            | Command::Settings(settings::Command::ClearPreferences) => self.save_preferences(
                matches!(cmd, Command::Settings(settings::Command::ClearPreferences)),
            ),
            Command::Chats(chats::Command::RememberProject(owner)) => {
                self.remember_project(owner, window, cx)
            }
            Command::Chats(chats::Command::ResumeAll(entries)) => {
                self.resume_all(entries, window, cx)
            }
            Command::Chats(chats::Command::Resume(entry)) => self.resume_project(entry, window, cx),
            Command::Chats(chats::Command::ForgetRecent(entry)) => self.forget_recent(entry),
            Command::Activity(activity::Command::Returned(turn)) => {
                self.open_returned(turn, window, cx)
            }
            Command::Turns(turns::Command::GoOn(turn)) => {
                let free = !self.decision_pending(window);
                let agent = &mut self.project_mut().chat_mut().agent;
                match free.then(|| agent.go_on(turn)) {
                    Some(Ok(true)) => {
                        let waits = agent.asks().is_some();
                        self.tell(if waits {
                            "This question waits for you. After it, this turn works without asking."
                        } else {
                            "This turn works without asking from its next question on."
                        });
                        self.watch_work(window, cx);
                    }
                    Some(Err(_)) => self.fail(
                        "Axio couldn’t read what this turn has asked, so it still waits. Try again.",
                    ),
                    _ => {}
                }
            }
            Command::Settings(settings::Command::KeepPlace) => self.keep_place(window, cx),
            Command::Chats(chats::Command::Reopen) => self.reopen(window, cx),
            Command::Terminal(terminal::Command::Toggle) => self.toggle_terminal(window, cx),
            Command::Terminal(terminal::Command::Taller)
            | Command::Terminal(terminal::Command::Shorter)
                if self.work().panel =>
            {
                let height = window.viewport_size().height;
                let current = self
                    .terminal_height
                    .unwrap_or_else(|| ui::terminal_height(height, false));
                self.work_mut().expanded = false;
                let step = if matches!(cmd, Command::Terminal(terminal::Command::Taller)) {
                    px(54.)
                } else {
                    px(-54.)
                };
                self.terminal_height = Some(ui::clamp_height(height, current + step));
            }
            Command::Terminal(terminal::Command::Reset) => self.terminal_height = None,
            Command::Terminal(terminal::Command::Taller)
            | Command::Terminal(terminal::Command::Shorter) => self.tell(keys::hint(
                "Open the terminal with ⌘J.",
                "Open the terminal with Ctrl+J.",
            )),
            Command::Terminal(terminal::Command::Expand) => {
                self.work_mut().expanded = !self.work().expanded;
                window.focus(&self.terminal_focus, cx);
            }
            Command::Terminal(terminal::Command::Interrupt(_)) => self.send_keys(&[3], window, cx),
            Command::Terminal(terminal::Command::New(..))
            | Command::Terminal(terminal::Command::Restart(_)) => {
                if self.launch_shell(matches!(
                    cmd,
                    Command::Terminal(terminal::Command::Restart(_))
                )) {
                    self.show_terminal(window, cx);
                }
            }
            Command::Turns(turns::Command::Files(action, run)) => {
                self.turn_files(action, run, window, cx)
            }
            Command::Terminal(terminal::Command::Select(id)) => {
                self.select_terminal(id, window, cx)
            }
            Command::Terminal(terminal::Command::Split(id, other)) => {
                self.split_terminal(id, other, window, cx)
            }
            Command::Terminal(terminal::Command::Single(..)) => self.single_terminal(window, cx),
            Command::Terminal(terminal::Command::SetName(id, text)) => {
                self.work_mut().terminals.rename(id, &text);
                self.show_terminal(window, cx);
            }
            Command::Terminal(terminal::Command::Close(id)) => self.close_terminal(id, window, cx),
            Command::Turns(turns::Command::Ask) if self.input == Some(Field::Rename) => {
                self.apply_title(window, cx)
            }
            Command::Turns(turns::Command::Ask) if self.input.is_some() => {
                self.cancel_field(window, cx)
            }
            Command::Turns(turns::Command::Ask) if self.index == 0 => self.pick(false, window, cx),
            Command::Files(files::Command::EditLines(action, target)) => {
                let text = self.document.text();
                match project::lines::plan(&text, &target.path, target.selection, action) {
                    Ok(edit) => {
                        if self.document.edit_lines(target.revision, edit) {
                            self.capture();
                            self.focus_surface(window, cx);
                        } else {
                            self.tell("Finish editing before changing lines.");
                        }
                    }
                    Err(message) => self.tell(message),
                }
            }
            Command::Prompt(prompt::Command::AddSelection) => self.add_selection(window, cx),
            Command::Terminal(terminal::Command::AddOutput(_)) => self.add_output(window, cx),
            Command::Terminal(terminal::Command::OpenOutput(_)) => {
                self.open_output(None, window, cx)
            }
            Command::Terminal(terminal::Command::OpenOutputAt(_, location)) => {
                self.open_output(Some(location), window, cx)
            }
            Command::Changes(changes::Command::AddPatch(target)) => {
                if !self.confirming && !self.work().expanded && self.index != 0 {
                    let block = self.project().patch_context(self.index, &target);
                    self.append_to_draft(block, "Patch added", window, cx);
                }
            }
            Command::Changes(changes::Command::CommentLine(target)) => {
                let block = self.project().comment_context(self.index, &target);
                if self.append_to_draft(block, "Line added", window, cx) {
                    self.tell("Line added to the draft. Type your comment below it.");
                }
            }
            // The key that sends also queues, and says when that goes out.
            Command::Turns(turns::Command::Ask) if self.project().chat().agent.running() => {
                self.act(Command::Prompt(prompt::Command::QueueFollowUp), window, cx);
            }
            Command::Turns(turns::Command::Ask) => self.confirm_agent(window, cx),
            Command::Turns(turns::Command::ReviewAction(id, request, open)) => {
                self.project_mut()
                    .chat_mut()
                    .agent
                    .show_review(id, request, open);
            }
            Command::Turns(turns::Command::DecideAction(id, request, allow)) => {
                self.review_action(id, request, allow, window, cx);
            }
            Command::Turns(turns::Command::AllowInChat(id, request)) => {
                self.allow_command(id, request, window, cx)
            }
            Command::Settings(settings::Command::ApiKey(provider)) => {
                self.api_key(provider, None, window, cx)
            }
            Command::Settings(settings::Command::MissingKey) => self.missing_key(window, cx),
            Command::Settings(settings::Command::SignIn) => self.sign_in(None, window, cx),
            Command::Settings(settings::Command::StopSignIn) => self.stop_sign_in(),
            Command::Turns(turns::Command::ForgetAllowed) => {
                self.project_mut().chat_mut().agent.forget_allowed();
                self.tell("This chat asks before every command again.");
            }
            Command::Turns(turns::Command::Stop) => {
                if let Some(id) = self.project().chat().agent.target() {
                    self.confirm_stop(id, window, cx);
                } else if self.project_mut().chat_mut().pause_queue() {
                    self.tell("Queue paused. Nothing was sent.");
                } else if self.projects.iter().any(|p| p.work.running()) {
                    self.tell("This chat is idle. Open Agent activity to find the running turn.");
                } else {
                    self.tell("No turn is running.");
                }
            }
            Command::Models(models::Command::Open) => self.choose_model(None, window, cx),
            Command::Turns(turns::Command::Access) => self.choose_access(window, cx),
            Command::Turns(turns::Command::WebSearch) => self.choose_web_search(window, cx),
            Command::Models(models::Command::Choose(pick)) => {
                self.choose_for_chat(pick, window, cx)
            }
            Command::Prompt(prompt::Command::QueueFollowUp)
            | Command::Prompt(prompt::Command::NextFollowUp)
            | Command::Prompt(prompt::Command::SendQueued)
                if self.index == 0 =>
            {
                self.tell("Open a project first.")
            }
            Command::Prompt(prompt::Command::SendQueued) => self.resume_queue(window, cx),
            Command::Prompt(prompt::Command::RemoveFollowUp(item)) => {
                self.confirm_removal(item, window, cx)
            }
            Command::Prompt(prompt::Command::MakeNext(item)) => {
                if self.project_mut().chat_mut().make_next(&item) {
                    self.tell_queue("Moved to the front of this queue. Nothing sent.");
                }
            }
            Command::Prompt(prompt::Command::QueueFollowUp) if self.still_loading() => {}
            Command::Prompt(prompt::Command::QueueFollowUp)
            | Command::Prompt(prompt::Command::NextFollowUp)
            | Command::Prompt(prompt::Command::LoadFollowUp(_)) => {
                let queue = matches!(cmd, Command::Prompt(prompt::Command::QueueFollowUp));
                let project = self.project_mut();
                let result = match cmd {
                    Command::Prompt(prompt::Command::LoadFollowUp(item)) => {
                        project.load_follow_up(Some(&item))
                    }
                    Command::Prompt(prompt::Command::QueueFollowUp) => project.chat_mut().queue(),
                    _ => project.load_follow_up(None),
                };
                match result {
                    Err(reason) => self.tell(reason),
                    Ok(()) => {
                        self.editor.forget(&format!(
                            "chat {} {}",
                            self.index,
                            self.project().selected
                        ));
                        self.display_chat(window, cx);
                        if queue {
                            self.tell_queued(window, cx);
                        } else {
                            self.tell_queue("Follow-up loaded for review.");
                        }
                    }
                }
            }
            Command::Prompt(prompt::Command::ReusePrompt(run, true)) => {
                match self.project_mut().chat_mut().queue_for_retry(run) {
                    Err(reason) => self.tell(reason),
                    Ok(()) => {
                        self.editor.forget(&format!(
                            "chat {} {}",
                            self.index,
                            self.project().selected
                        ));
                        self.display_chat(window, cx);
                        self.tell_queue(if self.project().queues.is_some() {
                            "Draft queued. Previous prompt ready for review. Nothing sent."
                        } else {
                            "Draft queued in this window only. Previous prompt ready. Nothing sent."
                        });
                    }
                }
            }
            Command::Prompt(prompt::Command::ReusePrompt(run, false)) => {
                if let Some(answer) = self.project().chat().retry_target(run)
                    && !self.project().chat().has_draft()
                {
                    let (missing, pictures) = (
                        answer.pictures.len() < answer.shown.len(),
                        answer.pictures.clone(),
                    );
                    self.focus_editor(window, cx);
                    if self
                        .editor
                        .insert(self.editor.draft_stamp(), &answer.prompt)
                    {
                        self.capture_prompt();
                        self.project_mut().chat_mut().pictures.put(pictures);
                        if missing {
                            self.tell(
                                "Axio no longer has the pictures of this prompt. Add them again.",
                            );
                        }
                    } else {
                        self.tell("Focus the empty prompt and try again.");
                    }
                } else {
                    self.tell("The draft or turn changed. Nothing replaced.");
                }
            }
            Command::Chats(chats::Command::Manage) => self.manage = !self.manage,
            Command::Chats(chats::Command::Search) => self.show_field(Field::Search, window, cx),
            Command::Chats(chats::Command::Rename) => self.show_field(Field::Rename, window, cx),
            Command::Chats(chats::Command::ApplyTitle) => self.apply_title(window, cx),
            Command::CancelField => self.cancel_field(window, cx),
            Command::Changes(changes::Command::PullRequest(action)) => {
                self.pull_request(action, window, cx)
            }
            Command::Chats(chats::Command::Pin) => {
                self.project_mut().chat_mut().pinned = !self.project().chat().pinned;
                self.remember_current(self.project().selected);
            }
            Command::Chats(chats::Command::Archive)
                if !self.project().chat().follow_ups.is_empty() =>
            {
                self.tell("Finish queued follow-ups before archiving this chat.")
            }
            Command::Chats(chats::Command::Archive) => {
                let archived = self.project().selected;
                self.project_mut().archive_chat();
                if self.project().work.chats[archived].archived {
                    self.remember_current(archived);
                    self.show_next_chat(window, cx);
                }
                self.switch_to_chat(window, cx);
            }
            Command::Chats(chats::Command::Delete) => self.confirm_delete_chat(window, cx),
            Command::Chats(chats::Command::Archived) => self.archived = !self.archived,
            Command::Chats(chats::Command::Show(i, n))
                if self.projects[i].work.chats[n].deleted =>
            {
                self.tell("That chat was deleted.");
            }
            Command::Chats(chats::Command::Show(i, n)) => {
                let switched = self.index != i;
                self.index = i;
                let restoring = self.project().work.chats[n].archived;
                self.project_mut().choose_chat(n);
                if restoring {
                    self.remember_current(n);
                }
                if switched {
                    self.display(window, cx);
                }
                self.switch_to_chat(window, cx);
                if let Some(query) = search {
                    self.open_match(query, window, cx);
                    self.end_message_search();
                }
            }
            Command::Chats(chats::Command::New) if self.index == 0 => self.pick(false, window, cx),
            Command::Chats(chats::Command::New) | Command::Chats(chats::Command::NewHere) => {
                let from = self.index;
                let here = matches!(cmd, Command::Chats(chats::Command::NewHere));
                self.index = group::start_chat(&mut self.projects, from, here);
                if self.index != from {
                    self.display(window, cx);
                }
                self.switch_to_chat(window, cx);
            }
            Command::Chats(chats::Command::LoadSaved) => {
                for i in self.folders_here() {
                    self.load_saved(i, None, None, None, window, cx);
                }
            }
            Command::Chats(chats::Command::SavedPage(owner, direction)) => {
                if self.folders_here().contains(&owner) {
                    self.load_saved(owner, None, search, Some(direction), window, cx);
                }
            }
            Command::Chats(chats::Command::SearchSaved) => {
                if let Some(query) = search {
                    for i in self.folders_here() {
                        self.load_saved(i, None, Some(query.clone()), None, window, cx);
                    }
                }
            }
            Command::Chats(chats::Command::SearchMessages) => {
                if let Some(query) = search {
                    self.search_messages(query, window, cx);
                }
            }
            Command::Chats(chats::Command::Restore(index, id)) => {
                if index != self.index {
                    self.act(Command::Chats(chats::Command::Project(index)), window, cx);
                }
                if index == self.index {
                    self.load_saved(index, Some(id), search, None, window, cx);
                }
                self.end_message_search();
            }
            Command::Files(files::Command::Toggle) | Command::Changes(changes::Command::Toggle)
                if self.index == 0 =>
            {
                self.pick(false, window, cx)
            }
            Command::Files(files::Command::Toggle) | Command::Changes(changes::Command::Toggle) => {
                let dock = if matches!(cmd, Command::Files(files::Command::Toggle)) {
                    Dock::Files
                } else {
                    Dock::Changes
                };
                let p = self.project_mut();
                p.work.expanded = false;
                p.dock = if p.dock == Some(dock) {
                    None
                } else {
                    Some(dock)
                };
                if p.dock == Some(Dock::Changes) {
                    if p.snapshot.is_none() {
                        self.compare(window, cx);
                    } else if !p.inspecting {
                        // Files can change while nobody looks. A comparison
                        // that still runs has only just started.
                        p.stale = true;
                        self.refresh_changes(window, cx);
                    }
                }
                if self.project().dock == Some(Dock::Files) {
                    window.focus(&self.file_browser.focus, cx);
                } else {
                    self.focus_editor(window, cx);
                }
            }
            Command::Changes(changes::Command::Open(owner, at)) => {
                if self.index == owner {
                    match self.project_mut().open_change(&at) {
                        Ok(line) => {
                            self.display(window, cx);
                            if !self.document.jump_to(line, 1) {
                                self.tell("The line is outside the editor.");
                            }
                        }
                        Err(e) => self.fail(e.to_string()),
                    }
                }
            }
            Command::Changes(changes::Command::CompareScope(scope)) => {
                if self.index != 0 && !self.project().comparing {
                    let p = self.project_mut();
                    p.work.expanded = false;
                    p.dock = Some(Dock::Changes);
                    p.change_scope = scope;
                    p.reference = None;
                    self.compare(window, cx);
                    self.focus_editor(window, cx);
                } else if self.project().comparing {
                    self.tell("Finish the current comparison first.");
                }
            }
            Command::Changes(changes::Command::Compare) => self.compare(window, cx),
            Command::Changes(changes::Command::ReviewDraft(path)) => {
                reload = self.project_mut().review_draft(&path)
            }
            Command::Changes(changes::Command::Patch(i)) => {
                self.project_mut().open_row(i);
                // A patch that was being read can have held a newer list back.
                self.refresh_changes(window, cx);
            }
            Command::Changes(changes::Command::PatchPage(target)) => {
                let owner = self.index;
                if self.project_mut().turn_page(owner, &target) {
                    self.project().show_patch();
                } else {
                    self.tell("The comparison changed. Check the file again.");
                }
            }
            Command::Files(files::Command::Editor) => {
                self.project_mut().dock = Some(Dock::Editor);
                reload = true;
            }
            Command::HideDock => {
                self.project_mut().dock = None;
                self.focus_editor(window, cx);
            }
            Command::Chats(chats::Command::CopyAnswer(i)) => {
                if let Some(a) = self.project().chat().agent.history.get(i) {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(a.text.clone()));
                    self.tell("Reply copied");
                }
            }
            Command::Terminal(terminal::Command::Doctor) => self.check_setup(window, cx),
            Command::Dismiss => {
                self.notice = Notice::default();
                self.focus_surface(window, cx);
            }
            Command::Chats(chats::Command::CopySession) => {
                if let Some(id) = &self.project().chat().agent.session {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(id.clone()));
                    self.tell("Session ID copied");
                }
            }
            Command::Sample => {
                if let Some(root) = self.sample.clone()
                    && self.open(&root, window, cx)
                {
                    match self.project_mut().select("guide.json") {
                        Err(e) => self.fail(e.to_string()),
                        Ok(()) => self.project_mut().dock = Some(Dock::Editor),
                    }
                    reload = true;
                }
            }
            Command::Chats(chats::Command::Project(i)) => {
                let home = group::home(&self.projects, i);
                let p = &mut self.projects[home];
                if self.index == i && i != 0 {
                    p.collapsed = !p.collapsed;
                } else {
                    p.collapsed = false;
                    self.index = i;
                    reload = true
                }
            }
            Command::Files(files::Command::LocationBack)
            | Command::Files(files::Command::LocationForward) => {
                match self.project_mut().navigate(matches!(
                    cmd,
                    Command::Files(files::Command::LocationForward)
                )) {
                    Ok(Some(at)) => {
                        self.display(window, cx);
                        if !self.document.restore_location(at) {
                            self.tell("This editor position is unavailable.");
                        }
                    }
                    Ok(None) => self.tell("No more editor locations."),
                    Err(e) => self.tell(e),
                }
            }
            Command::Files(files::Command::Reopen) => match self.project_mut().reopen_file() {
                Ok((selection, skipped)) => {
                    self.display(window, cx);
                    if let Some(at) = selection {
                        self.document.restore_location(at);
                    }
                    if skipped > 0 {
                        self.tell(format!(
                            "Skipped {skipped} unavailable. Try again when the files return."
                        ));
                    }
                }
                Err(message) => self.tell(message),
            },
            Command::Files(files::Command::Previous) | Command::Files(files::Command::Next) => {
                let file = self
                    .project()
                    .adjacent(matches!(cmd, Command::Files(files::Command::Next)));
                if let Some(name) = file {
                    self.act(
                        Command::Files(files::Command::Open(name.to_owned())),
                        window,
                        cx,
                    );
                } else {
                    self.tell(keys::hint(
                        "Open a file with ⌘P.",
                        "Open a file with Ctrl+P.",
                    ));
                }
            }
            Command::Files(files::Command::ResolveUnavailable(owner, file)) => {
                if owner == self.index
                    && self.project().active.as_ref() == Some(&file)
                    && self
                        .project()
                        .current()
                        .is_some_and(|b| b.conflict == Some(project::Conflict::Unavailable))
                {
                    self.resolve_file(window, cx);
                }
            }
            Command::Files(files::Command::Close) if self.project().editing() => {
                let key = self.file_key();
                match self.project_mut().close_file() {
                    Ok(()) => {
                        self.document.forget(&key);
                        reload = true;
                    }
                    Err(_)
                        if self.project().current().is_some_and(|b| {
                            b.dirty() || b.conflict == Some(project::Conflict::Unavailable)
                        }) =>
                    {
                        self.resolve_file(window, cx);
                    }
                    Err(e) => self.fail(e.to_string()),
                }
            }
            Command::Files(files::Command::Close) => self.tell("No file in the editor."),
            Command::Files(files::Command::Open(name))
            | Command::Files(files::Command::OpenAt(name, _, _)) => {
                match self.project_mut().select(&name) {
                    Ok(()) => {
                        self.work_mut().expanded = false;
                        self.project_mut().dock = Some(Dock::Editor);
                        self.project_mut().review = false;
                        if let Some((line, column)) = position {
                            self.display(window, cx);
                            if !self.document.jump_to(line, column) {
                                self.tell(format!("No position at line {line}, column {column}."));
                            }
                        } else {
                            reload = true
                        }
                    }
                    Err(e) => self.fail(e.to_string()),
                }
            }
            Command::Files(files::Command::Folder(dir)) => {
                let p = self.project_mut();
                if let Err(e) = p.files.toggle(&p.root, &dir) {
                    self.fail(e.to_string())
                } else {
                    p.file_scan = None;
                }
            }
            Command::Files(files::Command::Reload) => {
                if self.project().editing() {
                    self.confirm_reload(window, cx)
                }
            }
            Command::Refresh => self.refresh_files(false, window, cx),
            Command::Prompt(prompt::Command::Draft) => {
                self.work_mut().expanded = false;
                if self.compact(window) {
                    self.project_mut().dock = None;
                }
                self.focus_editor(window, cx);
            }
            Command::Files(files::Command::Focus) if self.index == 0 => {
                self.pick(false, window, cx)
            }
            Command::Files(files::Command::Focus)
                if self.project().editing() && !self.work().expanded =>
            {
                self.focus_region(keys::Region::Dock, window, cx);
            }
            Command::Files(files::Command::Focus) => {
                self.work_mut().expanded = false;
                if self.project().active.is_some() {
                    self.project_mut().dock = Some(Dock::Editor);
                    reload = true;
                } else {
                    self.project_mut().dock = Some(Dock::Files);
                    window.focus(&self.file_browser.focus, cx);
                }
            }
            // Inside the conversation Tab walks its links before moving on.
            Command::Step(forward)
                if self.transcript.focused(window, cx) && self.transcript.step(forward) => {}
            Command::Step(forward) => {
                if forward {
                    window.focus_next(cx)
                } else {
                    window.focus_prev(cx)
                }
                if self.transcript.focused(window, cx) {
                    self.transcript.enter(forward);
                }
            }
            Command::Region(forward) => {
                let shown = self.regions(window);
                let current = self.region(window, cx);
                if let Some(next) = keys::next_region(current, &shown, forward) {
                    self.focus_region(next, window, cx);
                }
            }
            Command::Files(files::Command::CombineEdits(owner, name)) => {
                if self.index != owner
                    || !self.project().editing()
                    || self.project().review
                    || self.project().active.as_ref() != Some(&name)
                {
                    return;
                }
                if self.project_mut().check_disk() {
                    self.tell("The file changed again. Check the latest version first.");
                    cx.notify();
                    return;
                }
                let Some(buf) = self.project().current() else {
                    return;
                };
                let Some(project::Conflict::Changed(disk)) = &buf.conflict else {
                    return;
                };
                if buf.recovered_base.is_some() {
                    return;
                }
                let Some(at) = self.document.location() else {
                    self.tell("Finish editing, then try again.");
                    cx.notify();
                    return;
                };
                let Some((text, selection)) =
                    project::combine_at(&buf.original, &buf.text, disk, at)
                else {
                    self.fail("Could not safely separate these edits. Review or save a copy.");
                    cx.notify();
                    return;
                };
                if self.document.combine(&text, &buf.original, disk, selection) {
                    let disk = disk.clone();
                    let buf = self.project_mut().buffers.get_mut(&name).unwrap();
                    buf.original = disk;
                    buf.text = text;
                    buf.keep_history = false;
                    buf.conflict = None;
                    self.tell("Combined in the editor. Review before saving.");
                } else {
                    self.fail("Finish editing, then try again.");
                }
            }
            Command::Files(files::Command::Review) => {
                if self.project().active.is_some() {
                    self.project_mut().check_disk();
                    self.project_mut().review = !self.project().review;
                    self.project_mut().dock = Some(Dock::Editor);
                    self.work_mut().expanded = false;
                    reload = true
                }
            }
            Command::Activity(activity::Command::ToggleAttention) => self.quiet = !self.quiet,
            Command::Activity(activity::Command::Notify(kind)) => {
                self.press_notifications(kind, window, cx)
            }
            Command::Activity(activity::Command::ChooseNotifications) => {
                self.choose_notifications(window, cx)
            }
            #[cfg(unix)]
            Command::Terminal(terminal::Command::ToggleStartup) => {
                self.bare_shell = !self.bare_shell;
                self.tell(if self.bare_shell {
                    "New terminals will skip your shell startup files."
                } else {
                    "New terminals will load your shell startup files."
                });
            }
            Command::Files(files::Command::ToggleWrap) => {
                self.unwrapped = !self.unwrapped;
                if self.project().editing() && !self.project().review {
                    self.document.wrap(!self.unwrapped);
                }
                self.tell(if self.unwrapped {
                    "Line wrapping off"
                } else {
                    "Line wrapping on"
                });
            }
            Command::Files(files::Command::CloseOtherSaved) => {
                let closed = self.project_mut().close_other_saved();
                for name in &closed {
                    self.document.forget(&format!("file {} {name}", self.index));
                }
                self.tell(format!("Closed {} saved tabs", closed.len()));
            }
            Command::Files(files::Command::SaveAll) => {
                let result = self.project_mut().save_all();
                self.sync_saved_file();
                self.project_mut().stale |= work::outdates(work::Activity::Saved);
                match result {
                    Ok(0) => self.tell("All files are up to date"),
                    Ok(n) => {
                        reload = self.project().review;
                        self.project_mut().review = false;
                        self.tell(format!("Saved {n} file{}", if n == 1 { "" } else { "s" }));
                    }
                    Err(e) => self.fail(e.to_string()),
                }
            }
            Command::Files(files::Command::Save) if self.project().saves_file() => {
                match self.project_mut().save() {
                    Ok(()) => {
                        self.sync_saved_file();
                        let p = self.project();
                        reload = p.review && p.editing();
                        if p.editing() {
                            self.tell("Saved to disk");
                        } else {
                            // The file is out of sight, so say which one it was.
                            self.tell(format!("Saved {}", p.active.as_deref().unwrap()));
                        }
                        self.project_mut().stale |= work::outdates(work::Activity::Saved);
                        self.project_mut().review = false
                    }
                    Err(e) => self.fail(e.to_string()),
                }
            }
            Command::Chats(chats::Command::ChatOrganization) => {
                self.manage_organization(window, cx)
            }
            Command::Chats(chats::Command::CloseProject) => self.close_project(window, cx),
            Command::Prompt(prompt::Command::FollowUpRecovery) => self.manage_queues(window, cx),
            Command::Prompt(prompt::Command::DraftRecovery)
            | Command::Chats(chats::Command::RemoveProject) => self.manage_drafts(
                matches!(cmd, Command::Chats(chats::Command::RemoveProject)),
                window,
                cx,
            ),
            Command::Files(files::Command::CopyTo)
            | Command::Files(files::Command::Save)
            | Command::Prompt(prompt::Command::SaveDraft) => self.copy_to(cmd, window, cx),
            Command::Prompt(prompt::Command::Recover)
            | Command::Prompt(prompt::Command::RecoverDraft) => self.recover_copy(
                matches!(cmd, Command::Prompt(prompt::Command::Recover)),
                window,
                cx,
            ),
            Command::Activity(activity::Command::NextReview) => {
                self.next_activity(picker::Filter::Review, window, cx)
            }
            Command::Activity(activity::Command::NextUnread) => {
                self.next_activity(picker::Filter::Unread, window, cx)
            }
            Command::LargerText | Command::SmallerText | Command::DefaultText => {
                let size = if matches!(cmd, Command::DefaultText) {
                    theme::TextSize::default()
                } else {
                    self.text_size.step(matches!(cmd, Command::LargerText))
                };
                self.set_text_size(size);
                self.refresh_settings();
                self.capture_layout();
                #[cfg(axio_appkit)]
                transcript::announce(&format!("Text size {} percent", size.percent()));
                window.refresh();
            }
            Command::ResetLayout => {
                self.apply_panes(drafts::Panes::default());
                self.work_mut().expanded = false;
                self.tell("Restored the default layout and text size.");
            }
            Command::Sidebar => self.sidebar = !self.sidebar,
            Command::Narrower | Command::Wider => {
                self.sidebar = true;
                let viewport = window.viewport_size().width;
                let width = ui::sidebar_width(self.sidebar_width, viewport);
                let adjustment = if matches!(cmd, Command::Wider) {
                    px(24.)
                } else {
                    px(-24.)
                };
                self.sidebar_width = ui::sidebar_width(width + adjustment, viewport);
            }
            Command::Chats(chats::Command::Reveal) => {
                if self.index != 0 {
                    cx.reveal_path(&self.project().root)
                }
            }
            Command::Close => {
                let terminal = self.work().panel;
                let focused = self.terminal_focus.is_focused(window) || self.work().expanded;
                match keys::closes(focused, self.project().dock.is_some(), terminal) {
                    keys::Closes::Terminal => self.toggle_terminal(window, cx),
                    keys::Closes::Dock => {
                        self.project_mut().dock = None;
                        self.focus_surface(window, cx);
                    }
                    keys::Closes::Window => {
                        if self.may_close(window, cx) {
                            window.remove_window();
                            return;
                        }
                    }
                }
            }
            Command::CloseWindow => {
                if self.may_close(window, cx) {
                    window.remove_window();
                    return;
                }
            }
        }
        if keep_settings {
            self.refresh_settings();
        }
        if previous_files != Some(self.index) && self.project().dock == Some(Dock::Files) {
            self.file_browser.clear_hover();
            self.refresh_files(reveal, window, cx);
        }
        if reload {
            self.display(window, cx)
        }
        // Blur is delivered at draw time. Two commands can leave and return
        // to the shell before GPUI draws the next frame.
        if previous_project != self.index
            || (was_terminal && !self.terminal_focus.is_focused(window))
        {
            self.end_composition();
        }
        let switched = previous_project != self.index;
        if self.project().editing() && (switched || (reveal_editor && reload))
            || switched && self.project().dock == Some(Dock::Changes)
        {
            self.refresh_visible(window, cx);
        }
        if let Some(from) = from
            && self.project().editing()
            && !self.project().review
            && let Some(to) = self.document.location()
        {
            self.project_mut().jumped(from, to);
        }
        window.set_window_edited(self.projects.iter().any(Project::dirty));
        cx.notify()
    }
}

fn main() -> std::process::ExitCode {
    use std::{cell::Cell, process::ExitCode, rc::Rc};
    #[cfg(unix)]
    shell::start();
    let result = Rc::new(Cell::new(ExitCode::FAILURE));
    let startup = result.clone();
    let trial = ask::trial(std::env::args_os());
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            // First, as the click that started Axio comes right after this.
            notify::launch(cx);
            cx.bind_keys(keys::bindings());
            question::follow_keys(cx);
            ask::draw_questions(cx);
            cx.set_menus([
                Menu::new("Axio").items([
                    MenuItem::action("Settings…", Settings),
                    MenuItem::separator(),
                    MenuItem::action("Quit Axio", Quit),
                ]),
                Menu::new("File").items([
                    MenuItem::action("Open Project…", Open),
                    MenuItem::action("New File…", NewFile),
                    MenuItem::action("New Folder…", NewFolder),
                    MenuItem::action("Rename or Move File…", MoveFile),
                    MenuItem::action("Delete File…", DeleteFile),
                    MenuItem::action("Quick Open…", QuickOpen),
                    MenuItem::action("Switch Worktree…", SwitchWorktree),
                    MenuItem::action("Find in Project…", search::ProjectSearch),
                    MenuItem::action("Next Project Result", search::NextResult),
                    MenuItem::action("Previous Project Result", search::PreviousResult),
                    MenuItem::action("New Chat", StartChat),
                    MenuItem::action("Find Chat", FindChat),
                    MenuItem::action("Focus Chat", FocusChat),
                    MenuItem::action("Jump to Latest Reply", JumpLatest),
                    MenuItem::action("Focus File", FocusFile),
                    MenuItem::separator(),
                    MenuItem::action("Save", Save),
                    MenuItem::action("Save All Files", SaveAll),
                    MenuItem::action("Close Other Saved Tabs", CloseOtherSaved),
                    MenuItem::action("Save Copy…", CopyTo),
                    MenuItem::action("Save Draft Copy…", SaveDraft),
                    MenuItem::action("Recover Draft…", RecoverDraft),
                    MenuItem::action("Recover File Edits…", Recover),
                    MenuItem::action("Draft Recovery…", DraftRecovery),
                    MenuItem::action("Close Project…", CloseProject),
                    MenuItem::action("Remove Project…", RemoveProject),
                    MenuItem::action("Reload from Disk…", Reload),
                    MenuItem::separator(),
                    MenuItem::action("Go to Line and Column…", GoToLine),
                    MenuItem::action("Go to Symbol…", GoToSymbol),
                    MenuItem::action("Go Back in Editor", LocationBack),
                    MenuItem::action("Go Forward in Editor", LocationForward),
                    MenuItem::action("Next File", NextFile),
                    MenuItem::action("Previous File", PreviousFile),
                    MenuItem::action("Close File", CloseFile),
                    MenuItem::action("Reopen Closed File", ReopenFile),
                    MenuItem::separator(),
                    MenuItem::action("Close Pane", Close),
                    MenuItem::action("Close Window", CloseWindow),
                ]),
                Menu::new("Edit").items([
                    MenuItem::os_action("Undo", Undo, OsAction::Undo),
                    MenuItem::os_action("Redo", Redo, OsAction::Redo),
                    MenuItem::separator(),
                    MenuItem::os_action("Cut", Cut, OsAction::Cut),
                    MenuItem::os_action("Copy", Copy, OsAction::Copy),
                    MenuItem::os_action("Paste", Paste, OsAction::Paste),
                    MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
                    MenuItem::separator(),
                    MenuItem::action("Find…", find::ShowFind),
                    MenuItem::action("Use Selection for Find", find::FindSelection),
                    MenuItem::action("Find and Replace…", find::ShowReplace),
                    MenuItem::action("Find Next", find::FindNext),
                    MenuItem::action("Find Previous", find::FindPrevious),
                ]),
                Menu::new("Agent").items([
                    MenuItem::action("Activity…", ActivityList),
                    MenuItem::action("Next Chat That Needs You", NextReview),
                    MenuItem::action("Next Unread Reply", NextUnread),
                    MenuItem::action("Send Prompt…", AskAgent),
                    #[cfg(feature = "voice-local")]
                    MenuItem::action("Ask on This Device", DemoStatus),
                    MenuItem::action("Stop Turn…", StopAgent),
                ]),
                Menu::new("View").items([
                    MenuItem::action("Commands…", Commands),
                    MenuItem::separator(),
                    MenuItem::action("Toggle Files", ShowFiles),
                    MenuItem::action("Toggle Changes", ShowChanges),
                    MenuItem::action("Toggle Terminal", ShowTerminal),
                    MenuItem::action("Increase Terminal Height", TallerTerminal),
                    MenuItem::action("Decrease Terminal Height", ShorterTerminal),
                    MenuItem::action("Reset Terminal Height", ResetTerminal),
                    MenuItem::action("Toggle Sidebar", Sidebar),
                    MenuItem::action("Larger Text", LargerText),
                    MenuItem::action("Smaller Text", SmallerText),
                    MenuItem::action("Actual Size", DefaultText),
                    MenuItem::action("Narrow Sidebar", Narrower),
                    MenuItem::action("Widen Sidebar", Wider),
                    MenuItem::action("Review Edits", Review),
                    MenuItem::separator(),
                    MenuItem::action("Next Region", NextRegion),
                    MenuItem::action("Previous Region", PreviousRegion),
                ]),
                Menu::new("Help").items([MenuItem::action("Keyboard Shortcuts…", Shortcuts)]),
            ]);
            let bounds = Bounds::centered(None, size(px(1180.), px(774.)), cx);
            let window = cx.open_window(
                WindowOptions {
                    show: !trial,
                    focus: !trial,
                    #[cfg(target_os = "macos")]
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("Axio".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(18.), px(18.))),
                    }),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(730.), px(470.))),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| Axio::new(window, cx)),
            );
            cx.spawn(async move |cx| match window.await {
                Ok(window) => {
                    if first_window::asked(std::env::args_os()) {
                        let _ = window.update(cx, |_, window, _| first_window::report(window));
                    }
                    #[cfg(feature = "navigation-trial")]
                    if trial && !runner::run(window, bounds.size, cx).await {
                        return;
                    }
                    startup.set(ExitCode::SUCCESS);
                }
                Err(error) => {
                    eprintln!("Could not open the Axio window. {error:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            // macOS brings an app forward that someone opens, and leaves one
            // behind that was started in the background. Any other start, as
            // from a terminal, has to ask for the front.
            if !trial && !opened_by_macos() {
                cx.activate(true);
            }
        });
    result.get()
}

// The first process of macOS starts what someone opens.
#[cfg(target_os = "macos")]
fn opened_by_macos() -> bool {
    std::os::unix::process::parent_id() == 1
}

#[cfg(not(target_os = "macos"))]
fn opened_by_macos() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::Notice;

    #[test]
    fn a_later_status_can_be_read_without_losing_an_undismissed_error() {
        let mut notice = Notice::default();
        notice.failure("Could not reload.".into());
        notice.confirm("Copy saved".into());
        assert_eq!(notice.problem.as_deref(), Some("Could not reload."));
        assert_eq!(notice.text, "Copy saved");
        notice.settle();
        assert!(notice.text.is_empty());
        assert_eq!(notice.problem.as_deref(), Some("Could not reload."));
    }

    #[test]
    fn errors_stay_until_dismissed_and_confirmations_clear_themselves() {
        let mut error = Notice::default();
        error.failure("Could not reload.".into());
        error.settle();
        assert_eq!(error.problem.as_deref(), Some("Could not reload."));
        let mut confirmation = Notice {
            text: "Reply copied".into(),
            ..Default::default()
        };
        confirmation.settle();
        assert!(confirmation.text.is_empty());
    }
}

#[cfg(test)]
mod platform_test;

#[cfg(all(feature = "voice-local", not(axio_apple_voice)))]
mod local;

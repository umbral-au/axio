mod agent;
mod api_key;
mod ask;
mod attention;
mod changes;
mod choice;
mod closing;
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
mod notify;
mod page;
mod picker;
mod pictures;
mod places;
mod project;
mod question;
mod recovery;
mod saved;
#[cfg(unix)]
mod shell;
mod sign_in;
#[cfg(feature = "voice-local")]
mod speech;
mod speech_model;
mod state;
mod symbols;
mod syntax;
#[cfg(any(test, feature = "window-trial"))]
#[path = "../tests/tables/mod.rs"]
mod tables;
mod terminal;
mod theme;
mod transcript;
mod turn_files;
mod ui;
mod voice;
mod work;
mod workspace;
mod writing;

use axio_files::disk;
use dictation::Ended;
use editor::Editor;
use gpui::{
    App, Bounds, Context, Focusable, KeyBinding, Menu, MenuItem, OsAction, PathPromptOptions,
    PromptButton, PromptLevel, QuitMode, Window, WindowBounds, WindowOptions, actions, point,
    prelude::*, px, size,
};
use project::{Dock, Project};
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
        ProjectSearch,
        PreviewProjectReplace,
        ApplyProjectReplace,
        NextResult,
        PreviousResult,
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
        ShowFind,
        MatchCase,
        WholeWord,
        FindSelection,
        MoveLinesUp,
        MoveLinesDown,
        DuplicateLines,
        ToggleLineComment,
        ShowReplace,
        ReplaceOne,
        FindNext,
        FindPrevious,
        CloseFind,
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
    SavePreferences,
    ClearPreferences,
    RememberProject(usize),
    Resume(drafts::recent::Entry),
    ResumeAll(Vec<drafts::recent::Entry>),
    ForgetRecent(drafts::recent::Entry),
    KeepPlace,
    Reopen,
    Latest,
    QuickOpen,
    InsertPath,
    PlacePath(String),
    DropPaths(Vec<PathBuf>),
    AddPicture,
    RemovePicture(String),
    ProjectSearch,
    NextResult,
    PreviousResult,
    OpenHit(picker::search::Hit),
    ProjectEdit(picker::search::replace::Action),
    Commands,
    Settings,
    Shortcuts,
    RecentProjects,
    SwitchWorktree,
    VisitWorktree(std::sync::Arc<picker::worktrees::Destination>),
    RemoveWorktree,
    ReviewRemoval(std::sync::Arc<picker::worktrees::Destination>),
    RemoveThisWorktree,
    GetWorktreeBack,
    SetUpWorktrees,
    ChangeSetUp(picker::setup::Change),
    ShowSetUp,
    SetUpAct(picker::setup::Act),
    Branches(picker::branches::Purpose),
    PickBase(std::sync::Arc<picker::branches::Choice>),
    IndexFile(std::sync::Arc<changes::review::IndexTarget>),
    CommitStaged,
    ReviewCommit(String),
    ReviewTask(std::sync::Arc<picker::branches::Choice>, String),
    NewFile,
    CreateFile(usize, String),
    NewFolder,
    CreateFolder(usize, String),
    MoveFile,
    MoveRow(String),
    MoveTo(usize, project::Target, String),
    DeleteFile,
    DeleteRow(String),
    NextReview,
    NextUnread,
    LargerText,
    SmallerText,
    DefaultText,
    ResetLayout,
    Voice(voice::Input),
    // Copy the words that could not be inserted, or let them go.
    KeptWords(bool),
    AllowMicrophone(dictate::Access),
    SpeechModel,
    // Start downloading the speech model, or stop.
    FetchModel(bool),
    ToggleDictationKey,
    ToggleDictationStyle,
    NextSpelling,
    DictationWords,
    AddWord(dictation::text::Entry),
    EditWord(dictation::text::Entry),
    RemoveWord(dictation::text::Entry),
    #[cfg(feature = "voice-local")]
    VoiceSetup,
    #[cfg(feature = "voice-local")]
    ToggleVoice,
    #[cfg(feature = "voice-local")]
    ToggleInterruption,
    #[cfg(feature = "voice-local")]
    ToggleShortReplies,
    #[cfg(feature = "voice-local")]
    ToggleReplies,
    #[cfg(feature = "voice-local")]
    StartConversation,
    #[cfg(feature = "voice-local")]
    SpeakNow,
    FindOutput,
    SelectOutput,
    ShowReplace,
    ReplaceOne,
    ReplaceAll,
    ShowFind,
    MatchCase,
    WholeWord,
    FindSelection,
    EditLines(project::lines::Action, project::lines::Target),
    FindNext,
    FindPrevious,
    CloseFind,
    Pick,
    Terminal,
    TallerTerminal,
    ShorterTerminal,
    ResetTerminal,
    Expand,
    NewTerminal(usize, Option<u64>),
    TurnFiles(turn_files::Action, u64),
    SelectTerminal(u64),
    SplitTerminal(u64, Option<u64>),
    SingleTerminal(u64, u64),
    RenameTerminal(u64),
    SetTerminalName(u64, String),
    CloseTerminal(u64),
    Interrupt(u64),
    Restart(u64),
    Ask,
    AddSelection,
    AddOutput(work::OutputTarget),
    OpenOutput(work::OutputTarget),
    OpenOutputAt(work::OutputTarget, String),
    AddPatch(changes::PatchTarget),
    CommentLine(changes::CommentTarget),
    ReviewAction(u64, u64, bool),
    DecideAction(u64, u64, bool),
    AllowInChat(u64, u64),
    ForgetAllowed,
    ApiKey(api_key::Provider),
    MissingKey,
    SignIn,
    StopSignIn,
    DeclineNote(u64, u64),
    SendDecline(u64, u64),
    Stop,
    Model,
    Access,
    WebSearch,
    Choose(choice::Pick),
    NewChat,
    // In the folder on screen, not in the project's main one.
    NewChatHere,
    Chat(usize, usize),
    Returned(u64),
    GoOn(u64),
    Pin,
    ChatOrganization,
    Archive,
    DeleteChat,
    Archived,
    Rename,
    ApplyTitle,
    Search,
    CancelField,
    PullRequest(changes::pull_request::Action),
    LoadSaved,
    SearchSaved,
    SearchMessages,
    SavedPage(usize, saved::Direction),
    Restore(usize, String),
    RefreshChat,
    Files,
    Changes,
    Compare,
    CompareScope(changes::Scope),
    ChangedLines,
    OpenChange(usize, changes::Location),
    Patch(usize),
    PatchPage(changes::PageTarget),
    ReviewDraft(String),
    HideDock,
    Editor,
    Manage,

    CopyAnswer(usize),
    ReusePrompt(u64, bool),
    QueueFollowUp,
    NextFollowUp,
    SendQueued,
    FollowUps,
    MoveDraft,
    SendInWorktree,
    MoveDraftTo(std::sync::Arc<picker::DraftTarget>),
    LoadFollowUp(project::Queued),
    MakeNext(project::Queued),
    RemoveFollowUp(project::Queued),
    FollowUpRecovery,
    CopySession,
    Doctor,
    Dismiss,
    Sample,
    Project(usize),
    File(String),
    FileAt(String, usize, usize),
    Folder(String),
    Save,
    SaveAll,
    CloseOtherSaved,
    ToggleWrap,
    ToggleAttention,
    // Switches one kind of notification on or off.
    Notify(notify::Kind),
    ChooseNotifications,
    #[cfg(unix)]
    ToggleStartup,
    CopyTo,
    ActivityList,
    ActivityFilter(picker::Filter),
    DraftRecovery,
    CloseProject,
    RemoveProject,
    SaveDraft,
    RecoverDraft,
    Recover,
    GoToLine,
    JumpTo(usize, String, usize, usize),
    GoToSymbol,
    JumpToSymbol(picker::SymbolJump),
    LocationBack,
    LocationForward,
    NextFile,
    PreviousFile,
    CloseFile,
    ResolveUnavailable(usize, String),
    ReopenFile,
    Review,
    CombineEdits(usize, String),
    Draft,
    Sidebar,
    Narrower,
    Wider,
    Close,
    CloseWindow,
    FocusFile,
    Step(bool),
    Region(bool),
    Reveal,
    Refresh,
    Reload,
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
    output: Option<Editor>,
    output_matches: Option<u64>,
    find_box: Editor,
    document_search: find::Options,
    find_revision: u64,
    replacement: Option<Editor>,
    pulls: changes::pull_request::Pulls,
    find: Option<find::Surface>,
    find_count: String,
    page_find: find::History,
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
    fn reserve(native: &gpui::NativeView) {
        native.reserve_action::<JumpLatest>();
        native.reserve_action::<QuickOpen>();
        native.reserve_action::<SwitchWorktree>();
        native.reserve_action::<InsertPath>();
        native.reserve_action::<ProjectSearch>();
        native.reserve_action::<NextResult>();
        native.reserve_action::<PreviousResult>();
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
        native.reserve_action::<ShowFind>();
        native.reserve_action::<MatchCase>();
        native.reserve_action::<WholeWord>();
        native.reserve_action::<AddOutput>();
        native.reserve_action::<OpenOutput>();
        native.reserve_action::<FindSelection>();
        native.reserve_action::<ShowReplace>();
        native.reserve_action::<FindNext>();
        native.reserve_action::<FindPrevious>();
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
            document.view.reserve_action::<CloseFind>();
            document.view.reserve_action::<MoveLinesUp>();
            document.view.reserve_action::<MoveLinesDown>();
            document.view.reserve_action::<DuplicateLines>();
            document.view.reserve_action::<ToggleLineComment>();
        }
        let field = Editor::new(window, cx);
        let find_box = Editor::new(window, cx);
        find_box.set("", (6, "Find"), 0, "", cx);
        #[cfg(axio_appkit)]
        find_box.view.reserve_action::<CloseFind>();
        for view in [&editor, &document, &field, &find_box] {
            #[cfg(axio_appkit)]
            let is_file = std::ptr::eq(view, &document);
            let is_composer = std::ptr::eq(view, &editor);
            let is_find = std::ptr::eq(view, &find_box);
            #[cfg(axio_appkit)]
            let native = &view.view;
            #[cfg(axio_appkit)]
            Self::reserve(native);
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
                            } else if edited && is_find {
                                // A shortcut may already have stepped through this edit.
                                if app.find_revision != app.find_box.revision() {
                                    app.update_find(0);
                                }
                            } else if edited {
                                if app.find == Some(find::Surface::Document) {
                                    app.update_find(2);
                                }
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
                                app.act(Command::DropPaths(paths), window, cx);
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
        Self::reserve(&transcript.view);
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
            output: None,
            output_matches: None,
            find_box,
            document_search: Default::default(),
            find_revision: 0,
            replacement: None,
            pulls: Default::default(),
            find: None,
            find_count: String::new(),
            page_find: find::History::default(),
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
        let note = matches!(cmd, Command::SaveDraft) || !p.editing();
        let clear = note && matches!(cmd, Command::Save);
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
                || self.project().chat().agent.pending_review().is_some())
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
        let review = self.project().chat().agent.pending_review().is_some();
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
                    self.act(Command::Chat(self.index, chat), _window, _cx);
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
            for editor in [&self.editor, &self.document, &self.find_box, &self.field]
                .into_iter()
                .chain(self.replacement.iter())
                .chain(self.output.iter())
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
        if cmd.changes_text_size() || matches!(cmd, Command::MatchCase | Command::WholeWord) {
            return;
        }
        #[cfg(feature = "voice-local")]
        {
            if matches!(
                cmd,
                Command::ToggleReplies | Command::StartConversation | Command::SpeakNow
            ) {
                return;
            }
            if self.voice.hands_free.is_some() && !matches!(cmd, Command::Voice(_)) {
                self.interrupt_reply();
            }
            if matches!(
                cmd,
                Command::Chat(..)
                    | Command::NewChat
                    | Command::NewChatHere
                    | Command::Archive
                    | Command::DeleteChat
                    | Command::Sample
                    | Command::Project(_)
                    | Command::CloseProject
                    | Command::RemoveProject
                    | Command::DraftRecovery
                    | Command::ChatOrganization
                    | Command::FollowUpRecovery
                    | Command::Pick
                    | Command::Restore(..)
                    | Command::CloseWindow
                    | Command::Ask
                    | Command::Stop
            ) {
                self.interrupt_reply();
            }
        }
        {
            if matches!(cmd, Command::Voice(_)) {
                return;
            }
            // Kept words stay on offer until they are copied or dismissed.
            if !matches!(self.voice_message, Some(VoiceMessage::Kept)) {
                self.voice_message = None;
            }
            self.drop_voice();
        }
        if matches!(
            cmd,
            Command::FindOutput
                | Command::SelectOutput
                | Command::ShowReplace
                | Command::ReplaceOne
                | Command::ReplaceAll
                | Command::ShowFind
                | Command::FindSelection
                | Command::FindNext
                | Command::FindPrevious
                | Command::CloseFind
        ) {
            return;
        }
        let keep_find = matches!(cmd, Command::Sidebar | Command::EditLines(..))
            || (matches!(cmd, Command::AddOutput(_) | Command::OpenOutput(_))
                && self.output.is_some())
            || (matches!(cmd, Command::Save | Command::SaveAll)
                && self.project().editing()
                && !self.project().review);
        if self.find.is_some() && !keep_find {
            self.close_find();
        }
        self.capture();
        self.notice.settle();
        if !matches!(
            cmd,
            Command::Ask
                | Command::SearchSaved
                | Command::SearchMessages
                | Command::SavedPage(..)
                | Command::ApplyTitle
                | Command::Search
                | Command::CancelField
                | Command::Rename
        ) {
            if self.input == Some(Field::Search)
                && !matches!(cmd, Command::Chat(..) | Command::Restore(..))
            {
                self.end_message_search();
            }
            self.input = None;
        }
        if !matches!(cmd, Command::Manage | Command::Pin) {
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
        // The text of a chat is not on screen, so Find looks through the page.
        let cmd = match cmd {
            Command::ShowFind if self.page.is_some() && self.picker.is_none() => {
                Command::ActivityFilter(picker::Filter::All)
            }
            cmd => cmd,
        };
        // A different command cancels pending reads, never an approved write.
        self.git_check = None;
        self.file_offer.take();
        self.path_drop = None;
        if let Command::DropPaths(paths) = cmd {
            self.drop_paths(paths, window, cx);
            return;
        }
        if let Command::ReviewCommit(message) = cmd {
            self.review_commit(message, window, cx);
            return;
        }
        if let Command::SendDecline(run, request) = cmd {
            self.confirm_decline(run, request, window, cx);
            return;
        }
        if let Command::DeclineNote(run, request) = cmd {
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
        if let Command::VisitWorktree(row) = cmd {
            self.visit_worktree(row, window, cx);
            return;
        }
        if let Command::ReviewRemoval(row) = cmd {
            self.review_removal(row, window, cx);
            return;
        }
        if let Command::PickBase(at) = cmd {
            self.pick_base(at, window, cx);
            return;
        }
        if let Command::ReviewTask(at, name) = cmd {
            self.review_task(at, name, window, cx);
            return;
        }
        if matches!(
            cmd,
            Command::SwitchWorktree
                | Command::RemoveWorktree
                | Command::SetUpWorktrees
                | Command::Branches(_)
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
        if let Command::JumpToSymbol(jump) = &cmd
            && !self.check_symbol(jump, window, cx)
        {
            return;
        }
        if matches!(cmd, Command::GoToSymbol) {
            if self.decision_pending(window) {
                return;
            }
            if self.line_target().is_none() {
                self.tell("Open a file and finish composing text to go to a symbol.");
                cx.notify();
                return;
            }
        }
        if let Command::EditLines(_, target) = &cmd
            && (self.decision_pending(window) || self.line_target().as_ref() != Some(target))
        {
            return;
        }
        if let Command::MoveDraftTo(target) = &cmd
            && !self.current_transfer(target)
        {
            return;
        }
        if matches!(
            cmd,
            Command::MoveDraft | Command::MoveDraftTo(_) | Command::SendInWorktree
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
        if matches!(cmd, Command::CommentLine(_)) {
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
        if matches!(cmd, Command::InsertPath)
            && (!self.project_composer()
                || self.decision_pending(window)
                || self.editor.prompt_range().is_none())
        {
            self.tell("Finish editing and focus a project prompt to insert a path.");
            cx.notify();
            return;
        }
        #[cfg(feature = "voice-local")]
        if matches!(cmd, Command::Ask)
            && self.voice_controls
            && self.input.is_none()
            && !work::scripted()
            && !self.agent_draft_ready()
        {
            self.tell("Agent sends need an enabled, idle draft.");
            return;
        }
        if let Command::AddOutput(target)
        | Command::OpenOutput(target)
        | Command::OpenOutputAt(target, _) = &cmd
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
            if self.output.is_some()
                && !self.find_box.text().is_empty()
                && self.output_matches != Some(self.find_box.revision())
            {
                self.tell("Find a match or clear the search before using the terminal selection.");
                cx.notify();
                return;
            }
        }
        if let Command::LoadFollowUp(item) | Command::MakeNext(item) | Command::RemoveFollowUp(item) =
            &cmd
            && (self.index == 0
                || !self.project().chat().contains_queued(item)
                || !self
                    .picker
                    .as_ref()
                    .is_some_and(|p| p.shows_queued(item.index, &self.field.text())))
        {
            return;
        }
        if let Command::CreateFile(owner, path) = &cmd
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
        let row = matches!(cmd, Command::MoveFile | Command::DeleteFile)
            .then(|| self.focused_row(window, cx))
            .flatten();
        if let Command::JumpTo(owner, path, line, column) = &cmd
            && (*owner != self.index
                || !self.project().editing()
                || self.project().review
                || self.project().active.as_ref() != Some(path)
                || !self.picker.as_ref().is_some_and(|p| p.go_to.is_some())
                || picker::line_column(&self.field.text()) != Some((*line, *column)))
        {
            return;
        }
        if let Command::OpenHit(hit) = &cmd
            && !self.remember_hit(hit)
        {
            return;
        }
        let position = match &cmd {
            Command::FileAt(_, line, column) => Some((*line, *column)),
            Command::File(_) => self.picker.as_ref().and_then(|p| p.position),
            _ => None,
        };
        let search = (matches!(
            cmd,
            Command::Chat(..)
                | Command::Restore(..)
                | Command::SearchSaved
                | Command::SearchMessages
                | Command::SavedPage(..)
        ) && self.input == Some(Field::Search))
        .then(|| self.field.text().trim().to_owned())
        .filter(|s| !s.is_empty());
        let keep_settings = self.picker.as_ref().is_some_and(|p| p.settings)
            && match cmd {
                Command::ToggleWrap | Command::ToggleAttention | Command::Notify(_) => true,
                #[cfg(unix)]
                Command::ToggleStartup => true,
                Command::ToggleDictationKey
                | Command::ToggleDictationStyle
                | Command::NextSpelling => true,
                #[cfg(feature = "voice-local")]
                Command::ToggleReplies
                | Command::ToggleInterruption
                | Command::ToggleShortReplies => true,
                _ => false,
            };
        let keep_words = matches!(
            cmd,
            Command::DictationWords
                | Command::AddWord(_)
                | Command::EditWord(_)
                | Command::RemoveWord(_)
        );
        if self.picker.is_some()
            && !keep_settings
            && !keep_words
            && !cmd.changes_text_size()
            && !matches!(
                cmd,
                Command::Commands
                    | Command::DeclineNote(..)
                    | Command::ChangedLines
                    | Command::NewFile
                    | Command::CreateFile(..)
                    | Command::NewFolder
                    | Command::CreateFolder(..)
                    | Command::MoveTo(..)
                    | Command::JumpTo(..)
                    | Command::GoToLine
                    | Command::GoToSymbol
                    | Command::JumpToSymbol(_)
                    | Command::Settings
                    | Command::Shortcuts
                    | Command::FollowUps
                    | Command::MoveDraft
                    | Command::MoveDraftTo(_)
                    | Command::MatchCase
                    | Command::WholeWord
                    | Command::ProjectEdit(_)
                    | Command::RemoveFollowUp(_)
                    | Command::SwitchWorktree
                    | Command::RemoveWorktree
                    | Command::SetUpWorktrees
                    | Command::ChangeSetUp(_)
                    | Command::SetUpAct(_)
                    | Command::RenameTerminal(_)
                    | Command::CommitStaged
                    | Command::Branches(_)
                    | Command::RecentProjects
                    | Command::QuickOpen
                    | Command::InsertPath
                    | Command::PlacePath(_)
                    | Command::ProjectSearch
                    | Command::ActivityList
                    | Command::ActivityFilter(_)
            )
        {
            self.dismiss_picker(window, cx);
            if matches!(cmd, Command::CancelField | Command::Close) {
                return;
            }
        }
        if !keep_settings && !keep_words && self.uncover(&cmd, window, cx) {
            return;
        }
        if matches!(cmd, Command::LocationBack | Command::LocationForward)
            && !self
                .project()
                .navigation
                .can_go(matches!(cmd, Command::LocationForward))
        {
            self.tell(if matches!(cmd, Command::LocationForward) {
                "No later editor location."
            } else {
                "No earlier editor location."
            });
            cx.notify();
            return;
        }
        self.prepare(&cmd);
        // Tab switches and reply links already dispatch File or FileAt.
        let from = match cmd {
            Command::File(_)
            | Command::ReopenFile
            | Command::FileAt(..)
            | Command::OpenOutput(_)
            | Command::OpenOutputAt(..)
            | Command::JumpTo(..)
            | Command::JumpToSymbol(_)
            | Command::CreateFile(..)
            | Command::OpenChange(..)
            | Command::OpenHit(_)
            | Command::NextResult
            | Command::PreviousResult => self.project().place(),
            _ => None,
        };
        let previous_project = self.index;
        let was_terminal = self.terminal_focus.is_focused(window);
        let reveal_editor = matches!(
            cmd,
            Command::Editor | Command::FocusFile | Command::CloseFile
        );
        let previous_files = (self.project().dock == Some(Dock::Files)).then_some(self.index);
        let reveal = self.project().editing() && matches!(cmd, Command::Files);
        let mut reload = false;
        match cmd {
            Command::Voice(input) => self.voice_input(input, window, cx),
            Command::KeptWords(copy) => {
                self.voice_message = None;
                if let Some(words) = self.kept_words.take()
                    && copy
                {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(words));
                    self.tell("Dictated words copied.");
                }
                self.focus_editor(window, cx);
            }
            Command::AllowMicrophone(shown) => self.allow_microphone(shown, window, cx),
            Command::SpeechModel => self.speech_model(window, cx),
            Command::FetchModel(start) => self.fetch_model(start, window, cx),
            Command::ToggleDictationKey => self.toggle_dictation_key(),
            Command::ToggleDictationStyle => self.toggle_dictation_style(),
            Command::NextSpelling => self.next_spelling(),
            Command::DictationWords => self.open_picker(cmd, window, cx),
            Command::EditWord(word) => self.edit_word(&word, cx),
            Command::AddWord(word) => self.change_word(&word, true, cx),
            Command::RemoveWord(word) => self.change_word(&word, false, cx),
            #[cfg(feature = "voice-local")]
            Command::StartConversation => self.start_conversation(window, cx),
            #[cfg(feature = "voice-local")]
            Command::SpeakNow => self.speak_now(window, cx),
            #[cfg(feature = "voice-local")]
            Command::VoiceSetup => self.voice_setup(window, cx),
            #[cfg(feature = "voice-local")]
            Command::ToggleVoice => {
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
            Command::ToggleInterruption => {
                self.voice.wait_for_playback = !self.voice.wait_for_playback;
            }
            #[cfg(feature = "voice-local")]
            Command::ToggleShortReplies => {
                self.replies.short = !self.replies.short;
            }
            #[cfg(feature = "voice-local")]
            Command::ToggleReplies => {
                self.replies.muted = !self.replies.muted;
                self.replies.quiet();
                if !keep_settings {
                    self.focus_editor(window, cx);
                }
            }
            Command::FindOutput
            | Command::SelectOutput
            | Command::ShowReplace
            | Command::ReplaceOne
            | Command::ReplaceAll
            | Command::ShowFind
            | Command::FindSelection
            | Command::FindNext
            | Command::FindPrevious
            | Command::CloseFind => self.find_action(cmd, window, cx),
            Command::MatchCase | Command::WholeWord => {
                self.toggle_find_filter(matches!(cmd, Command::MatchCase), window, cx)
            }
            Command::RefreshChat => self.read_saved_page(workspace::SavedRead::Refresh, window, cx),
            Command::Latest => {
                self.act(Command::Draft, window, cx);
                if let Some(cursor) = &self.project().chat().saved_cursor
                    && cursor.page < cursor.pages
                {
                    self.read_saved_page(workspace::SavedRead::Page(cursor.pages), window, cx);
                } else {
                    self.transcript.latest();
                }
            }
            Command::CreateFile(_, name) => match self.project_mut().create_file(&name) {
                Ok(()) => {
                    self.dismiss_picker(window, cx);
                    self.document.forget(&self.file_key());
                    self.tell(format!("Created {name}"));
                    reload = true;
                }
                Err(error) => self.fail(format!("Could not create the file. {error}")),
            },
            Command::CreateFolder(_, name) => self.create_folder(&name, window, cx),
            Command::MoveTo(_, target, to) => self.confirm_move(target, to, window, cx),
            Command::QuickOpen | Command::ProjectSearch | Command::NewFile | Command::NewFolder
                if self.index == 0 =>
            {
                self.pick(false, window, cx)
            }
            Command::MoveFile
            | Command::MoveRow(_)
            | Command::DeleteFile
            | Command::DeleteRow(_)
                if self.index == 0 =>
            {
                self.tell("Open a project first.")
            }
            Command::MoveFile => self.manage_focused(false, row, window, cx),
            Command::DeleteFile => self.manage_focused(true, row, window, cx),
            Command::MoveRow(path) => self.name_file(&path, window, cx),
            Command::DeleteRow(path) => self.confirm_delete(&path, window, cx),
            Command::NextResult | Command::PreviousResult if self.index == 0 => {
                self.tell("Open a project to find text across files.");
            }
            Command::JumpToSymbol(jump) => {
                let selection = self.project().current().and_then(|buffer| {
                    project::Selection::from_bytes(&buffer.text, jump.range, false)
                });
                self.dismiss_picker(window, cx);
                if !selection.is_some_and(|at| self.document.restore_location(at)) {
                    self.tell("Couldn’t select that symbol. Try Find in File.");
                }
                self.focus_surface(window, cx);
            }
            Command::JumpTo(_, _, line, column) => {
                if self.document.jump_to(line, column) {
                    self.dismiss_picker(window, cx);
                    self.focus_surface(window, cx);
                } else if let Some(picker) = &mut self.picker {
                    picker.reject_position();
                    self.field.select_all();
                }
            }
            Command::OpenHit(_) => self.open_result(0, window, cx),
            Command::ProjectEdit(action) => self.project_edit(action, window, cx),
            Command::SendInWorktree => self.send_in_worktree(window, cx),
            Command::RemoveThisWorktree => self.check_removal(None, window, cx),
            Command::GetWorktreeBack => self.show_way_back(window, cx),
            Command::ChangeSetUp(change) => self.change_set_up(change, window, cx),
            Command::ShowSetUp => self.show_set_up(window, cx),
            Command::SetUpAct(act) => self.set_up_act(act, window, cx),
            Command::MoveDraftTo(target) => self.move_to_chat(&target, window, cx),
            Command::DropPaths(_) => unreachable!(),
            Command::AddPicture => self.choose_pictures(window, cx),
            Command::RemovePicture(digest) => self.remove_picture(&digest, window, cx),
            Command::PlacePath(path) => self.place_path(&path, window, cx),
            Command::NextResult => self.open_result(1, window, cx),
            Command::PreviousResult => self.open_result(-1, window, cx),
            Command::VisitWorktree(_)
            | Command::ReviewRemoval(_)
            | Command::SendDecline(..)
            | Command::PickBase(_)
            | Command::ReviewCommit(_)
            | Command::ReviewTask(..) => unreachable!(),
            Command::IndexFile(target) => self.review_file((*target).clone(), window, cx),
            Command::DeclineNote(..)
            | Command::RenameTerminal(_)
            | Command::CommitStaged
            | Command::SwitchWorktree
            | Command::RemoveWorktree
            | Command::SetUpWorktrees
            | Command::Branches(_)
            | Command::QuickOpen
            | Command::MoveDraft
            | Command::InsertPath
            | Command::ProjectSearch
            | Command::GoToLine
            | Command::GoToSymbol
            | Command::Commands
            | Command::Settings
            | Command::Shortcuts
            | Command::FollowUps
            | Command::RecentProjects
            | Command::NewFile
            | Command::NewFolder
            | Command::ChangedLines
            | Command::ActivityFilter(_) => self.open_picker(cmd, window, cx),
            Command::ActivityList => self.toggle_page(page::Page::Activity, window, cx),
            Command::Pick => self.pick(false, window, cx),
            Command::SavePreferences | Command::ClearPreferences => {
                self.save_preferences(matches!(cmd, Command::ClearPreferences))
            }
            Command::RememberProject(owner) => self.remember_project(owner, window, cx),
            Command::ResumeAll(entries) => self.resume_all(entries, window, cx),
            Command::Resume(entry) => self.resume_project(entry, window, cx),
            Command::ForgetRecent(entry) => self.forget_recent(entry),
            Command::Returned(turn) => self.open_returned(turn, window, cx),
            Command::GoOn(turn) => {
                let free = !self.decision_pending(window);
                let agent = &mut self.project_mut().chat_mut().agent;
                match free.then(|| agent.go_on(turn)) {
                    Some(Ok(true)) => {
                        let waits = agent.pending_review().is_some();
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
            Command::KeepPlace => self.keep_place(window, cx),
            Command::Reopen => self.reopen(window, cx),
            Command::Terminal => self.toggle_terminal(window, cx),
            Command::TallerTerminal | Command::ShorterTerminal if self.work().panel => {
                let height = window.viewport_size().height;
                let current = self
                    .terminal_height
                    .unwrap_or_else(|| ui::terminal_height(height, false));
                self.work_mut().expanded = false;
                let step = if matches!(cmd, Command::TallerTerminal) {
                    px(54.)
                } else {
                    px(-54.)
                };
                self.terminal_height = Some(ui::clamp_height(height, current + step));
            }
            Command::ResetTerminal => self.terminal_height = None,
            Command::TallerTerminal | Command::ShorterTerminal => self.tell(keys::hint(
                "Open the terminal with ⌘J.",
                "Open the terminal with Ctrl+J.",
            )),
            Command::Expand => {
                self.work_mut().expanded = !self.work().expanded;
                window.focus(&self.terminal_focus, cx);
            }
            Command::Interrupt(_) => self.send_keys(&[3], window, cx),
            Command::NewTerminal(..) | Command::Restart(_) => {
                if self.launch_shell(matches!(cmd, Command::Restart(_))) {
                    self.show_terminal(window, cx);
                }
            }
            Command::TurnFiles(action, run) => self.turn_files(action, run, window, cx),
            Command::SelectTerminal(id) => self.select_terminal(id, window, cx),
            Command::SplitTerminal(id, other) => self.split_terminal(id, other, window, cx),
            Command::SingleTerminal(..) => self.single_terminal(window, cx),
            Command::SetTerminalName(id, text) => {
                self.work_mut().terminals.rename(id, &text);
                self.show_terminal(window, cx);
            }
            Command::CloseTerminal(id) => self.close_terminal(id, window, cx),
            Command::Ask if self.input == Some(Field::Rename) => self.apply_title(window, cx),
            Command::Ask if self.input.is_some() => self.cancel_field(window, cx),
            Command::Ask if self.index == 0 => self.pick(false, window, cx),
            Command::EditLines(action, target) => {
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
            Command::AddSelection => self.add_selection(window, cx),
            Command::AddOutput(_) => self.add_output(window, cx),
            Command::OpenOutput(_) => self.open_output(None, window, cx),
            Command::OpenOutputAt(_, location) => self.open_output(Some(location), window, cx),
            Command::AddPatch(target) => {
                if !self.confirming && !self.work().expanded && self.index != 0 {
                    let block = self.project().patch_context(self.index, &target);
                    self.append_to_draft(block, "Patch added", window, cx);
                }
            }
            Command::CommentLine(target) => {
                let block = self.project().comment_context(self.index, &target);
                if self.append_to_draft(block, "Line added", window, cx) {
                    self.tell("Line added to the draft. Type your comment below it.");
                }
            }
            // The key that sends also queues, and says when that goes out.
            Command::Ask if self.project().chat().agent.running() => {
                self.act(Command::QueueFollowUp, window, cx);
            }
            Command::Ask => self.confirm_agent(window, cx),
            Command::ReviewAction(id, request, open) => {
                self.project_mut()
                    .chat_mut()
                    .agent
                    .show_review(id, request, open);
            }
            Command::DecideAction(id, request, allow) => {
                self.review_action(id, request, allow, window, cx);
            }
            Command::AllowInChat(id, request) => self.allow_command(id, request, window, cx),
            Command::ApiKey(provider) => self.api_key(provider, None, window, cx),
            Command::MissingKey => self.missing_key(window, cx),
            Command::SignIn => self.sign_in(None, window, cx),
            Command::StopSignIn => self.stop_sign_in(),
            Command::ForgetAllowed => {
                self.project_mut().chat_mut().agent.forget_allowed();
                self.tell("This chat asks before every command again.");
            }
            Command::Stop => {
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
            Command::Model => self.choose_model(None, window, cx),
            Command::Access => self.choose_access(window, cx),
            Command::WebSearch => self.choose_web_search(window, cx),
            Command::Choose(pick) => self.choose_for_chat(pick, window, cx),
            Command::QueueFollowUp | Command::NextFollowUp | Command::SendQueued
                if self.index == 0 =>
            {
                self.tell("Open a project first.")
            }
            Command::SendQueued => self.resume_queue(window, cx),
            Command::RemoveFollowUp(item) => self.confirm_removal(item, window, cx),
            Command::MakeNext(item) => {
                if self.project_mut().chat_mut().make_next(&item) {
                    self.tell_queue("Moved to the front of this queue. Nothing sent.");
                }
            }
            Command::QueueFollowUp if self.still_loading() => {}
            Command::QueueFollowUp | Command::NextFollowUp | Command::LoadFollowUp(_) => {
                let queue = matches!(cmd, Command::QueueFollowUp);
                let project = self.project_mut();
                let result = match cmd {
                    Command::LoadFollowUp(item) => project.load_follow_up(Some(&item)),
                    Command::QueueFollowUp => project.chat_mut().queue(),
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
            Command::ReusePrompt(run, true) => {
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
            Command::ReusePrompt(run, false) => {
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
            Command::Manage => self.manage = !self.manage,
            Command::Search => self.show_field(Field::Search, window, cx),
            Command::Rename => self.show_field(Field::Rename, window, cx),
            Command::ApplyTitle => self.apply_title(window, cx),
            Command::CancelField => self.cancel_field(window, cx),
            Command::PullRequest(action) => self.pull_request(action, window, cx),
            Command::Pin => {
                self.project_mut().chat_mut().pinned = !self.project().chat().pinned;
                self.remember_current(self.project().selected);
            }
            Command::Archive if !self.project().chat().follow_ups.is_empty() => {
                self.tell("Finish queued follow-ups before archiving this chat.")
            }
            Command::Archive => {
                let archived = self.project().selected;
                self.project_mut().archive_chat();
                if self.project().work.chats[archived].archived {
                    self.remember_current(archived);
                    self.show_next_chat(window, cx);
                }
                self.switch_to_chat(window, cx);
            }
            Command::DeleteChat => self.confirm_delete_chat(window, cx),
            Command::Archived => self.archived = !self.archived,
            Command::Chat(i, n) if self.projects[i].work.chats[n].deleted => {
                self.tell("That chat was deleted.");
            }
            Command::Chat(i, n) => {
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
            Command::NewChat if self.index == 0 => self.pick(false, window, cx),
            Command::NewChat | Command::NewChatHere => {
                let from = self.index;
                let here = matches!(cmd, Command::NewChatHere);
                self.index = group::start_chat(&mut self.projects, from, here);
                if self.index != from {
                    self.display(window, cx);
                }
                self.switch_to_chat(window, cx);
            }
            Command::LoadSaved => {
                for i in self.folders_here() {
                    self.load_saved(i, None, None, None, window, cx);
                }
            }
            Command::SavedPage(owner, direction) => {
                if self.folders_here().contains(&owner) {
                    self.load_saved(owner, None, search, Some(direction), window, cx);
                }
            }
            Command::SearchSaved => {
                if let Some(query) = search {
                    for i in self.folders_here() {
                        self.load_saved(i, None, Some(query.clone()), None, window, cx);
                    }
                }
            }
            Command::SearchMessages => {
                if let Some(query) = search {
                    self.search_messages(query, window, cx);
                }
            }
            Command::Restore(index, id) => {
                if index != self.index {
                    self.act(Command::Project(index), window, cx);
                }
                if index == self.index {
                    self.load_saved(index, Some(id), search, None, window, cx);
                }
                self.end_message_search();
            }
            Command::Files | Command::Changes if self.index == 0 => self.pick(false, window, cx),
            Command::Files | Command::Changes => {
                let dock = if matches!(cmd, Command::Files) {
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
            Command::OpenChange(owner, at) => {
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
            Command::CompareScope(scope) => {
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
            Command::Compare => self.compare(window, cx),
            Command::ReviewDraft(path) => reload = self.project_mut().review_draft(&path),
            Command::Patch(i) => {
                self.project_mut().open_row(i);
                // A patch that was being read can have held a newer list back.
                self.refresh_changes(window, cx);
            }
            Command::PatchPage(target) => {
                let owner = self.index;
                if self.project_mut().turn_page(owner, &target) {
                    self.project().show_patch();
                } else {
                    self.tell("The comparison changed. Check the file again.");
                }
            }
            Command::Editor => {
                self.project_mut().dock = Some(Dock::Editor);
                reload = true;
            }
            Command::HideDock => {
                self.project_mut().dock = None;
                self.focus_editor(window, cx);
            }
            Command::CopyAnswer(i) => {
                if let Some(a) = self.project().chat().agent.history.get(i) {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(a.text.clone()));
                    self.tell("Reply copied");
                }
            }
            Command::Doctor => self.check_setup(window, cx),
            Command::Dismiss => {
                self.notice = Notice::default();
                self.focus_surface(window, cx);
            }
            Command::CopySession => {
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
            Command::Project(i) => {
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
            Command::LocationBack | Command::LocationForward => {
                match self
                    .project_mut()
                    .navigate(matches!(cmd, Command::LocationForward))
                {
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
            Command::ReopenFile => match self.project_mut().reopen_file() {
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
            Command::PreviousFile | Command::NextFile => {
                let file = self.project().adjacent(matches!(cmd, Command::NextFile));
                if let Some(name) = file {
                    self.act(Command::File(name.to_owned()), window, cx);
                } else {
                    self.tell(keys::hint(
                        "Open a file with ⌘P.",
                        "Open a file with Ctrl+P.",
                    ));
                }
            }
            Command::ResolveUnavailable(owner, file) => {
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
            Command::CloseFile if self.project().editing() => {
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
            Command::CloseFile => self.tell("No file in the editor."),
            Command::File(name) | Command::FileAt(name, _, _) => {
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
            Command::Folder(dir) => {
                let p = self.project_mut();
                if let Err(e) = p.files.toggle(&p.root, &dir) {
                    self.fail(e.to_string())
                } else {
                    p.file_scan = None;
                }
            }
            Command::Reload => {
                if self.project().editing() {
                    self.confirm_reload(window, cx)
                }
            }
            Command::Refresh => self.refresh_files(false, window, cx),
            Command::Draft => {
                self.work_mut().expanded = false;
                if self.compact(window) {
                    self.project_mut().dock = None;
                }
                self.focus_editor(window, cx);
            }
            Command::FocusFile if self.index == 0 => self.pick(false, window, cx),
            Command::FocusFile if self.project().editing() && !self.work().expanded => {
                self.focus_region(keys::Region::Dock, window, cx);
            }
            Command::FocusFile => {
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
            Command::CombineEdits(owner, name) => {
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
            Command::Review => {
                if self.project().active.is_some() {
                    self.project_mut().check_disk();
                    self.project_mut().review = !self.project().review;
                    self.project_mut().dock = Some(Dock::Editor);
                    self.work_mut().expanded = false;
                    reload = true
                }
            }
            Command::ToggleAttention => self.quiet = !self.quiet,
            Command::Notify(kind) => self.press_notifications(kind, window, cx),
            Command::ChooseNotifications => self.choose_notifications(window, cx),
            #[cfg(unix)]
            Command::ToggleStartup => {
                self.bare_shell = !self.bare_shell;
                self.tell(if self.bare_shell {
                    "New terminals will skip your shell startup files."
                } else {
                    "New terminals will load your shell startup files."
                });
            }
            Command::ToggleWrap => {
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
            Command::CloseOtherSaved => {
                let closed = self.project_mut().close_other_saved();
                for name in &closed {
                    self.document.forget(&format!("file {} {name}", self.index));
                }
                self.tell(format!("Closed {} saved tabs", closed.len()));
            }
            Command::SaveAll => {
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
            Command::Save if self.project().saves_file() => match self.project_mut().save() {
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
            },
            Command::ChatOrganization => self.manage_organization(window, cx),
            Command::CloseProject => self.close_project(window, cx),
            Command::FollowUpRecovery => self.manage_queues(window, cx),
            Command::DraftRecovery | Command::RemoveProject => {
                self.manage_drafts(matches!(cmd, Command::RemoveProject), window, cx)
            }
            Command::CopyTo | Command::Save | Command::SaveDraft => self.copy_to(cmd, window, cx),
            Command::Recover | Command::RecoverDraft => {
                self.recover_copy(matches!(cmd, Command::Recover), window, cx)
            }
            Command::NextReview => self.next_activity(picker::Filter::Review, window, cx),
            Command::NextUnread => self.next_activity(picker::Filter::Unread, window, cx),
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
            Command::Reveal => {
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
                    MenuItem::action("Find in Project…", ProjectSearch),
                    MenuItem::action("Next Project Result", NextResult),
                    MenuItem::action("Previous Project Result", PreviousResult),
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
                    MenuItem::action("Find…", ShowFind),
                    MenuItem::action("Use Selection for Find", FindSelection),
                    MenuItem::action("Find and Replace…", ShowReplace),
                    MenuItem::action("Find Next", FindNext),
                    MenuItem::action("Find Previous", FindPrevious),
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

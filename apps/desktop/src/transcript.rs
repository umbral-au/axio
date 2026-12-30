//! The conversation as one native, read-only text view, so any part of it
//! can be selected, copied and read by assistive technology.

mod reading;
pub use reading::Reading;

use super::{
    agent::{
        Answer, Delivery, LONG_PLAN, Other, Page, Piece, Progress, STEPS, Step,
        redact::{around, left_out},
    },
    markdown::{self, Block, Kind, Run},
    project::{Chat, Earlier},
    saved::Part,
};
#[cfg(axio_appkit)]
mod apple {
    use super::{Block, Reading};
    use crate::theme;
    use gpui::{App, Focusable, NativeView, Rgba, Window};
    use std::{
        cell::RefCell,
        ffi::{CString, c_char, c_void},
        ptr::NonNull,
        rc::Rc,
        task::{Poll, Waker},
    };

    unsafe extern "C" {
        fn axio_transcript_create(context: *mut c_void, palette: *const c_char) -> *mut c_void;
        fn axio_transcript_scale(view: *mut c_void, scale: f64);
        fn axio_transcript_reading(
            view: *mut c_void,
            at: *mut usize,
            dy: *mut f64,
            start: *mut usize,
            end: *mut usize,
        ) -> bool;
        fn axio_transcript_text(view: *mut c_void, len: *mut usize) -> *const u8;
        fn axio_transcript_restore(view: *mut c_void, at: usize, dy: f64, start: usize, end: usize);
        fn axio_transcript_release(view: *mut c_void);
        fn axio_transcript_set(
            view: *mut c_void,
            key: *const c_char,
            lines: *const c_char,
            n: usize,
        );
        fn axio_transcript_latest(view: *mut c_void);
        fn axio_transcript_start(view: *mut c_void);
        fn axio_transcript_follow(view: *mut c_void);
        fn axio_transcript_hold(view: *mut c_void);
        fn axio_transcript_following(view: *mut c_void) -> bool;
        fn axio_transcript_step(view: *mut c_void, forward: bool) -> bool;
        fn axio_transcript_enter(view: *mut c_void, forward: bool);
        fn axio_transcript_activate(view: *mut c_void) -> bool;
        fn axio_announce(text: *const c_char);
    }

    /// Speaks a change of state to assistive technology.
    pub fn announce(text: &str) {
        if let Ok(text) = CString::new(text) {
            // SAFETY: Called on the main thread. AppKit copies the string.
            unsafe { axio_announce(text.as_ptr()) }
        }
    }

    // Links followed in the view. AppKit reports them during GPUI dispatch, so
    // they wait here for the foreground executor.
    #[derive(Default)]
    pub struct Links(RefCell<(Vec<String>, Option<Waker>)>);
    impl Links {
        pub async fn next(&self) -> Vec<String> {
            std::future::poll_fn(|cx| {
                let mut state = self.0.borrow_mut();
                if state.0.is_empty() {
                    state.1 = Some(cx.waker().clone());
                    Poll::Pending
                } else {
                    Poll::Ready(std::mem::take(&mut state.0))
                }
            })
            .await
        }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn axio_transcript_link(context: *const Links, href: *const c_char) {
        // SAFETY: Transcript holds the allocation for the lifetime of the
        // callback, and the string is valid until this returns.
        let (links, href) = unsafe { (&*context, std::ffi::CStr::from_ptr(href)) };
        let waker = {
            let mut state = links.0.borrow_mut();
            state.0.push(href.to_string_lossy().into_owned());
            state.1.take()
        };
        if let Some(w) = waker {
            w.wake()
        }
    }

    pub struct Transcript {
        pub view: NativeView,
        pub links: Rc<Links>,
        pub(crate) raw: NonNull<c_void>,
    }

    impl Transcript {
        pub fn new(window: &mut Window, cx: &mut App) -> Self {
            let links = Rc::new(Links::default());
            let number = |c: Rgba| {
                let byte = |v: f32| (v * 255.).round() as u32;
                (byte(c.r) << 24) | (byte(c.g) << 16) | (byte(c.b) << 8) | byte(c.a)
            };
            let palette = serde_json::json!({
                "text": number(theme::TEXT_PRIMARY),
                "secondary": number(theme::TEXT_SECONDARY),
                "muted": number(theme::TEXT_MUTED),
                "link": number(theme::STATUS_INFO_FG),
                "success": number(theme::STATUS_SUCCESS_FG),
                "warning": number(theme::STATUS_WARNING_FG),
                "panel": number(theme::SURFACE_PANEL),
                "prompt": number(theme::SURFACE_PROMPT),
                "code": number(theme::SURFACE_RAISED),
                "rule": number(theme::BORDER_STRONG),
                "selection": number(theme::SURFACE_SELECTED),
            });
            let palette = CString::new(palette.to_string()).unwrap();
            // SAFETY: The new scroll view is retained, unattached and main-thread
            // only. The palette is copied before the call returns.
            let raw = NonNull::new(unsafe {
                axio_transcript_create(Rc::as_ptr(&links).cast_mut().cast(), palette.as_ptr())
            })
            .unwrap();
            let view =
                unsafe { NativeView::new(raw, window, cx) }.expect("Attach conversation view");
            let _ = view.focus_handle(cx).tab_stop(true);
            view.set_background(theme::SURFACE_PANEL, cx);
            Self { view, links, raw }
        }
        pub fn set_scale(&self, scale: f32) {
            // SAFETY: the view belongs to this window on the main thread.
            unsafe { axio_transcript_scale(self.raw.as_ptr(), f64::from(scale)) }
        }
        pub fn focused(&self, window: &Window, cx: &App) -> bool {
            self.view.focus_handle(cx).is_focused(window)
        }
        // `key` names the conversation. A new key replaces the text outright.
        pub fn set(&self, key: &str, blocks: &[Block]) {
            let lines: Vec<_> = blocks.iter().map(Block::line).collect();
            let lines = lines.join("\n");
            let key = CString::new(key).unwrap_or_default();
            // SAFETY: The native side copies both strings before returning.
            unsafe {
                axio_transcript_set(
                    self.raw.as_ptr(),
                    key.as_ptr(),
                    lines.as_ptr().cast(),
                    lines.len(),
                )
            }
        }
        pub fn with_text<T>(&self, f: impl FnOnce(&str) -> T) -> Option<T> {
            let mut len = 0;
            // SAFETY: the view lives on the main thread. No AppKit calls while
            // the Rust position calculations borrow the UTF-8 representation.
            let bytes = unsafe { axio_transcript_text(self.raw.as_ptr(), &mut len) };
            if bytes.is_null() {
                return None;
            }
            let text = unsafe { std::slice::from_raw_parts(bytes, len) };
            std::str::from_utf8(text).ok().map(f)
        }
        pub fn reading(&self) -> Option<Reading> {
            use crate::project::position::utf8;
            let (mut at, mut dy, mut start, mut end) = (0, 0., 0, 0);
            // SAFETY: the native view fills the offsets synchronously.
            if !unsafe {
                axio_transcript_reading(self.raw.as_ptr(), &mut at, &mut dy, &mut start, &mut end)
            } {
                return None;
            }
            self.with_text(|s| Reading::new(s, utf8(s, at), dy, utf8(s, start), utf8(s, end)))
        }
        pub fn restore(&self, place: &Reading) {
            let Some((at, dy, start, end)) = self.with_text(|s| {
                let units = |i: usize| s[..i].encode_utf16().count();
                let (at, dy) = place
                    .row(s)
                    .map_or((usize::MAX, 0.), |(i, dy)| (units(i), dy));
                let (start, end) = place.selection(s).unwrap_or_default();
                (at, dy, units(start), units(end))
            }) else {
                return;
            };
            // SAFETY: the view validates the UTF-16 range before selecting it.
            unsafe { axio_transcript_restore(self.raw.as_ptr(), at, dy, start, end) }
        }
        /// Keeps the rows on screen where they are at the next change, which
        /// opens or closes something in view.
        pub fn hold(&self) {
            // SAFETY: this window owns the native transcript.
            unsafe { axio_transcript_hold(self.raw.as_ptr()) }
        }
        /// Whether the reader only waits for what comes next.
        pub fn following(&self) -> bool {
            // SAFETY: this window owns the native transcript.
            unsafe { axio_transcript_following(self.raw.as_ptr()) }
        }
        /// Shows the end at the next change, wherever the view is scrolled to.
        pub fn follow(&self) {
            unsafe { axio_transcript_follow(self.raw.as_ptr()) }
        }
        pub fn start(&self) {
            // SAFETY: this window owns the native transcript.
            unsafe { axio_transcript_start(self.raw.as_ptr()) }
        }
        pub fn latest(&self) {
            // SAFETY: this window owns the native transcript.
            unsafe { axio_transcript_latest(self.raw.as_ptr()) }
        }
        /// Moves to the next or previous link. False once there are no more.
        pub fn step(&self, forward: bool) -> bool {
            unsafe { axio_transcript_step(self.raw.as_ptr(), forward) }
        }
        pub fn enter(&self, forward: bool) {
            unsafe { axio_transcript_enter(self.raw.as_ptr(), forward) }
        }
        pub fn activate(&self) -> bool {
            unsafe { axio_transcript_activate(self.raw.as_ptr()) }
        }
    }
    impl Drop for Transcript {
        fn drop(&mut self) {
            // Clear the callback before releasing our ownership of its context.
            unsafe { axio_transcript_release(self.raw.as_ptr()) }
        }
    }
}
#[cfg(not(axio_appkit))]
pub use crate::portable::Transcript;
#[cfg(axio_appkit)]
pub use apple::{Transcript, announce};

fn label(text: impl Into<String>, style: u8) -> Block {
    Block::new(Kind::Label, vec![Run::new(text, style)])
}
// A reply's blocks, each code block carrying the action that copies it.
fn reply(text: &str, code: impl Fn(usize) -> String) -> Vec<Block> {
    let mut blocks = markdown::parse(text);
    for (n, block) in blocks
        .iter_mut()
        .filter(|b| b.kind == Kind::Code)
        .enumerate()
    {
        block.href = Some(code(n));
    }
    blocks
}

// What a step of another agent does that has no result yet. `asked` is the one
// that the open question is about. After a no it does nothing.
fn goes_on(step: &Step, over: bool, asked: Option<&str>) -> Option<&'static str> {
    if over || !step.foreign() || !step.result.is_empty() {
        None
    } else if asked == Some(&*step.call_id) {
        Some(" · waiting for your answer")
    } else {
        (!step.held).then_some(" · running")
    }
}

// A line for each step or folded run, and the output that is open under it.
fn steps(out: &mut Vec<Block>, answer: usize, steps: &[Step], over: bool, asked: Option<&str>) {
    let own: Vec<_> = steps.iter().filter(|step| step.helper.is_none()).collect();
    listed(out, answer, &own, over, asked);
    // What helpers do at the same time stays apart, each on a line that opens.
    let mut rest: Vec<_> = steps.iter().filter(|step| step.helper.is_some()).collect();
    while let Some(helper) = rest.first().and_then(|step| step.helper.clone()) {
        let of = |step: &&Step| step.helper.as_ref().is_some_and(|h| h.id == helper.id);
        let (its, others): (Vec<_>, Vec<_>) = rest.into_iter().partition(of);
        rest = others;
        let count = match its.len() {
            1 => "1 step".into(),
            n => format!("{n} steps"),
        };
        let mut said = format!("{} · {count}", helper.label());
        let now = its.iter().filter_map(|step| goes_on(step, over, asked));
        // It sorts after the other, and is what the user has to know.
        said.push_str(now.max().unwrap_or_default());
        out.push(Block::new(
            Kind::Label,
            vec![
                Run::new(said, 0),
                Run::new("   ", 0),
                Run::link(
                    if helper.open { "Hide" } else { "Show" },
                    format!("axio:helper/{answer}/{}", its[0].id),
                ),
            ],
        ));
        if helper.open {
            listed(out, answer, &its, over, asked);
        }
    }
}

fn listed(out: &mut Vec<Block>, answer: usize, steps: &[&Step], over: bool, asked: Option<&str>) {
    let mut lines = Vec::new();
    let mut line = |out: &mut Vec<Block>, runs: Vec<Run>, output: Vec<Run>| {
        if !lines.is_empty() {
            lines.push(Run::new("\n", 0));
        }
        lines.extend(runs);
        if !output.is_empty() {
            out.push(Block::new(Kind::Label, std::mem::take(&mut lines)));
            let mut code = Block::new(Kind::Code, output);
            code.label = "Output, redacted".into();
            out.push(code);
        }
    };
    let toggle = |words: &str, step: &Step| {
        [
            Run::new("   ", 0),
            Run::link(words, format!("axio:step/{answer}/{}", step.id)),
        ]
    };
    for run in steps.chunk_by(|a, b| a.folded && b.folded) {
        if run[0].folded {
            let open = run.iter().any(|step| step.flipped);
            let mut runs = vec![Run::new(looked(run), 0)];
            runs.extend(toggle(if open { "Hide" } else { "Show" }, run[0]));
            line(out, runs, Vec::new());
            if !open {
                continue;
            }
        }
        for step in run {
            let mut runs = vec![Run::new(step.says(), 0)];
            if !step.target.is_empty() {
                runs.push(Run::new(" ", 0));
                // The leading `./` keeps a file name from reading as an action.
                let href = match &step.pages[..] {
                    [page] if step.name == "Web page" => Some(page.url.clone()),
                    _ => step.file.as_ref().map(|file| format!("./{file}")),
                };
                runs.push(Run {
                    text: step.target.clone(),
                    style: markdown::CODE,
                    href,
                });
            }
            if !step.outside.is_empty() {
                let places = format!(" · outside this folder: {}", step.outside);
                runs.push(Run::new(places, markdown::WARNING));
            }
            if step.unasked {
                runs.push(Run::new(" · Allowed in this chat", 0));
            }
            if !step.result.is_empty() {
                let style = if step.result == "Done" {
                    markdown::SUCCESS
                } else {
                    markdown::WARNING
                };
                runs.push(Run::new(format!(" · {}", step.result), style));
            } else if let Some(now) = goes_on(step, over, asked) {
                runs.push(Run::new(now, markdown::MUTED));
            }
            if step.name == "Web search" {
                pages(&mut runs, step, &toggle);
            }
            if !step.output.is_empty() {
                let words = if step.open() {
                    "Hide output"
                } else {
                    "Show output"
                };
                runs.extend(toggle(words, step));
            }
            if step.open() && step.all {
                runs.push(Run::new("   ", 0));
                runs.push(Run::link("Show less", all(answer, step)));
            }
            line(out, runs, output(answer, step));
        }
    }
    if !lines.is_empty() {
        out.push(Block::new(Kind::Label, lines));
    }
}

// The pages a web search found, as links that name their host.
fn pages(runs: &mut Vec<Run>, step: &Step, toggle: &impl Fn(&str, &Step) -> [Run; 2]) {
    let link = |words: &str, page: &Page| Run::link(words, page.url.clone());
    if step.listed() {
        runs.extend(toggle("Hide pages", step));
        for page in &step.pages {
            runs.push(Run::new("\n", 0));
            if page.title.is_empty() {
                runs.push(link(&page.host, page));
            } else {
                runs.push(link(&page.title, page));
                runs.push(Run::new(format!("   {}", page.host), markdown::MUTED));
            }
        }
        return;
    }
    for page in step.pages.iter().take(Step::PAGES) {
        runs.push(Run::new("   ", 0));
        runs.push(link(&page.host, page));
    }
    if step.pages.len() > Step::PAGES {
        runs.extend(toggle(
            &format!("Show all {} pages", step.pages.len()),
            step,
        ));
    }
}

fn all(answer: usize, step: &Step) -> String {
    format!("axio:all/{answer}/{}", step.id)
}

/// What shows of a step's output, with a line where some of it is left out.
pub fn output(answer: usize, step: &Step) -> Vec<Run> {
    match &step.gap {
        _ if !step.open() => Vec::new(),
        Some(gap) if !step.all => {
            let said = left_out(&step.output, gap);
            let [head, above, mark, below, tail] = around(&step.output, gap, &said);
            vec![
                Run::new([head, above].concat(), 0),
                Run::new(format!("{mark}   "), markdown::MUTED),
                Run::link("Show all", all(answer, step)),
                Run::new([below, tail].concat(), 0),
            ]
        }
        _ => vec![Run::new(step.output.clone(), 0)],
    }
}

// What a folded run did, with each file counted once.
fn looked(run: &[&Step]) -> String {
    let searches = run.iter().filter(|step| step.searched()).count();
    let files: std::collections::HashSet<_> = run
        .iter()
        .filter(|step| !step.searched())
        .map(|step| (&step.file, &step.target))
        .collect();
    let some = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    match (files.len(), searches) {
        (0, searches) => format!("Searched {}", some(searches, "time")),
        (files, 0) => format!("Read {}", some(files, "file")),
        (files, searches) => format!(
            "Read {}, searched {}",
            some(files, "file"),
            some(searches, "time")
        ),
    }
}

const HELD: &str = "Axio closed before you chose whether this turn may go on without asking. It waits before its next change.";
const SEEN: &str =
    "This question still waits for your answer. After that the turn goes on without asking.";

/// The plan of another agent, once its turn is over.
fn plan(out: &mut Vec<Block>, answer: usize, other: &Other) {
    let Some((done, all)) = other.progress() else {
        return;
    };
    let mut runs = vec![Run::new(format!("Plan · {done} of {all} done"), 0)];
    let folds = all > LONG_PLAN && done > 0;
    if folds {
        let words = if other.whole_plan {
            "Hide done steps"
        } else {
            "Show done steps"
        };
        runs.push(Run::new("   ", 0));
        runs.push(Run::link(words, format!("axio:plan/{answer}")));
    }
    for task in &other.plan {
        let done = task.progress == Progress::Done;
        if done && folds && !other.whole_plan {
            continue;
        }
        let (mark, style) = if done {
            ("\n✓ ", markdown::SUCCESS)
        } else {
            ("\n○ ", markdown::MUTED)
        };
        runs.push(Run::new(mark, style));
        runs.push(Run::new(task.text.clone(), 0));
        if !done {
            runs.push(Run::new(" · Not finished", markdown::MUTED));
        }
    }
    out.push(Block::new(Kind::Label, runs));
}

// What became of something the user said, when that is not plain from the
// rest. The agent's name says who has it.
fn delivery(state: Delivery, name: &str) -> String {
    match state {
        Delivery::Arrived => format!("Delivered to {name}"),
        Delivery::NotArrived => "Didn’t arrive.".into(),
        Delivery::Unknown => "Axio can’t tell whether this arrived. It wasn’t sent again.".into(),
    }
}

// All of what another agent asks for. The agent wrote the action and the
// reason, so each shows as text and says whose it is.
fn asked(review: &crate::agent::Review, asks: &crate::agent::Asks) -> Vec<Block> {
    let title = review.question();
    let missing = review.missing();
    let mut out = vec![
        label(title, markdown::BOLD),
        label(asks.intro(title), markdown::BOLD),
        label(asks.effect("this folder"), markdown::WARNING),
    ];
    out.extend(asks.warning().map(|text| label(text, markdown::WARNING)));
    out.extend(
        asks.reason(usize::MAX)
            .map(|text| label(text, markdown::MUTED)),
    );
    match &missing {
        Some(missing) => out.push(label(missing.clone(), markdown::WARNING)),
        None => out.push(label(crate::question::why(review), markdown::MUTED)),
    }
    out.extend(asks.adds().map(|text| label(text, markdown::WARNING)));
    let mut runs = Vec::new();
    for (number, line) in crate::question::numbered(&review.preview) {
        if !number.is_empty() {
            runs.push(Run::new(number, markdown::MUTED));
        }
        runs.push(Run::new(line, 0));
    }
    out.push(Block::new(Kind::Code, runs));
    out
}

/// Everything a chat shows, oldest first. Only an idle chat can offer a retry.
pub fn blocks(chat: &Chat, reusable: bool) -> Vec<Block> {
    // The approval view contains no provider-authored links or message blocks.
    if let Some(review) = chat
        .agent
        .history
        .last()
        .and_then(|a| a.review.as_ref())
        .filter(|r| r.open)
    {
        if let Some(asks) = &review.other {
            return asked(review, asks);
        }
        let missing = review.missing();
        let (title, notice) = if review.shell() {
            (
                "Review command".into(),
                "Runs with your permissions. It can change files, access the network and return output to the provider.",
            )
        } else if missing.is_some() {
            (
                format!("Review part of the changes to {}", review.path),
                "This change is too long to show in full. Its last lines are not shown here, and approval applies them too.",
            )
        } else {
            (
                format!("Review changes to {}", review.path),
                "Approval applies this change to disk once. Axio checks the saved file again first.",
            )
        };
        let mut out = vec![
            label(title, markdown::BOLD),
            label(notice, markdown::WARNING),
        ];
        if missing.is_none() {
            out.push(label(crate::question::why(review), markdown::MUTED));
        }
        out.push(Block::new(
            Kind::Code,
            vec![Run::new(review.preview.clone(), 0)],
        ));
        out.extend(missing.map(|missing| label(missing, markdown::WARNING)));
        return out;
    }
    let mut out = Vec::new();
    let head = |who: &str, status: &str, style: u8, actions: Vec<Run>| {
        let mut runs = vec![Run::new(who, markdown::BOLD)];
        if !status.is_empty() {
            runs.push(Run::new(format!("   {status}"), style));
        }
        for action in actions {
            runs.push(Run::new("   ", 0));
            runs.push(action);
        }
        Block::new(Kind::Head, runs)
    };
    if let Some(history) = &chat.transcript {
        let start = chat.saved_start();
        let cursor = chat.saved_cursor.as_ref().filter(|c| c.pages > 1);
        out.push(if let Some(c) = cursor {
            let mut links = vec![Run::new(
                format!("Saved · page {} of {}", c.page, c.pages),
                markdown::MUTED,
            )];
            if c.page > 1 {
                links.push(Run::new("   ", 0));
                links.push(Run::link("Show earlier messages", c.link(c.page - 1)));
            }
            Block::new(Kind::Label, links)
        } else if start > 0 {
            Block::new(
                Kind::Label,
                vec![Run::link(
                    "Show earlier messages",
                    format!("axio:earlier/{start}"),
                )],
            )
        } else {
            label("Earlier in this chat", 0)
        });
        for (i, part) in history.iter().enumerate().skip(start) {
            match part {
                Part::Question(text) => {
                    out.push(Block::new(Kind::Prompt, vec![Run::new(text.clone(), 0)]))
                }
                Part::Reply(text) => {
                    out.push(head(chat.answers(), "", 0, Vec::new()));
                    out.extend(reply(text, |n| chat.saved_code_link(i, n)));
                }
                Part::Fragment {
                    question,
                    text,
                    continued,
                    continues,
                } => {
                    let who = if *question { "You" } else { chat.answers() };
                    let status = if *continued {
                        "continued"
                    } else {
                        "long message"
                    };
                    out.push(label(format!("{who} · {status}"), markdown::MUTED));
                    out.push(Block::new(
                        if *question {
                            Kind::Prompt
                        } else {
                            Kind::Paragraph
                        },
                        vec![Run::new(text.clone(), 0)],
                    ));
                    if *continues {
                        out.push(label("Continues on the next page", markdown::MUTED));
                    }
                }
                Part::Interrupted => out.push(label("Stopped before finishing", markdown::WARNING)),
            }
        }
        if let Some(c) = cursor
            && c.page < c.pages
        {
            let mut links = vec![Run::link("Show newer messages", c.link(c.page + 1))];
            if c.page + 1 < c.pages {
                links.push(Run::new("   ", 0));
                links.push(Run::link("Jump to latest", c.link(c.pages)));
            }
            out.push(Block::new(Kind::Label, links));
        }
        if !chat.agent.history.is_empty() {
            out.push(Block::new(Kind::Rule, Vec::new()));
        }
    }
    let earlier = match chat.earlier {
        Earlier::Shown => "",
        Earlier::Waits if chat.agent.running() => "Earlier messages appear when this turn ends",
        Earlier::Waits | Earlier::Reading => "Reading earlier messages…",
        Earlier::Failed => "Earlier messages could not be read. They are still saved.",
    };
    if !earlier.is_empty() {
        out.push(label(earlier, markdown::MUTED));
        out.push(Block::new(Kind::Rule, Vec::new()));
    }
    #[cfg(feature = "voice-local")]
    let local = |out: &mut Vec<Block>, after: usize| {
        for turn in chat.dialogue.turns.iter().filter(|t| t.after == after) {
            out.push(Block::new(
                Kind::Prompt,
                vec![Run::new(markdown::clean(&turn.question), 0)],
            ));
            out.push(head(
                "Axio",
                turn.state.label(),
                markdown::MUTED,
                Vec::new(),
            ));
            if !turn.answer.is_empty() {
                // Local responses are inert, including text resembling application links.
                out.push(Block::new(
                    Kind::Paragraph,
                    vec![Run::new(turn.answer.clone(), 0)],
                ));
            }
        }
    };
    let last = chat.agent.history.len().saturating_sub(1);
    for (i, answer) in chat.agent.history.iter().enumerate() {
        #[cfg(feature = "voice-local")]
        local(&mut out, i);
        out.push(Block::new(
            Kind::Prompt,
            vec![Run::new(
                answer.prompt.clone() + &crate::pictures::line(&answer.shown),
                0,
            )],
        ));
        let mut actions = Vec::new();
        if !answer.text.is_empty() {
            actions.push(Run::link("Copy", format!("axio:copy/{i}")));
        }
        if i == last
            && let Some(href) = chat.agent.changes_link()
        {
            actions.push(Run::link("Review all changes", href));
        }
        if reusable && i == last && !answer.complete() && chat.agent.latest_id != 0 {
            let (label, action) = if !chat.has_draft() {
                ("Use prompt again", "reuse")
            } else {
                ("Queue draft and reuse prompt", "queue-reuse")
            };
            actions.push(Run::link(
                label,
                format!("axio:{action}/{}", chat.agent.latest_id),
            ));
        }
        let style = if answer.complete() {
            markdown::SUCCESS
        } else {
            markdown::MUTED
        };
        let working = i == last && chat.agent.running();
        let status = match chat.agent.starting().filter(|_| working) {
            Some(seconds) => format!("Starting… {seconds} s"),
            None if working && answer.other.is_some() => match answer.state() {
                status @ ("Starting" | "Stopping") => format!("{status}…"),
                status => status.into(),
            },
            None => answer.state().into(),
        };
        let message = answer.other.as_ref().and_then(|other| other.message);
        if message == Some(Delivery::Unknown) && answer.cause.is_empty() {
            out.push(label(delivery(Delivery::Unknown, ""), markdown::MUTED));
        }
        out.push(head(answer.who(), &status, style, actions));
        let mut codes = 0;
        for piece in answer.pieces() {
            match piece {
                Piece::Steps(range) => {
                    let asked = answer.review.as_ref().and_then(|it| it.call());
                    steps(&mut out, i, &answer.tools[range], !working, asked)
                }
                Piece::Word(word) => {
                    out.push(Block::new(
                        Kind::Prompt,
                        vec![Run::new(markdown::clean(&word.text), 0)],
                    ));
                    out.push(label(delivery(word.state, answer.who()), markdown::MUTED));
                }
                Piece::Unlisted(more) => out.push(label(
                    format!("Only the first {STEPS} steps are shown. {more} more followed."),
                    markdown::MUTED,
                )),
                Piece::Text(text) => {
                    // The links count the code blocks of the whole answer.
                    let first = codes;
                    let blocks = reply(text, |n| format!("axio:code/{i}/{}", first + n));
                    codes += blocks.iter().filter(|b| b.kind == Kind::Code).count();
                    out.extend(blocks);
                }
            }
        }
        if let Some(other) = &answer.other {
            if !working {
                plan(&mut out, i, other);
            } else if let Some(turn) = chat.agent.target().filter(|_| !other.waits.is_empty()) {
                let runs = vec![
                    Run::new("Waiting for work that still runs: ", 0),
                    Run::new(other.waits.join(", "), markdown::CODE),
                    Run::new("   ", 0),
                    Run::link("Stop", format!("axio:stop/{turn}")),
                ];
                out.push(Block::new(Kind::Label, runs));
            } else if let Some(minutes) = chat.agent.silent() {
                let quiet = format!("Quiet for {minutes} min. A long command can be silent.");
                out.push(label(quiet, markdown::MUTED));
            }
            for notice in &other.notices {
                out.push(label(notice.clone(), markdown::MUTED));
            }
        }
        if !answer.cause.is_empty() {
            let mut runs = vec![Run::new(&*answer.cause, markdown::WARNING)];
            if !answer.diagnostic.is_empty() {
                runs.push(Run::new("   ", 0));
                runs.push(Run::link(
                    if answer.details {
                        "Hide details"
                    } else {
                        "Show details"
                    },
                    format!("axio:details/{i}"),
                ));
            }
            let may_only_read =
                matches!(chat.agent.access, None | Some(crate::agent::Mode::ReadOnly));
            if i == last && answer.only_read() && may_only_read && !chat.agent.running() {
                runs.push(Run::new("   ", 0));
                runs.push(Run::link("Change what this chat may do", "axio:access"));
            }
            let provider = chat.agent.consent.as_deref();
            let savable = provider.is_some_and(|p| crate::api_key::provider(p).is_some());
            if i == last && savable && answer.cause == crate::agent::NO_KEY {
                runs.push(Run::new("   ", 0));
                runs.push(Run::link("Save a key…", "axio:key"));
            }
            let plan = provider == Some(axio_protocol::provider::CHATGPT);
            if i == last && plan && crate::agent::NO_SIGN_IN.contains(&&*answer.cause) {
                runs.push(Run::new("   ", 0));
                runs.push(Run::link("Sign in with ChatGPT…", "axio:chatgpt"));
            }
            if answer.other.is_none()
                && !matches!(answer.status, "Tool refused" | "Finished with errors")
            {
                runs.push(Run::new("   ", 0));
                runs.push(Run::link("Check setup in the terminal", "axio:doctor"));
            }
            out.push(Block::new(Kind::Label, runs));
            if answer.details && !answer.diagnostic.is_empty() {
                let mut details =
                    Block::new(Kind::Code, vec![Run::new(answer.diagnostic.clone(), 0)]);
                details.label = "Engine output, redacted".into();
                out.push(details);
            }
        }
        if i == last
            && !chat.archived
            && let Some(target) = chat.agent.turn_files()
        {
            crate::turn_files::blocks(&mut out, target.run, chat.agent.turn_review.as_deref());
        }
        if i == last
            && let Some(turn) = chat.agent.held()
        {
            let goes_on = chat.agent.alone();
            let mut runs = vec![
                Run::new(if goes_on { SEEN } else { HELD }, markdown::WARNING),
                Run::new("   ", 0),
            ];
            if !goes_on {
                runs.push(Run::link(
                    "Go on without asking",
                    format!("axio:go-on/{turn}"),
                ));
                runs.push(Run::new("   ", 0));
            }
            runs.push(Run::link("Stop", format!("axio:stop/{turn}")));
            out.push(Block::new(Kind::Label, runs));
        }
        let limits = answer.other.iter().flat_map(Other::limits);
        out.extend(limits.map(|limit| label(limit, markdown::MUTED)));
        for line in [&answer.notice, &answer.usage] {
            if !line.is_empty() {
                out.push(label(line.clone(), markdown::MUTED));
            }
        }
    }
    #[cfg(feature = "voice-local")]
    local(&mut out, chat.agent.history.len());
    out
}

/// The text of the `n`th code block in a reply.
pub fn code(text: &str, n: usize) -> Option<String> {
    markdown::parse(text)
        .iter()
        .filter(|b| b.kind == Kind::Code)
        .nth(n)
        .map(Block::text)
}

/// The text of the `n`th code block in a turn, counted as `blocks` does.
pub fn code_in(answer: &Answer, n: usize) -> Option<String> {
    answer
        .pieces()
        .iter()
        .filter_map(|piece| match piece {
            Piece::Text(text) => Some(markdown::parse(text)),
            _ => None,
        })
        .flatten()
        .filter(|b| b.kind == Kind::Code)
        .nth(n)
        .map(|b| b.text())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragments_stay_inert_and_actions_belong_to_the_page_on_display() {
        let mut chat = Chat {
            transcript: Some(vec![
                Part::Fragment {
                    question: false,
                    text: "[Open](https://example.org) [Jump](axio:copy/0)".into(),
                    continued: true,
                    continues: false,
                },
                Part::Reply("```rs\nlet n = 4;\n```".into()),
            ]),
            saved_cursor: Some(crate::saved::Cursor {
                page: 2,
                pages: 5,
                snapshot: "fixture".into(),
            }),
            ..Default::default()
        };
        let source = blocks(&chat, false);
        let links: Vec<_> = source
            .iter()
            .flat_map(|b| b.runs.iter().filter_map(|r| r.href.as_deref()))
            .collect();
        assert_eq!(
            links,
            [
                "axio:history/2/1/fixture",
                "axio:history/2/3/fixture",
                "axio:history/2/5/fixture"
            ]
        );
        let cursor = chat.saved_cursor.as_ref().unwrap();
        assert!(links.iter().all(|href| cursor.target(href).is_some()));
        for bad in [
            "axio:history/2/3/other",
            "axio:history/2/4/fixture",
            "axio:history/1/2/fixture",
        ] {
            assert_eq!(cursor.target(bad), None);
        }
        let code = chat.saved_code_link(1, 0);
        assert_eq!(
            source
                .iter()
                .filter_map(|b| b.href.as_ref())
                .collect::<Vec<_>>(),
            [&code]
        );
        chat.saved_cursor.as_mut().unwrap().page = 3;
        assert_ne!(code, chat.saved_code_link(1, 0));
        assert!(
            links
                .iter()
                .all(|href| chat.saved_cursor.as_ref().unwrap().target(href).is_none())
        );
    }

    #[test]
    fn saved_messages_of_another_agent_have_its_name() {
        let long = Part::Fragment {
            question: false,
            text: "High".into(),
            continued: true,
            continues: false,
        };
        let mut chat = Chat {
            transcript: Some(vec![long, Part::Reply("Low.".into())]),
            ..Default::default()
        };
        let names = |chat: &Chat, name: &str| {
            let shown: Vec<_> = blocks(chat, false).iter().map(Block::text).collect();
            assert!(shown.contains(&format!("{name} · continued")), "{shown:?}");
            assert!(shown.contains(&name.to_owned()), "{shown:?}");
        };
        names(&chat, "Axio");
        chat.saved_agent = Some("Harbour".into());
        names(&chat, "Harbour");
    }

    #[test]
    fn a_chat_becomes_prompts_headers_and_rendered_replies() {
        let mut chat = Chat {
            transcript: Some(vec![
                Part::Question("Earlier?".into()),
                Part::Reply("Yes.\n\n```\nold\n```".into()),
                Part::Interrupted,
            ]),
            ..Default::default()
        };
        let mut first = Answer::default();
        first.prompt = "Where?".into();
        first.text = "In **src**:\n\n```rust\nfn a() {}\n```\n\n```\nb\n```".into();
        first.status = "Complete";
        first.tools = vec![Step {
            name: "Read file",
            target: "src/a.rs".into(),
            ..Default::default()
        }];
        let mut second = Answer::default();
        second.prompt = "Again".into();
        second.status = "Stopped";
        chat.agent.latest_id = 34;
        chat.agent.history.extend([first, second]);
        let blocks = blocks(&chat, true);
        let kinds: Vec<_> = blocks.iter().map(|b| b.kind).collect();
        use Kind::*;
        assert_eq!(
            kinds,
            [
                Label, Prompt, Head, Paragraph, Code, Label, Rule, Prompt, Head, Label, Paragraph,
                Code, Code, Prompt, Head
            ]
        );
        assert_eq!(blocks[4].href.as_deref(), Some("axio:saved-code/1/0"));
        assert_eq!(blocks[11].href.as_deref(), Some("axio:code/0/0"));
        assert_eq!(blocks[12].href.as_deref(), Some("axio:code/0/1"));
        let actions =
            |b: &Block| -> Vec<String> { b.runs.iter().filter_map(|r| r.href.clone()).collect() };
        assert_eq!(actions(&blocks[8]), ["axio:copy/0"]);
        // Only the last, unfinished turn offers its prompt back.
        assert_eq!(actions(&blocks[14]), ["axio:reuse/34"]);
        chat.note = "don't replace this".into();
        let with_draft = super::blocks(&chat, true);
        assert_eq!(actions(&with_draft[14]), ["axio:queue-reuse/34"]);
        assert!(with_draft[14].text().contains("Queue draft"));
        assert!(
            super::blocks(&chat, false)[14]
                .runs
                .iter()
                .all(|r| r.href.is_none())
        );
        assert_eq!(blocks[8].runs[1].style, markdown::SUCCESS);
        assert_eq!(code(&chat.agent.history[0].text, 1).as_deref(), Some("b"));
        assert_eq!(code(&chat.agent.history[0].text, 2), None);
    }

    #[test]
    fn a_review_link_requires_a_successful_write_by_the_latest_turn() {
        let mut chat = Chat::default();
        chat.agent.latest_id = 42;
        let mut answer = Answer::default();
        answer.text = "[Pretend](axio:changes/42)".into();
        answer.status = "Stopped";
        chat.agent.history.push(answer);
        let offered = |c: &Chat| {
            blocks(c, false)
                .iter()
                .flat_map(|b| &b.runs)
                .filter(|r| r.href.as_deref() == Some("axio:changes/42"))
                .count()
        };
        for (name, result) in [
            ("Read file", "Done"),
            ("File change", "Failed"),
            ("Command", "Done"),
            ("File change", "Skipped"),
        ] {
            chat.agent.history[0].tools.push(Step {
                name,
                result,
                ..Default::default()
            });
            assert_eq!(offered(&chat), 0);
        }
        chat.agent.history[0].tools.push(Step {
            name: "File change",
            result: "Done",
            ..Default::default()
        });
        assert_eq!(offered(&chat), 1);
        chat.agent.latest_id = 43;
        chat.agent.history.push(Answer::default());
        assert_eq!(offered(&chat), 0);
    }

    #[test]
    fn tool_steps_show_their_targets_and_link_project_files() {
        let mut chat = Chat::default();
        let mut answer = Answer::default();
        answer.status = "Complete";
        answer.tools = vec![
            Step {
                name: "Read file",
                target: "src/a.rs".into(),
                file: Some("src/a.rs".into()),
                ..Default::default()
            },
            Step {
                name: "Find files",
                target: "**/*.rs".into(),
                ..Default::default()
            },
            Step {
                name: "Tool requested",
                ..Default::default()
            },
        ];
        chat.agent.history.push(answer);
        let blocks = blocks(&chat, false);
        let steps = &blocks[2];
        assert_eq!(steps.kind, Kind::Label);
        assert_eq!(
            steps.text(),
            "Read file src/a.rs\nFind files **/*.rs\nTool requested"
        );
        let links: Vec<_> = steps
            .runs
            .iter()
            .filter_map(|r| r.href.as_deref())
            .collect();
        // The link names the file relative to the project, never an action.
        assert_eq!(links, ["./src/a.rs"]);
    }

    #[test]
    fn a_failed_turn_says_why_and_offers_details_and_a_setup_check() {
        let mut chat = Chat::default();
        let mut answer = Answer::default();
        answer.status = "Could not start";
        answer.cause = "No model is configured.".into();
        answer.diagnostic = "No model is configured. Choose one with --model.".into();
        chat.agent.history.push(answer);
        let hidden = blocks(&chat, false);
        let why = &hidden[2];
        assert!(why.text().starts_with("No model is configured."));
        let actions: Vec<_> = why.runs.iter().filter_map(|r| r.href.clone()).collect();
        assert_eq!(actions, ["axio:details/0", "axio:doctor"]);
        assert_eq!(hidden.len(), 3);
        chat.agent.history[0].details = true;
        let shown = blocks(&chat, false);
        assert_eq!(shown[3].kind, Kind::Code);
        assert_eq!(shown[3].text(), chat.agent.history[0].diagnostic);
        // A stopped turn needs no explanation.
        chat.agent.history[0].status = "Stopped";
        chat.agent.history[0].cause = "".into();
        assert_eq!(blocks(&chat, false).len(), 2);
    }

    #[test]
    fn a_wait_and_the_reported_usage_follow_the_reply_as_inert_text() {
        let mut chat = Chat::default();
        let mut answer = Answer::default();
        answer.status = "Retrying, attempt 2";
        answer.text = "Kept.".into();
        answer.notice = "Waiting 8 s before [attempt](axio:doctor) 2 of 4.".into();
        chat.agent.history.push(answer);
        let last = |chat: &Chat| blocks(chat, false).pop().unwrap();
        let shown = last(&chat);
        assert_eq!(shown.kind, Kind::Label);
        assert_eq!(shown.text(), chat.agent.history[0].notice);
        assert!(shown.runs.iter().all(|r| r.href.is_none()));
        let answer = &mut chat.agent.history[0];
        answer.status = "Complete";
        answer.notice.clear();
        assert_eq!(last(&chat).text(), "Kept.");
        chat.agent.history[0].usage = "830 tokens in · 49 out".into();
        let shown = last(&chat);
        assert_eq!(shown.kind, Kind::Label);
        assert_eq!(shown.text(), "830 tokens in · 49 out");
    }

    #[test]
    fn a_held_turn_offers_to_go_on_or_stop_and_says_where_its_past_is() {
        use crate::agent::{Mode, tests};
        let data = crate::project::fixture();
        let start = tests::whole_turn("bay", "").swap_remove(0);
        let (dir, engine) = tests::left_behind(
            &data,
            Some(Mode::Alone),
            Some("bay"),
            std::slice::from_ref(&start),
        );
        let mut chat = Chat {
            earlier: Earlier::Waits,
            ..Default::default()
        };
        chat.agent.attach(&dir).unwrap();
        let shown = |chat: &Chat| {
            let blocks = blocks(chat, false);
            let runs: Vec<_> = blocks.iter().flat_map(|b| &b.runs).collect();
            let links = runs
                .iter()
                .filter_map(|r| r.href.clone())
                .collect::<Vec<_>>();
            let text: String = runs.iter().map(|r| r.text.as_str()).collect();
            (text, links)
        };
        let turn = chat.agent.target().unwrap();
        let (text, links) = shown(&chat);
        assert!(text.contains("Earlier messages appear when this turn ends"));
        assert!(text.contains("It waits before its next change"));
        assert_eq!(
            links,
            [format!("axio:go-on/{turn}"), format!("axio:stop/{turn}")]
        );
        assert!(
            chat.agent
                .activity()
                .contains("waits before its next change")
        );
        assert!(chat.agent.go_on(turn).unwrap());
        chat.earlier = Earlier::Shown;
        let (text, links) = shown(&chat);
        assert!(!text.contains("waits before") && !text.contains("Earlier"));
        assert!(links.is_empty());
        engine.unlock().unwrap();

        // The user had this question on screen when they let the turn work on.
        let ask = serde_json::json!({"type":"desktop.review","request":1,"tool":"shell","path":"","preview":"make"});
        let (dir, _engine) = tests::left_behind(&data, Some(Mode::Alone), None, &[start, ask]);
        std::fs::write(dir.join("keep"), "{\"seen\":1}\n").unwrap();
        let mut chat = Chat::default();
        chat.agent.attach(&dir).unwrap();
        while chat.agent.pending_review().is_none() {
            chat.agent.pump();
        }
        let turn = chat.agent.target().unwrap();
        let (text, links) = shown(&chat);
        assert!(text.contains("This question still waits for your answer"));
        assert!(!text.contains("before you chose"));
        // It goes on after that anyway, so there is nothing to choose.
        assert_eq!(links, [format!("axio:stop/{turn}")]);
    }
}

#[cfg(all(test, feature = "voice-local"))]
#[test]
fn local_dialogue_is_visible_but_never_contains_action_links_or_agent_runs() {
    use crate::conversation::State;
    let mut chat = Chat::default();
    let question = "What are tides?";
    chat.dialogue.begin(9, question, 0);
    assert!(chat.has_messages());
    assert_eq!(chat.label(), question);
    let output = "[Stop this turn](axio:doctor)";
    chat.dialogue.update(9, output, State::Complete);
    let shown = blocks(&chat, true);
    assert_eq!(shown[0].text(), question);
    assert_eq!(shown[2].text(), output);
    assert!(shown.iter().flat_map(|b| &b.runs).all(|r| r.href.is_none()));
    assert!(chat.agent.history.is_empty());
    assert!(chat.transcript.is_none());
}

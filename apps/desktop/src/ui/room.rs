//! How the parts of the window share its room.
use super::*;

// Window padding, the page border and the header above the workspace.
pub(super) const CHROME: f32 = 68.;
// The composer, its context row and four lines of transcript.
pub(super) const CHAT_MINIMUM: f32 = 216.;
// Vertical space outside the text view: border and padding (14), gap
// (2), controls (35), context (33) and bottom margin (14).
pub(super) const PROMPT_CHROME: f32 = 98.;
const MINIMUM_TERMINAL: f32 = 102.;
// The transcript's bottom margin (8) and border (4), which cannot shrink.
const TRANSCRIPT_EDGES: f32 = 12.;

pub(crate) fn sidebar_width(wanted: gpui::Pixels, viewport: gpui::Pixels) -> gpui::Pixels {
    let minimum = px(198.);
    wanted.clamp(minimum, (viewport - px(510.)).clamp(minimum, px(420.)))
}

pub(crate) fn dock_width(
    wanted: Option<gpui::Pixels>,
    available: gpui::Pixels,
) -> Option<gpui::Pixels> {
    let wanted = wanted.unwrap_or(available / 2.);
    (available >= px(802.)).then(|| wanted.clamp(px(386.), available - px(416.)))
}

pub(crate) fn terminal_height(viewport: gpui::Pixels, expanded: bool) -> gpui::Pixels {
    let room = viewport - px(CHROME);
    if expanded {
        return room;
    }
    // On a short window the terminal yields before the composer is hidden.
    (viewport * 0.405)
        .min(px(370.))
        .min(room - px(CHAT_MINIMUM))
        .max(px(102.))
}

pub(crate) fn clamp_height(height: gpui::Pixels, wanted: gpui::Pixels) -> gpui::Pixels {
    wanted.min(height - px(CHROME + CHAT_MINIMUM)).max(px(102.))
}

fn minimum_prompt(line: gpui::Pixels) -> gpui::Pixels {
    px(46.).max(line + px(24.))
}

// The optional rows that share the window with the composer and terminal.
#[derive(Clone, Copy, Default)]
pub(super) struct Rows {
    pub(super) find: bool,
    pub(super) replace: bool,
    pub(super) tools: bool,
    pub(super) queue: bool,
    pub(super) pictures: bool,
    pub(super) problem: bool,
    pub(super) notice: bool,
    // The height of a question shown whole, or none.
    pub(super) question: gpui::Pixels,
    // The height of the plan above the message box, or none.
    pub(super) strip: gpui::Pixels,
}

// Heights that give way in a short window, so every control stays in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fit {
    pub(super) head: gpui::Pixels,
    pub(super) row: gpui::Pixels,
    pub(super) tools: gpui::Pixels,
    pub(super) pictures: gpui::Pixels,
    // Below the composer.
    pub(super) margin: gpui::Pixels,
    // Above and below each message.
    pub(super) problem_pad: gpui::Pixels,
    pub(super) notice_pad: gpui::Pixels,
    // The most a message takes before it scrolls. The notice includes its padding.
    pub(super) problem: gpui::Pixels,
    pub(super) notice: gpui::Pixels,
    // The notice shares the error's row.
    pub(super) beside: bool,
}

impl Fit {
    pub(super) const ROOMY: Self = Self {
        head: px(49.),
        row: px(42.),
        tools: px(43.),
        pictures: px(60.),
        margin: px(14.),
        problem_pad: px(4.),
        notice_pad: px(10.),
        problem: px(70.),
        notice: px(44.),
        beside: false,
    };

    pub(super) fn new(
        viewport: gpui::Pixels,
        panel: bool,
        expanded: bool,
        line: gpui::Pixels,
        rows: Rows,
    ) -> Self {
        let spare = Self::spare(viewport, panel, expanded, line);
        let short = |fit: &Self| (fit.extra(rows) - spare).max(px(0.));
        let mut fit = Self::ROOMY;
        if short(&fit) == px(0.) {
            return fit;
        }
        // Buttons are 32 high. Spare padding goes before any message text.
        fit.row = px(34.);
        fit.tools = px(34.);
        fit.pictures = px(34.);
        fit.problem_pad = px(0.);
        fit.notice_pad = px(1.);
        fit.margin = (fit.margin - short(&fit)).max(px(0.));
        if rows.problem {
            fit.problem = (fit.problem - short(&fit)).max(px(32.));
        }
        if rows.notice {
            fit.notice = (fit.notice - short(&fit)).max(px(34.));
        }
        if rows.problem && rows.notice && short(&fit) > px(0.) {
            fit.beside = true;
            fit.problem = Self::ROOMY.problem;
            fit.problem = (fit.problem - short(&fit)).max(px(32.));
        }
        fit.head = (fit.head - short(&fit)).max(px(41.));
        // With all else open in the smallest window, the count next to Add
        // picture has to do.
        if short(&fit) > px(0.) {
            fit.pictures = px(0.);
        }
        fit
    }

    fn spare(
        viewport: gpui::Pixels,
        panel: bool,
        expanded: bool,
        line: gpui::Pixels,
    ) -> gpui::Pixels {
        let mut spare = viewport - px(CHROME);
        if panel {
            spare -= px(MINIMUM_TERMINAL);
        }
        if !expanded {
            spare -= px(PROMPT_CHROME) + minimum_prompt(line);
        }
        spare
    }

    // Whether a question leaves every other row its full height and the
    // conversation a few lines. One that does not opens in the full view.
    pub(super) fn takes_question(
        viewport: gpui::Pixels,
        panel: bool,
        line: gpui::Pixels,
        rows: Rows,
    ) -> bool {
        Self::ROOMY.extra(rows) + px(72.) <= Self::spare(viewport, panel, false, line)
    }

    // Height beyond CHROME and PROMPT_CHROME. Negative once padding is reclaimed.
    pub(super) fn extra(&self, rows: Rows) -> gpui::Pixels {
        let when = |on: bool, height: gpui::Pixels| if on { height } else { px(0.) };
        self.head - Self::ROOMY.head + self.margin - Self::ROOMY.margin
            + when(rows.find, self.row)
            + when(rows.replace, self.row)
            + when(rows.tools, self.tools)
            // A button and the composer's gap.
            + when(rows.queue, px(34.))
            // And its gap.
            + when(rows.pictures && self.pictures > px(0.), self.pictures + px(2.))
            + self.said(rows)
            + rows.question
            + rows.strip
    }

    // The part of `extra` that the messages take.
    pub(super) fn said(&self, rows: Rows) -> gpui::Pixels {
        let when = |on: bool, height: gpui::Pixels| if on { height } else { px(0.) };
        when(rows.problem, self.problem + self.problem_pad * 2. + px(2.))
            + when(rows.notice && !self.beside, self.notice)
    }
}

pub(super) fn chat_layout(
    viewport: gpui::Pixels,
    panel: bool,
    expanded: bool,
    (extra, said): (gpui::Pixels, gpui::Pixels),
    (content, line): (gpui::Pixels, gpui::Pixels),
    requested: Option<gpui::Pixels>,
) -> (gpui::Pixels, gpui::Pixels) {
    let room = viewport - px(CHROME) - extra;
    if expanded {
        return (px(0.), room);
    }
    let minimum_terminal = if panel { px(MINIMUM_TERMINAL) } else { px(0.) };
    let available = room - minimum_terminal - px(PROMPT_CHROME);
    // Leave room for a line of conversation when possible. The native
    // scroller takes over at eight lines or when the window is short.
    let editor = (content.min(line * 8.) + px(24.))
        .min(available - px(32.))
        .max(minimum_prompt(line));
    let terminal = if panel {
        let room = room - editor - px(PROMPT_CHROME);
        let steady = requested
            .map_or_else(
                || terminal_height(viewport, false),
                |h| clamp_height(viewport, h),
            )
            .min(room + said - px(72.));
        // Messages come and go. While the conversation has the height for them
        // the terminal keeps its own, so the composer's buttons stay in place.
        // Otherwise it makes room at once, since each new size drops what is
        // selected in it.
        if steady + px(TRANSCRIPT_EDGES) <= room {
            steady
        } else {
            steady.min(room - px(72.))
        }
        .max(minimum_terminal)
    } else {
        px(0.)
    };
    (editor, terminal)
}

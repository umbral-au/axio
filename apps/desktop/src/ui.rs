pub(crate) mod activity;
mod browse;
pub(crate) use browse::Browser;
mod choice;
#[cfg(feature = "voice-local")]
mod conversation;
mod dictation;
mod dock;
mod parts;
mod picker;
mod pictures;
mod pull_request;
mod sidebar;
mod terminal_click;
mod terminal_panes;
use super::*;
pub(crate) use sidebar::{chat_names, page_row};
pub(super) use terminal_click::TerminalPress;
use terminal_panes::split_width;
pub(super) fn dock_width(
    wanted: Option<gpui::Pixels>,
    available: gpui::Pixels,
) -> Option<gpui::Pixels> {
    let wanted = wanted.unwrap_or(available / 2.);
    (available >= px(802.)).then(|| wanted.clamp(px(386.), available - px(416.)))
}
use gpui::{
    AnyElement, Div, FontWeight, PathBuilder, Render, Role, Stateful, Toggled, WindowControlArea,
    canvas, div, linear_color_stop, linear_gradient, rgb,
};

use page::Page;
use theme::*;

// Window padding, the page border and the header above the workspace.
const CHROME: f32 = 68.;
// The composer, its context row and four lines of transcript.
const CHAT_MINIMUM: f32 = 216.;
pub(super) fn terminal_height(viewport: gpui::Pixels, expanded: bool) -> gpui::Pixels {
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

pub(super) fn clamp_height(height: gpui::Pixels, wanted: gpui::Pixels) -> gpui::Pixels {
    wanted.min(height - px(CHROME + CHAT_MINIMUM)).max(px(102.))
}
fn grid_size(
    width: gpui::Pixels,
    height: gpui::Pixels,
    cell: gpui::Size<gpui::Pixels>,
) -> (u16, u16) {
    (
        ((height - px(48.)) / cell.height).clamp(2., 120.) as u16,
        (width / cell.width).clamp(25., 320.) as u16,
    )
}
pub(super) fn terminal_cell(cx: &App, scale: f32) -> gpui::Size<gpui::Pixels> {
    let system = cx.text_system();
    let font = system.resolve_font(&gpui::font(mono_family()));
    let font_size = px(13.) * scale;
    let width = system
        .advance(font, font_size, '0')
        .map_or(px(8.) * scale, |s| s.width);
    let height = system.ascent(font, font_size) + system.descent(font, font_size).abs();
    size(
        width.max(px(1.)),
        px(f32::from(height).max(18. * scale).ceil()),
    )
}

// The width of a question's text. The rest is the column's padding, the
// composer's edge, the card's own and the space beside its code.
fn question_width(column: gpui::Pixels) -> gpui::Pixels {
    column.min(px(736.)) - px(40. + 14. + 18. + 12.)
}

const CODE_SIZE: f32 = 12.;

// Letters of the interface font are narrower than this on average. The note
// still grows if they are not.
fn note_lines(note: &str, room: gpui::Pixels, scale: f32) -> f32 {
    (px(note.len() as f32 * 12. * 0.56 * scale) / room.max(px(1.)))
        .ceil()
        .max(1.)
}

fn question_height(card: &question::Card, room: gpui::Pixels, scale: f32) -> gpui::Pixels {
    let rows = 1. + (card.path.len() + card.rows.len()) as f32;
    let note = note_lines(&card.note, room, scale);
    // Margins, padding, edges, the composer's gap and a pixel for rounding.
    px(4. + 16. + 2. + 6. + 8. + 2. + 1.) + px((18. * rows + 16. * note) * scale)
}

fn diff_colors(line: &str) -> (gpui::Rgba, gpui::Rgba) {
    match line.as_bytes().first() {
        Some(b'+') => (STATUS_SUCCESS_FG, DIFF_ADDED_BG),
        Some(b'-') => (STATUS_DANGER_FG, DIFF_REMOVED_BG),
        Some(b'@') => (STATUS_INFO_FG, DIFF_HUNK_BG),
        _ => (TEXT_SECONDARY, DIFF_CONTEXT_BG),
    }
}

struct ResizeTerminal;

// Nobody reads a question in a window behind another one.
fn in_front(window: &Window) -> bool {
    #[cfg(feature = "window-trial")]
    // A trial's window is hidden, so it says which case it plays.
    let front = |_: &Window| window_trial::interaction::FRONT.get();
    #[cfg(not(feature = "window-trial"))]
    let front = Window::is_window_active;
    front(window)
}

// Vertical space outside the text view: border and padding (14), gap
// (2), controls (35), context (33) and bottom margin (14).
const PROMPT_CHROME: f32 = 98.;

const MINIMUM_TERMINAL: f32 = 102.;
fn minimum_prompt(line: gpui::Pixels) -> gpui::Pixels {
    px(46.).max(line + px(24.))
}

// The optional rows that share the window with the composer and terminal.
#[derive(Clone, Copy, Default)]
struct Rows {
    find: bool,
    replace: bool,
    tools: bool,
    queue: bool,
    pictures: bool,
    problem: bool,
    notice: bool,
    // The height of a question shown whole, or none.
    question: gpui::Pixels,
}

struct Said {
    problem: Option<Stateful<Div>>,
    notice: Option<Stateful<Div>>,
}

// Heights that give way in a short window, so every control stays in it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    head: gpui::Pixels,
    row: gpui::Pixels,
    tools: gpui::Pixels,
    pictures: gpui::Pixels,
    // Below the composer.
    margin: gpui::Pixels,
    // Above and below each message.
    problem_pad: gpui::Pixels,
    notice_pad: gpui::Pixels,
    // The most a message takes before it scrolls. The notice includes its padding.
    problem: gpui::Pixels,
    notice: gpui::Pixels,
    // The notice shares the error's row.
    beside: bool,
}

impl Fit {
    const ROOMY: Self = Self {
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

    fn new(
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
    fn takes_question(viewport: gpui::Pixels, panel: bool, line: gpui::Pixels, rows: Rows) -> bool {
        Self::ROOMY.extra(rows) + px(72.) <= Self::spare(viewport, panel, false, line)
    }

    // Height beyond CHROME and PROMPT_CHROME. Negative once padding is reclaimed.
    fn extra(&self, rows: Rows) -> gpui::Pixels {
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
    }

    // The part of `extra` that the messages take.
    fn said(&self, rows: Rows) -> gpui::Pixels {
        let when = |on: bool, height: gpui::Pixels| if on { height } else { px(0.) };
        when(rows.problem, self.problem + self.problem_pad * 2. + px(2.))
            + when(rows.notice && !self.beside, self.notice)
    }
}

// The transcript's bottom margin (8) and border (4), which cannot shrink.
const TRANSCRIPT_EDGES: f32 = 12.;

fn chat_layout(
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

// The empty conversation has a title and a hint, plus a mark on tall layouts.
fn greeting(room: gpui::Pixels, panel: bool, scale: f32) -> (bool, bool) {
    let room = room / scale.max(1.);
    (room >= px(110.), !panel && room >= px(162.))
}

struct ResizeSidebar;
pub(super) fn sidebar_width(wanted: gpui::Pixels, viewport: gpui::Pixels) -> gpui::Pixels {
    let minimum = px(198.);
    wanted.clamp(minimum, (viewport - px(510.)).clamp(minimum, px(420.)))
}

pub fn mono_family() -> &'static str {
    if cfg!(target_os = "windows") {
        "Consolas"
    } else if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    }
}

fn row() -> Div {
    div().flex().items_center()
}
fn column() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}
fn muted(label: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(type_size(12.))
        .text_color(TEXT_MUTED)
        .child(label.into())
}
fn dot(color: gpui::Rgba) -> Div {
    div().size(px(7.)).flex_shrink_0().rounded_full().bg(color)
}
fn mark(d: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x * d / 48.), px(y * d / 48.));
            // The product mark keeps its own colours on every surface.
            for (color, pts) in [
                (0xb7d3ff, [(0., 41.), (19., 7.), (29., 7.), (10., 41.)]),
                (0x507df8, [(19., 7.), (29., 7.), (48., 41.), (38., 41.)]),
                (0x81a9ff, [(14., 41.), (24., 23.), (34., 41.), (24., 38.)]),
            ] {
                let mut b = PathBuilder::fill();
                b.move_to(at(pts[0].0, pts[0].1));
                for (x, y) in &pts[1..] {
                    b.line_to(at(*x, *y));
                }
                b.close();
                if let Ok(path) = b.build() {
                    window.paint_path(path, rgb(color))
                }
            }
        },
    )
    .size(px(d))
    .flex_shrink_0()
}

#[derive(Clone, Copy)]
enum Icon {
    Branch,
    Check,
    History,
    Search,
    Close,
    Chat,
    Pin,
    Archive,
    Trash,
    More,
    Settings,
    Folder,
    Note,
    Sidebar,
    File,
    Reload,
    Up,
    Diff,
    Copy,
    Save,
    Pen,
    Reveal,
    Moon,
    Terminal,
    #[cfg(feature = "voice-local")]
    Wave,
    #[cfg(feature = "voice-local")]
    Speaker,
    #[cfg(feature = "voice-local")]
    Muted,
    Stop,
    Expand,
    Down,
    Right,
    Back,
    Forward,
    Location,
}
fn icon(which: Icon) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let lines: &[&[(i8, i8)]] = match which {
                #[cfg(feature = "voice-local")]
                Icon::Wave => &[
                    &[(2, 7), (2, 11)],
                    &[(5, 4), (5, 14)],
                    &[(9, 1), (9, 17)],
                    &[(13, 5), (13, 13)],
                    &[(16, 7), (16, 11)],
                ],
                #[cfg(feature = "voice-local")]
                Icon::Speaker => &[
                    &[(1, 6), (5, 6), (9, 3), (9, 15), (5, 12), (1, 12), (1, 6)],
                    &[(12, 6), (13, 8), (13, 10), (12, 12)],
                    &[(14, 3), (16, 6), (16, 12), (14, 15)],
                ],
                #[cfg(feature = "voice-local")]
                Icon::Muted => &[
                    &[(1, 6), (5, 6), (9, 3), (9, 15), (5, 12), (1, 12), (1, 6)],
                    &[(12, 7), (16, 11)],
                    &[(12, 11), (16, 7)],
                ],
                Icon::Branch => &[
                    &[(4, 6), (4, 12)],
                    &[(2, 2), (6, 2), (6, 6), (2, 6), (2, 2)],
                    &[(2, 12), (6, 12), (6, 16), (2, 16), (2, 12)],
                    &[(6, 13), (12, 10), (14, 6)],
                    &[(12, 2), (16, 2), (16, 6), (12, 6), (12, 2)],
                ],
                Icon::Check => &[&[(2, 9), (7, 14), (16, 4)]],
                Icon::History => &[
                    &[
                        (2, 8),
                        (3, 5),
                        (6, 3),
                        (10, 2),
                        (14, 4),
                        (16, 8),
                        (15, 12),
                        (12, 15),
                        (8, 16),
                        (4, 14),
                    ],
                    &[(1, 4), (2, 8), (6, 7)],
                    &[(9, 5), (9, 9), (12, 11)],
                ],
                Icon::Search => &[
                    &[
                        (7, 2),
                        (10, 3),
                        (12, 6),
                        (12, 9),
                        (9, 12),
                        (6, 12),
                        (3, 10),
                        (2, 7),
                        (3, 4),
                        (7, 2),
                    ],
                    &[(11, 11), (16, 16)],
                ],
                Icon::Close => &[&[(4, 4), (14, 14)], &[(14, 4), (4, 14)]],
                Icon::Chat => &[&[
                    (2, 3),
                    (16, 3),
                    (16, 13),
                    (8, 13),
                    (4, 16),
                    (4, 13),
                    (2, 13),
                    (2, 3),
                ]],
                Icon::Archive => &[
                    &[(2, 3), (16, 3), (16, 6), (2, 6), (2, 3)],
                    &[(3, 6), (3, 15), (15, 15), (15, 6)],
                    &[(7, 9), (11, 9)],
                ],
                Icon::Trash => &[
                    &[(3, 5), (15, 5)],
                    &[(7, 5), (7, 3), (11, 3), (11, 5)],
                    &[(4, 5), (5, 15), (13, 15), (14, 5)],
                    &[(9, 8), (9, 12)],
                ],
                Icon::Pin => &[
                    &[
                        (7, 3),
                        (15, 3),
                        (15, 5),
                        (13, 6),
                        (13, 9),
                        (15, 11),
                        (15, 12),
                        (7, 12),
                        (7, 11),
                        (9, 9),
                        (9, 6),
                        (7, 5),
                        (7, 3),
                    ],
                    &[(11, 12), (11, 16)],
                ],
                Icon::Settings => &[
                    &[(1, 5), (4, 5)],
                    &[(9, 5), (17, 5)],
                    &[(4, 3), (8, 3), (8, 7), (4, 7), (4, 3)],
                    &[(1, 13), (10, 13)],
                    &[(14, 13), (17, 13)],
                    &[(10, 11), (14, 11), (14, 15), (10, 15), (10, 11)],
                ],
                Icon::More => &[&[(2, 9), (5, 9)], &[(8, 9), (11, 9)], &[(14, 9), (17, 9)]],
                Icon::Terminal => &[
                    &[(1, 3), (17, 3), (17, 15), (1, 15), (1, 3)],
                    &[(4, 6), (7, 9), (4, 12)],
                    &[(9, 12), (14, 12)],
                ],
                Icon::Stop => &[&[(4, 4), (14, 4), (14, 14), (4, 14), (4, 4)]],
                Icon::Expand => &[
                    &[(2, 8), (2, 3), (7, 3)],
                    &[(11, 3), (16, 3), (16, 8)],
                    &[(2, 11), (2, 15), (7, 15)],
                    &[(11, 15), (16, 15), (16, 11)],
                ],
                Icon::Location => &[
                    &[(7, 3), (5, 15)],
                    &[(13, 3), (11, 15)],
                    &[(3, 7), (16, 7)],
                    &[(2, 11), (15, 11)],
                ],
                Icon::Back => &[&[(8, 4), (3, 9), (8, 14)], &[(3, 9), (15, 9)]],
                Icon::Forward => &[&[(10, 4), (15, 9), (10, 14)], &[(3, 9), (15, 9)]],
                Icon::Right => &[&[(7, 4), (12, 9), (7, 14)]],
                Icon::Down => &[&[(4, 7), (9, 12), (14, 7)]],
                Icon::Folder => &[
                    &[(2, 14), (2, 3), (7, 3), (9, 5), (15, 5), (15, 7)],
                    &[(2, 14), (4, 7), (16, 7), (14, 14), (2, 14)],
                ],
                Icon::Note => &[
                    &[(9, 3), (3, 3), (3, 15), (15, 15), (15, 9)],
                    &[(7, 11), (8, 8), (14, 2), (16, 4), (10, 10), (7, 11)],
                ],
                Icon::Sidebar => &[
                    &[(2, 3), (16, 3), (16, 15), (2, 15), (2, 3)],
                    &[(7, 3), (7, 15)],
                ],
                Icon::File => &[
                    &[(4, 2), (10, 2), (14, 6), (14, 16), (4, 16), (4, 2)],
                    &[(10, 2), (10, 6), (14, 6)],
                    &[(6, 9), (12, 9)],
                    &[(6, 12), (10, 12)],
                ],
                Icon::Reload => &[
                    &[
                        (15, 7),
                        (12, 4),
                        (8, 3),
                        (5, 4),
                        (3, 7),
                        (3, 11),
                        (6, 14),
                        (10, 15),
                        (14, 13),
                        (15, 11),
                    ],
                    &[(15, 3), (15, 7), (11, 7)],
                ],
                Icon::Up => &[&[(4, 8), (9, 3), (14, 8)], &[(9, 3), (9, 15)]],
                Icon::Diff => &[
                    &[(2, 5), (8, 5)],
                    &[(5, 2), (5, 8)],
                    &[(2, 15), (16, 3)],
                    &[(10, 13), (16, 13)],
                ],
                Icon::Copy => &[
                    &[(6, 6), (15, 6), (15, 16), (6, 16), (6, 6)],
                    &[(3, 12), (3, 2), (12, 2), (12, 4)],
                ],
                Icon::Save => &[
                    &[(3, 3), (12, 3), (15, 6), (15, 15), (3, 15), (3, 3)],
                    &[(6, 15), (6, 10), (12, 10), (12, 15)],
                    &[(6, 3), (6, 7), (11, 7), (11, 3)],
                ],
                Icon::Pen => &[
                    &[(3, 15), (4, 11), (13, 2), (16, 5), (7, 14), (3, 15)],
                    &[(11, 4), (14, 7)],
                ],
                Icon::Reveal => &[
                    &[(9, 3), (15, 3), (15, 9)],
                    &[(15, 3), (7, 11)],
                    &[(6, 4), (3, 4), (3, 15), (14, 15), (14, 12)],
                ],
                Icon::Moon => &[&[
                    (10, 2),
                    (6, 3),
                    (3, 6),
                    (3, 11),
                    (6, 14),
                    (10, 15),
                    (14, 13),
                    (16, 9),
                    (13, 10),
                    (10, 9),
                    (8, 6),
                    (10, 2),
                ]],
            };
            let mut path = PathBuilder::stroke(px(1.25));
            let at = |(x, y): (i8, i8)| bounds.origin + point(px(x as f32), px(y as f32));
            for line in lines {
                path.move_to(at(line[0]));
                for &p in &line[1..] {
                    path.line_to(at(p));
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, ICON)
            }
        },
    )
    .size(px(18.))
    .flex_shrink_0()
}

// A button as it looks and reads, before it does anything.
fn face(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    glyph: impl Into<Option<Icon>>,
    fill: Option<Fill>,
) -> Stateful<Div> {
    let label = label.into();
    let id = id.into();
    let control = row();
    #[cfg(feature = "navigation-trial")]
    let control = control.on_children_prepainted(runner::watch(id.clone()));
    control
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .focusable()
        .tab_stop(true)
        .border_2()
        .border_color(CLEAR)
        .focus_visible(|s| s.border_color(FOCUS_RING))
        .gap(px(8.))
        .h(px(32.))
        .px(px(7.))
        .rounded(px(7.))
        .flex_shrink_0()
        .cursor_pointer()
        .hover(move |s| s.bg(fill.map_or(SURFACE_HOVER, |fill| fill.hover)))
        .active(move |s| s.bg(fill.map_or(SURFACE_ACTIVE, |fill| fill.press)))
        .when_some(fill, |s, fill| {
            s.bg(fill.rest)
                .text_color(fill.text)
                .font_weight(FontWeight::MEDIUM)
        })
        .when_some(glyph.into(), |s, glyph| s.child(icon(glyph)))
        .when(!label.is_empty(), |d| {
            d.child(div().min_w_0().truncate().child(label))
        })
}
fn button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    glyph: impl Into<Option<Icon>>,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    button_in(None, id, label, glyph, cmd, cx)
}

fn button_in(
    fill: impl Into<Option<Fill>>,
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    glyph: impl Into<Option<Icon>>,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    face(id, label, glyph, fill.into()).on_click(cx.listener(
        move |app, event: &gpui::ClickEvent, window, cx| {
            // Review and Apply occupy the same space after a repaint.
            if event.click_count() > 1
                && matches!(
                    cmd,
                    Command::DecideAction(..)
                        | Command::AllowInChat(..)
                        | Command::ReviewAction(..)
                        | Command::Stop
                        | Command::ProjectEdit(crate::picker::search::replace::Action::Apply(_))
                        | Command::NewTerminal(..)
                        | Command::CloseTerminal(_)
                        | Command::Restart(_)
                        | Command::Interrupt(_)
                        | Command::PullRequest(_)
                )
            {
                return;
            }
            app.act(cmd.clone(), window, cx)
        },
    ))
}
// A small button inside a row that does something itself.
fn row_action(
    id: &'static str,
    label: String,
    glyph: Icon,
    cmd: Command,
    cx: &mut Context<Axio>,
) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .h(px(24.))
        .px(px(4.))
        .flex_shrink_0()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(SURFACE_ACTIVE))
        .child(icon(glyph))
        // Keep the press away from the row, which would open the file.
        .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |app, _, window, cx| {
            cx.stop_propagation();
            app.act(cmd.clone(), window, cx);
        }))
}

fn search_filters(r: Div, options: find::Options, short: bool, cx: &mut Context<Axio>) -> Div {
    let on = |active| {
        if active {
            Toggled::True
        } else {
            Toggled::False
        }
    };
    let toggle =
        |id: &'static str, label, title: &'static str, active, cmd, cx: &mut Context<Axio>| {
            button(id, label, None, cmd, cx)
                .aria_label(title)
                .aria_toggled(on(active))
                .px(px(5.))
                .when(active, |b| {
                    b.bg(SURFACE_SELECTED)
                        .underline()
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
        };

    r.child(toggle(
        "match-case",
        if short { "Aa" } else { "Match case" },
        keys::hint("Match case (⇧⌘C)", "Match case (Ctrl+Shift+C)"),
        options.match_case,
        Command::MatchCase,
        cx,
    ))
    .child(toggle(
        "whole-word",
        if short { "Word" } else { "Whole word" },
        keys::hint("Whole word (⇧⌘B)", "Whole word (Ctrl+Shift+B)"),
        options.whole_word,
        Command::WholeWord,
        cx,
    ))
}
// The edge of a text input. The ring is a pixel wider than the resting edge
// and the padding gives that pixel back, so nothing moves when focus arrives.
fn input(padding: f32, focused: bool) -> Div {
    let d = column().bg(SURFACE_INPUT);
    if focused {
        d.border_2().border_color(FOCUS_RING).p(px(padding - 1.))
    } else {
        d.border_1().border_color(BORDER_STRONG).p(px(padding))
    }
}
fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}
fn tab_titles(tabs: &[String]) -> Vec<String> {
    // Project paths always use '/'. Count component suffixes once for the
    // entire strip, including the case of a root file with the same name.
    let mut counts = std::collections::HashMap::new();
    for path in tabs {
        for (i, _) in path.match_indices('/') {
            *counts.entry(&path[i + 1..]).or_insert(0) += 1;
        }
        *counts.entry(path.as_str()).or_insert(0) += 1;
    }
    tabs.iter()
        .map(|path| {
            path.rmatch_indices('/')
                .map(|(i, _)| &path[i + 1..])
                .find(|s| counts[s] == 1)
                .unwrap_or(path)
                .to_owned()
        })
        .collect()
}

#[test]
fn only_matching_filenames_need_their_distinguishing_parent_folders() {
    let mut tabs = [
        "readme",
        "α/src/main.rs",
        "β/src/main.rs",
        "lib/main.rs",
        "main.rs",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(
        tab_titles(&tabs),
        [
            "readme",
            "α/src/main.rs",
            "β/src/main.rs",
            "lib/main.rs",
            "main.rs"
        ]
    );
    tabs.remove(1);
    assert_eq!(
        tab_titles(&tabs),
        ["readme", "src/main.rs", "lib/main.rs", "main.rs"]
    );
    tabs.truncate(2);
    assert_eq!(tab_titles(&tabs), ["readme", "main.rs"]);
}

// Show enough of a checkout path to distinguish same-named projects. A
// worktree listed under its project has that project's name and its branch.
pub(super) fn project_label(projects: &[Project], index: usize) -> String {
    if let Some(branch) = group::branch(projects, index) {
        let home = project_label(projects, group::home(projects, index));
        return format!("{home} · {}", group::short(branch, 60));
    }
    let root = &projects[index].root;
    for parent in root.ancestors().skip(1) {
        let suffix = root.strip_prefix(parent).unwrap();
        if !projects.iter().enumerate().any(|(i, p)| {
            i != index && p.root.ends_with(suffix) && group::branch(projects, i).is_none()
        }) {
            return suffix.to_string_lossy().into_owned();
        }
    }
    root.display().to_string()
}

fn drag() -> Div {
    row()
        .min_w_0()
        .flex_1()
        .h_full()
        .window_control_area(WindowControlArea::Drag)
}

impl Axio {
    fn head(&self, height: gpui::Pixels, cx: &mut Context<Self>) -> Div {
        row()
            .flex_shrink_0()
            .h(height)
            .border_b_1()
            .border_color(BORDER_SUBTLE)
            .px(px(11.))
            .gap(px(4.))
            .when(!self.sidebar, |h| {
                h.pl(px(82.)).child(
                    button("reopen", "", Icon::Sidebar, Command::Sidebar, cx)
                        .aria_label("Show sidebar"),
                )
            })
    }

    fn page_head(&self, open: &page::Open, height: gpui::Pixels, cx: &mut Context<Self>) -> Div {
        let title = open.page.title();
        self.head(height, cx)
            .child(
                drag().pl(px(6.)).child(
                    div()
                        .id("page-title")
                        .role(Role::Heading)
                        .aria_level(1)
                        .aria_label(title)
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                ),
            )
            .child(match open.page {
                Page::Activity => button(
                    "page-search",
                    "Search…",
                    Icon::Search,
                    Command::ActivityFilter(crate::picker::Filter::All),
                    cx,
                )
                .aria_label("Search and filter activity"),
            })
            .child(
                button("page-close", "", Icon::Close, Command::Close, cx)
                    .aria_label(format!("Close {title}")),
            )
    }

    fn draft(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.project();
        let action = if self.index == 0 {
            button(
                "choose",
                if p.chat().note.is_empty() {
                    "Open project"
                } else {
                    "Move draft to project…"
                },
                Icon::Folder,
                Command::Pick,
                cx,
            )
        } else {
            button(
                "show",
                keys::hint("Show in Finder", "Show project folder"),
                Icon::Reveal,
                Command::Reveal,
                cx,
            )
        };
        let text = div().w_full().h(px(88.)).child(self.editor.view.clone());
        let text = self.agent_prompt(text, false, cx);
        let actions = row()
            .px(px(5.))
            .pb(px(4.))
            .gap(px(8.))
            .child(action)
            .child(div().flex_1())
            .child(if p.chat().note.is_empty() {
                muted("Local draft").mr(px(10.)).into_any_element()
            } else {
                button_in(
                    PRIMARY,
                    "write",
                    "Save draft…",
                    Icon::Save,
                    Command::Save,
                    cx,
                )
                .into_any_element()
            });
        let actions = self.dictation_row(actions, cx);
        column()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .px(px(26.))
            .child(mark(48.))
            .child(
                div()
                    .text_size(type_size(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .mt(px(18.))
                    .mb(px(32.))
                    .child(if self.index == 0 {
                        "What should we work on?"
                    } else {
                        "What’s the next change?"
                    }),
            )
            .child(
                input(6., self.editor.focused(window, cx))
                    .w_full()
                    .max_w(px(728.))
                    .rounded(px(16.))
                    .gap(px(4.))
                    .child(text)
                    .child(actions),
            )
            .child(
                row()
                    .mt(px(14.))
                    .gap(px(8.))
                    .max_w_full()
                    .flex_wrap()
                    .justify_center()
                    .text_color(TEXT_SECONDARY)
                    .when(self.index == 0 && p.chat().note.is_empty(), |s| {
                        s.when_some(self.recent.first(), |s, e| {
                            let suffix = e
                                .path
                                .ancestors()
                                .skip(1)
                                .filter_map(|parent| e.path.strip_prefix(parent).ok())
                                .find(|suffix| {
                                    !self
                                        .recent
                                        .iter()
                                        .skip(1)
                                        .any(|other| other.path.ends_with(suffix))
                                })
                                .unwrap_or(&e.path);
                            let label = format!("Resume {}", suffix.display());
                            s.child(
                                button(
                                    "resume-project",
                                    label,
                                    Icon::History,
                                    Command::Resume(e.clone()),
                                    cx,
                                )
                                .min_w_0()
                                .max_w(px(252.))
                                .bg(SURFACE_TINT)
                                .aria_label(format!("Resume {}", e.path.display())),
                            )
                            .when(self.recent.len() > 1, |s| {
                                s.child(button(
                                    "all-recent",
                                    "All recent…",
                                    Icon::Folder,
                                    Command::RecentProjects,
                                    cx,
                                ))
                            })
                        })
                    })
                    .when(self.index == 0 && self.absent_projects() > 0, |s| {
                        s.child(button(
                            "reopen",
                            format!("Open again ({})", self.absent_projects()),
                            Icon::History,
                            Command::Reopen,
                            cx,
                        ))
                    })
                    .when(
                        self.index == 0 && self.place.is_none() && !self.place_unavailable,
                        |s| {
                            s.child(button(
                                "keep-place",
                                "Open where I left off…",
                                Icon::History,
                                Command::KeepPlace,
                                cx,
                            ))
                        },
                    )
                    .when(self.index == 0 && self.sample.is_some(), |s| {
                        s.child(button(
                            "try",
                            "Try Nocturne",
                            Icon::Moon,
                            Command::Sample,
                            cx,
                        ))
                    })
                    .when(self.index != 0, |s| {
                        s.child(muted("Pick a file in the sidebar to edit it."))
                    }),
            )
            .into_any_element()
    }
    fn file_tabs(&self, cx: &mut Context<Self>) -> Div {
        let p = self.project();
        let mut strip = row()
            .id("file-tabs")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll)
            .gap(px(3.));
        for (i, (path, title)) in p.tabs.iter().zip(tab_titles(&p.tabs)).enumerate() {
            let current = Some(path) == p.active.as_ref();
            let dirty = p.buffers[path].dirty();
            let label = if dirty {
                format!("{path}, unsaved")
            } else {
                path.clone()
            };
            strip = strip.child(
                button(
                    ("file-tab", i),
                    title,
                    Icon::File,
                    Command::File(path.clone()),
                    cx,
                )
                .max_w(px(174.))
                .aria_label(label)
                .aria_selected(current)
                .when(current, |s| {
                    s.bg(SURFACE_SELECTED).font_weight(FontWeight::MEDIUM)
                })
                .when(!current, |s| s.text_color(TEXT_SECONDARY))
                .when(dirty, |s| s.child(dot(STATUS_INFO_FG))),
            );
        }
        row()
            .h(px(40.))
            .flex_shrink_0()
            .gap(px(4.))
            .px(px(7.))
            .bg(SURFACE_PANEL)
            .child(strip)
            .child(
                button(
                    "close-file",
                    "Close file",
                    Icon::Close,
                    Command::CloseFile,
                    cx,
                )
                .aria_label(format!(
                    "Close file {}",
                    p.active.as_deref().unwrap_or_default()
                )),
            )
    }

    fn file(&self, width: gpui::Pixels, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        macro_rules! line_action {
            ($key:ty, $action:ident) => {
                cx.listener(|app, _: &$key, window, cx| {
                    if let Some(target) = app.line_target() {
                        app.act(
                            Command::EditLines(project::lines::Action::$action, target),
                            window,
                            cx,
                        );
                    } else {
                        cx.propagate();
                    }
                })
            };
        }
        let b = self.project().current().unwrap();
        let status = row();
        #[cfg(feature = "window-trial")]
        let status = status.on_children_prepainted(window_trial::editor::measure_status);
        let actions = row();
        #[cfg(feature = "window-trial")]
        let actions = actions.on_children_prepainted(window_trial::editor::measure_file_actions);
        // Leave room for the labels first. At higher zoom even the widest
        // button must fit without squeezing Save outside the pane.
        let show_icons = width >= px(184. + 210. * self.text_size.factor());
        let action = |id: &'static str, label: &'static str, glyph, cmd, cx: &mut Context<Self>| {
            button(id, label, show_icons.then_some(glyph), cmd, cx)
                .when(!show_icons, |s| s.px(px(4.)))
        };
        let info = if self.project().review {
            if b.dirty() {
                "Reviewing edits"
            } else {
                "No edits to review"
            }
        } else if b.dirty() {
            "Unsaved edits"
        } else {
            "Unmodified"
        };
        column()
            .flex_1()
            .w_full()
            .bg(SURFACE_SUNKEN)
            .when_some(b.conflict.as_ref(), |d, state| {
                d.child(
                    div()
                        .bg(STATUS_WARNING_BG)
                        .text_color(STATUS_WARNING_FG)
                        .px(px(12.))
                        .py(px(7.))
                        .flex_shrink_0()
                        .child(match state {
                            project::Conflict::Unavailable => {
                                "File unavailable. Save a copy to keep this buffer."
                            }
                            project::Conflict::Changed(_) if self.project().review => {
                                "Comparing with the changed file on disk."
                            }
                            project::Conflict::Changed(_) => {
                                "Changed on disk. Review, save a copy or reload."
                            }
                        })
                        .when(matches!(state, project::Conflict::Unavailable), |s| {
                            s.child(
                                button(
                                    "resolve-unavailable",
                                    "Resolve…",
                                    Icon::File,
                                    Command::ResolveUnavailable(
                                        self.index,
                                        self.project().active.clone().unwrap(),
                                    ),
                                    cx,
                                )
                                .aria_label("Recreate the missing file or discard this tab"),
                            )
                        })
                        .when(
                            !self.project().review
                                && b.dirty()
                                && b.recovered_base.is_none()
                                && matches!(state, project::Conflict::Changed(_)),
                            |s| {
                                s.child(
                                    button(
                                        "combine",
                                        "Combine separate edits",
                                        Icon::Diff,
                                        Command::CombineEdits(
                                            self.index,
                                            self.project().active.clone().unwrap(),
                                        ),
                                        cx,
                                    )
                                    .bg(SURFACE_INPUT)
                                    .aria_label(
                                        "Combine separate edits in the editor without saving",
                                    ),
                                )
                            },
                        ),
                )
            })
            .when(self.project().tabs.len() > 1, |d| {
                d.child(self.file_tabs(cx))
            })
            .when_some(
                self.project().results.as_ref().filter(|r| {
                    self.find == Some(find::Surface::Document)
                        && !self.project().review
                        && self.project().active.as_deref() == Some(r.path())
                        && self.find_box.text() == r.query
                }),
                |d, results| {
                    d.child(
                        row()
                            .px(px(7.))
                            .gap(px(4.))
                            .h(px(36.))
                            .flex_shrink_0()
                            .bg(SURFACE_RAISED)
                            .child(
                                button(
                                    "show-results",
                                    format!("Project results · {}", results.label()),
                                    Icon::Search,
                                    Command::ProjectSearch,
                                    cx,
                                )
                                .min_w_0()
                                .flex_shrink(1.),
                            )
                            .child(div().flex_1())
                            .child(
                                button(
                                    "previous-result",
                                    "",
                                    Icon::Up,
                                    Command::PreviousResult,
                                    cx,
                                )
                                .aria_label("Previous project result, Shift F4"),
                            )
                            .child(
                                button("next-result", "F4", Icon::Down, Command::NextResult, cx)
                                    .aria_label("Next project result, F4"),
                            ),
                    )
                },
            )
            .child(
                actions
                    .flex_wrap()
                    .min_h(px(48.))
                    .py(px(6.))
                    .px(px(7.))
                    .gap(px(3.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(BORDER_DEFAULT)
                    .child(if self.project().review {
                        action("edit", "Edit", Icon::Pen, Command::Review, cx)
                    } else {
                        action("review", "Review", Icon::Diff, Command::Review, cx)
                    })
                    .child(div().flex_1())
                    .child(action(
                        "reload-file",
                        "Reload",
                        Icon::Reload,
                        Command::Reload,
                        cx,
                    ))
                    .child(action(
                        "copy",
                        "Save copy…",
                        Icon::Copy,
                        Command::CopyTo,
                        cx,
                    ))
                    .when(b.dirty() && b.conflict.is_none(), |s| {
                        let glyph = show_icons.then_some(Icon::Save);
                        s.child(
                            button_in(PRIMARY, "save", "Save", glyph, Command::Save, cx)
                                .when(!show_icons, |s| s.px(px(4.))),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    // Tab indents a file being edited. A review is read-only,
                    // so there it moves focus like anywhere else.
                    .key_context(
                        match (
                            self.project().review,
                            self.find == Some(find::Surface::Document),
                        ) {
                            (false, false) => "FileEditor",
                            (false, true) => "FileEditor DocumentFind",
                            (true, false) => "FileReview",
                            (true, true) => "FileReview DocumentFind",
                        },
                    )
                    .on_action(line_action!(MoveLinesUp, Up))
                    .on_action(line_action!(MoveLinesDown, Down))
                    .on_action(line_action!(DuplicateLines, Duplicate))
                    .on_action(line_action!(ToggleLineComment, Comment))
                    .border_2()
                    .border_color(if self.document.focused(window, cx) {
                        FOCUS_RING
                    } else {
                        CLEAR
                    })
                    .child(self.document.view.clone()),
            )
            .child(
                status
                    .flex_shrink_0()
                    .h(px(36.))
                    .border_t_1()
                    .border_color(BORDER_DEFAULT)
                    .px(px(18.))
                    .gap(px(8.))
                    .when(!show_icons, |s| s.px(px(8.)).gap(px(4.)))
                    .child(dot(if b.dirty() {
                        STATUS_INFO_FG
                    } else {
                        STATUS_NEUTRAL_FG
                    }))
                    .when(
                        !self.project().review && self.document.selection().is_some(),
                        |s| {
                            s.child(
                                button(
                                    "add-selection",
                                    "Add selection",
                                    Icon::Chat,
                                    Command::AddSelection,
                                    cx,
                                )
                                .aria_label("Add selected file text to the draft"),
                            )
                        },
                    )
                    .when(
                        self.project().review || self.document.selection().is_none(),
                        |s| s.child(muted(info).truncate()),
                    )
                    .child(div().flex_1())
                    .child({
                        let (line, column) = (self.document.line(), self.document.column());
                        let at = format!("Ln {line}, Col {column}");
                        let label = if show_icons {
                            at.clone()
                        } else {
                            format!("{line}:{column}")
                        };
                        if self.project().review {
                            muted(label).into_any_element()
                        } else {
                            button(
                                "go-to-line",
                                label,
                                show_icons.then_some(Icon::Location),
                                Command::GoToLine,
                                cx,
                            )
                            .aria_label(format!("Go to line and column, {at}"))
                            .text_size(type_size(12.))
                            .px(px(3.))
                            .into_any_element()
                        }
                    })
                    .child(muted("UTF-8")),
            )
            .into_any_element()
    }
}

impl Render for Axio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() || !self.project_composer() {
            self.file_offer.take();
        }
        if self.shows_chat(window) {
            self.project_mut().chat_mut().unread = false;
        }
        // From this frame on nobody sees them.
        let shown = (self.index, self.project().selected);
        group::drop_rights(&mut self.projects, shown);
        self.show_waiting(window, cx);
        self.watch_agents(window, cx);
        self.await_click(window, cx);
        self.await_offer(window, cx);
        let scale = self.text_size.factor();
        window.set_rem_size(px(16.) * scale);
        self.sync_transcript();
        let viewport = window.viewport_size();
        let width = sidebar_width(self.sidebar_width, viewport.width);
        let area = viewport.width - if self.sidebar { width } else { px(0.) } - px(46.);
        let space = area + px(30.);
        let dock_size = dock_width(self.dock_width, space);
        let split = self.project().dock.is_some() && dock_size.is_some();
        let chat_visible = self.project().dock.is_none() || split;
        let chat_width = space - dock_size.filter(|_| split).unwrap_or_default();
        let prompt = if self.index == 0 || self.work().expanded {
            (px(0.), px(0.))
        } else {
            self.editor.prompt_height()
        };
        let mut rows = Rows {
            find: self.find.is_some(),
            replace: self.replacement.is_some(),
            tools: self.manage && self.index != 0,
            queue: self.index != 0 && !self.work().expanded && self.queue_row(),
            pictures: self.index != 0
                && !self.work().expanded
                && !self.project().chat().pictures.is_empty(),
            problem: self.notice.problem.is_some(),
            notice: !self.notice.text.is_empty(),
            question: px(0.),
        };
        let composer =
            chat_visible && self.index != 0 && !self.work().expanded && self.page.is_none();
        let card = self.question(chat_width, cx).filter(|(_, height)| {
            let rows = Rows {
                question: *height,
                ..rows
            };
            composer && Fit::takes_question(viewport.height, self.work().panel, prompt.1, rows)
        });
        rows.question = card.as_ref().map_or(px(0.), |(_, height)| *height);
        let card = card.map(|(card, _)| card);
        let whole = composer && self.picker.is_none() && in_front(window);
        let asked = self.project().chat().agent.pending_review();
        let asked = asked
            .filter(|(_, r)| whole && (r.open || card.is_some()))
            .map(|(turn, r)| {
                let folder = project_label(&self.projects, self.index);
                let text = format!("{}\n{folder}\n{}\n{}", r.open, r.path, r.preview);
                (turn, r.request, text)
            });
        question::Shown::note(&mut self.asked, asked, std::time::Instant::now());
        let fit = Fit::new(
            viewport.height,
            self.work().panel,
            self.work().expanded,
            prompt.1,
            rows,
        );
        let extra = fit.extra(rows);
        let (editor_height, term_height) = chat_layout(
            viewport.height,
            self.work().panel,
            self.work().expanded,
            (extra, fit.said(rows)),
            prompt,
            self.terminal_height,
        );
        if self.work().panel && self.output.is_none() {
            self.resize_terminals(area, term_height, terminal_cell(cx, scale));
        }
        let p = self.project();
        let on = |on: bool| if on { Toggled::True } else { Toggled::False };
        let title = if self.index == 0 {
            "Scratchpad".into()
        } else {
            p.chat().label()
        };
        let mut head = self.head(fit.head, cx).child(
            drag()
                .pl(px(6.))
                .gap(px(7.))
                // New chats all have the same title.
                .when(self.index != 0 && area >= px(580.) * scale, |s| {
                    let project = project_label(&self.projects, self.index);
                    s.child(muted(project).flex_shrink_0().max_w(px(200.)).truncate())
                        .child(muted("/"))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                ),
        );
        if self.index != 0 {
            head = head
                .child(
                    button("manage", "", Icon::More, Command::Manage, cx)
                        .aria_label("Chat options")
                        .aria_expanded(self.manage)
                        .aria_toggled(on(self.manage))
                        .when(self.manage, |s| s.bg(SURFACE_SELECTED)),
                )
                .when(p.work.expanded, |s| {
                    s.child(
                        button("chat", "", Icon::Chat, Command::Draft, cx)
                            .aria_label("Return to chat"),
                    )
                })
                .when(
                    p.chat().agent.running() && (!chat_visible || p.work.expanded),
                    |s| {
                        s.child(button_in(
                            DANGER,
                            "stop-head",
                            "Stop",
                            Icon::Stop,
                            Command::Stop,
                            cx,
                        ))
                    },
                )
                .child(
                    button("files", "Files", Icon::Folder, Command::Files, cx)
                        .aria_toggled(on(matches!(p.dock, Some(Dock::Files | Dock::Editor))))
                        .when(matches!(p.dock, Some(Dock::Files | Dock::Editor)), |s| {
                            s.bg(SURFACE_SELECTED)
                        })
                        .when(p.buffers.values().any(project::Buffer::dirty), |s| {
                            s.child(dot(STATUS_INFO_FG))
                        }),
                )
                .child(
                    button("changes", "Changes", Icon::Diff, Command::Changes, cx)
                        .aria_toggled(on(p.dock == Some(Dock::Changes)))
                        .when(p.dock == Some(Dock::Changes), |s| s.bg(SURFACE_SELECTED)),
                );
        }
        head = head.child(
            button(
                "terminal",
                "Terminal",
                Icon::Terminal,
                Command::Terminal,
                cx,
            )
            .aria_toggled(on(p.work.panel))
            .when(p.work.panel, |s| s.bg(SURFACE_SELECTED))
            .when(!p.work.panel && p.work.terminals.running(), |s| {
                s.child(dot(STATUS_SUCCESS_FG))
            }),
        );
        let tools = row()
            .flex_shrink_0()
            .h(fit.tools)
            .px(px(12.))
            .gap(px(3.))
            .bg(SURFACE_RAISED)
            .child(button(
                "pin",
                if p.chat().pinned { "Unpin" } else { "Pin" },
                Icon::Pin,
                Command::Pin,
                cx,
            ))
            .child(button("rename", "Rename", Icon::Pen, Command::Rename, cx))
            .when(area >= px(580.) * scale && self.can_move_draft(), |s| {
                s.child(
                    button(
                        "move-draft",
                        "Move draft…",
                        Icon::Chat,
                        Command::MoveDraft,
                        cx,
                    )
                    .aria_label("Move draft to another chat"),
                )
            })
            .when(!p.chat().agent.running(), |s| {
                s.child(button(
                    "archive",
                    "Archive",
                    Icon::Archive,
                    Command::Archive,
                    cx,
                ))
            })
            .when(
                area >= px(500.) * scale
                    && !p.chat().agent.running()
                    && p.chat().agent.session.is_some(),
                |s| {
                    s.child(
                        button(
                            "delete-chat",
                            "Delete…",
                            Icon::Trash,
                            Command::DeleteChat,
                            cx,
                        )
                        .aria_label("Delete chat for good"),
                    )
                },
            )
            .child(div().flex_1())
            .when(p.chat().agent.session.is_some(), |s| {
                s.child(
                    button("copy-id", "Copy ID", Icon::Copy, Command::CopySession, cx)
                        .aria_label("Copy session ID"),
                )
            })
            .when(p.chat().agent.session.is_none(), |s| {
                s.child(muted("This window").truncate())
            });
        // Beside the composer a message takes its height from the conversation.
        // The buttons stay where they are, also for a second press.
        let near = composer && self.picker.is_none();
        let mut said = Some(self.messages(&fit, near, cx));
        // Stretch the columns to the row and clip them. Centring let a tall
        // transcript grow past both edges, over the header and the terminal.
        let content = div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .overflow_hidden()
            .when(chat_visible, |s| {
                s.child(if self.index == 0 {
                    self.draft(window, cx)
                } else {
                    let room = viewport.height
                        - px(CHROME + PROMPT_CHROME)
                        - extra
                        - term_height
                        - editor_height;
                    self.conversation(
                        editor_height,
                        size(chat_width, room),
                        (fit.margin, fit.pictures),
                        (card.as_ref(), said.take_if(|_| near)),
                        window,
                        cx,
                    )
                })
            })
            .when(split, |s| s.child(dock::divider(cx)))
            .when(p.dock.is_some(), |s| {
                s.child(self.dock(dock_size, space, window, cx))
            });
        let mut grid = None;
        let open = self.page.as_ref();
        if let Some(open) = open {
            head = self.page_head(open, fit.head, cx);
        }
        let page = column()
            .flex_1()
            .h_full()
            .bg(SURFACE_PANEL)
            .overflow_hidden()
            .rounded(px(12.))
            .border_1()
            .border_color(BORDER_SUBTLE)
            .when(open.is_some(), |s| s.key_context("Page"))
            .child(head)
            .when_some(self.find, |s, surface| {
                let name = match surface {
                    find::Surface::Document if p.review => "Review",
                    find::Surface::Document => "File",
                    find::Surface::Terminal => "Output",
                    _ if self.find_pages().is_some() && self.page_find.indexed() => "All pages",
                    _ if self.find_pages().is_some() => "This page",
                    _ => "Conversation",
                };
                let document = surface == find::Surface::Document;
                let short = area < px(if document { 770. } else { 560. }) * scale;
                let tight = document && area < px(430.) * scale;
                let controls = row()
                    .h(fit.row)
                    .flex_shrink_0()
                    .px(px(if tight { 6. } else { 10. }))
                    .gap(px(if tight { 3. } else { 6. }))
                    .bg(SURFACE_RAISED)
                    .when(document, |r| r.key_context("DocumentFind"))
                    .when(!tight, |r| r.child(muted(name)))
                    .child(
                        div()
                            .key_context(if surface == find::Surface::Terminal {
                                "FindBar TerminalFind"
                            } else {
                                "FindBar"
                            })
                            .flex_1()
                            .min_w_0()
                            .h(px(30.))
                            .child(self.find_box.view.clone()),
                    )
                    .when(document, |r| {
                        search_filters(r, self.document_search, short, cx)
                    })
                    .child(
                        muted(if tight {
                            self.find_count.replace(" of ", "/")
                        } else {
                            self.find_count.clone()
                        })
                        .id("find-count")
                        .role(Role::Status)
                        .aria_label(self.find_count.clone())
                        .flex_shrink_0(),
                    )
                    .when(document && !p.review && self.replacement.is_none(), |s| {
                        s.child(
                            button("show-replace", "", Icon::Pen, Command::ShowReplace, cx)
                                .when(tight, |b| b.px(px(3.)))
                                .aria_label("Find and replace in file"),
                        )
                    })
                    .child(
                        button(
                            "find-prev",
                            if short { "" } else { "Previous" },
                            Icon::Up,
                            Command::FindPrevious,
                            cx,
                        )
                        .when(tight, |b| b.px(px(3.)))
                        .aria_label("Previous match"),
                    )
                    .child(
                        button(
                            "find-next",
                            if short { "" } else { "Next" },
                            Icon::Down,
                            Command::FindNext,
                            cx,
                        )
                        .when(tight, |b| b.px(px(3.)))
                        .aria_label("Next match"),
                    )
                    .child(
                        button(
                            "find-close",
                            if short { "" } else { "Done" },
                            Icon::Close,
                            Command::CloseFind,
                            cx,
                        )
                        .when(tight, |b| b.px(px(3.)))
                        .aria_label("Close Find"),
                    );
                #[cfg(feature = "navigation-trial")]
                let controls = controls.when(document, |r| {
                    r.on_children_prepainted(move |items, w, _| {
                        runner::measure_find(items, usize::from(!tight), w)
                    })
                });
                s.child(controls)
            })
            .when_some(self.replacement.as_ref(), |s, field| {
                s.child(
                    row()
                        .h(fit.row)
                        .flex_shrink_0()
                        .px(px(10.))
                        .gap(px(6.))
                        .bg(SURFACE_RAISED)
                        .child(
                            div()
                                .key_context("ReplaceBar DocumentFind")
                                .flex_1()
                                .min_w_0()
                                .h(px(30.))
                                .child(field.view.clone()),
                        )
                        .child(button(
                            "replace",
                            "Replace",
                            Icon::Pen,
                            Command::ReplaceOne,
                            cx,
                        ))
                        .child(button(
                            "replace-all",
                            "Replace all",
                            Icon::Pen,
                            Command::ReplaceAll,
                            cx,
                        )),
                )
            })
            .when(self.manage && self.index != 0, |s| s.child(tools))
            .when_some(self.picker.as_ref(), |d, picker| {
                d.child(self.picker_panel(picker, cx))
            })
            .when(!self.covered() && !p.work.expanded, |d| d.child(content))
            .when_some(open.filter(|_| self.picker.is_none()), |d, open| {
                d.child(match open.page {
                    Page::Activity => self.activity_page(open, window, cx),
                })
            })
            // Above the terminal, because the shell keeps Tab once it has focus.
            .children(said.as_mut().and_then(|said| said.problem.take()))
            .when(!self.covered() && p.work.panel, |d| {
                d.child(self.terminal_panel(term_height, area, window, cx, &mut grid))
            })
            .children(said.and_then(|said| said.notice));
        #[cfg(feature = "window-trial")]
        let page = page.on_children_prepainted(window_trial::interaction::measure_page);
        macro_rules! handle {
            ($action:ty,$cmd:ident) => {
                cx.listener(|app, _: &$action, window, cx| app.act(Command::$cmd, window, cx))
            };
        }
        question::followed(row())
            .size_full()
            .key_context("Axio")
            // The editor can own keyboard focus while the pointer is over the grid.
            .when_some(grid, |s, frame: std::rc::Rc<terminal_click::Frame>| {
                s.on_modifiers_changed(cx.listener(
                    move |app, e: &gpui::ModifiersChangedEvent, window, cx| {
                        if e.modifiers != gpui::Modifiers::secondary_key(cx) {
                            app.grid_press = None;
                        }
                        frame.hover(app, window.mouse_position(), e.modifiers, cx);
                    },
                ))
            })
            .bg(SURFACE_CANVAS)
            .text_color(TEXT_PRIMARY)
            .text_size(type_size(13.))
            .track_focus(&self.focus)
            .map(|view| {
                #[cfg(axio_appkit)]
                let view = view
                    .on_action(|_: &Undo, _, cx| editor::history(false, cx))
                    .on_action(|_: &Redo, _, cx| editor::history(true, cx));
                view
            })
            .on_action(handle!(ShowTerminal, Terminal))
            .on_action(cx.listener(|app, _: &AddOutput, window, cx| {
                app.act(Command::AddOutput(app.output_target(cx)), window, cx);
            }))
            .on_action(cx.listener(|app, _: &OpenOutput, window, cx| {
                app.act(Command::OpenOutput(app.output_target(cx)), window, cx);
            }))
            .on_action(handle!(TallerTerminal, TallerTerminal))
            .on_action(handle!(ShorterTerminal, ShorterTerminal))
            .on_action(handle!(ResetTerminal, ResetTerminal))
            .on_action(handle!(ShowFiles, Files))
            .on_action(handle!(ShowChanges, Changes))
            .on_action(handle!(FindChat, Search))
            .on_action(handle!(JumpLatest, Latest))
            .on_action(cx.listener(|app, _: &SubmitField, window, cx| {
                if app.input == Some(Field::Rename) {
                    app.act(Command::ApplyTitle, window, cx);
                } else if app.input == Some(Field::Search) && !app.archived {
                    let query = app.field.text();
                    if query.trim().is_empty() {
                        return;
                    }
                    let shown = (app.index, app.project().selected);
                    let first = group::homes(&app.projects).find_map(|home| {
                        let rows = group::rows(&app.projects, home, &query, false, shown);
                        rows.first().copied()
                    });
                    if let Some((i, n)) = first {
                        app.act(Command::Chat(i, n), window, cx);
                    } else if app.index != 0 {
                        let query = query.trim().to_lowercase();
                        let home = group::home(&app.projects, app.index);
                        let saved = group::saved(&app.projects, home, &query, false, app.index);
                        if let Some(&(i, row)) = saved.first() {
                            app.act(Command::Restore(i, row.id.clone()), window, cx);
                        } else {
                            app.act(Command::SearchSaved, window, cx);
                        }
                    }
                }
            }))
            .on_action(handle!(QuickOpen, QuickOpen))
            .on_action(handle!(SwitchWorktree, SwitchWorktree))
            .on_action(handle!(InsertPath, InsertPath))
            .on_action(handle!(ProjectSearch, ProjectSearch))
            .on_action(cx.listener(|app, _: &PreviewProjectReplace, window, cx| {
                app.request_replace(window, cx);
            }))
            .on_action(cx.listener(|app, _: &ApplyProjectReplace, window, cx| {
                if let Some(panel) = app.picker.as_ref().and_then(|p| p.preview.as_ref()) {
                    app.act(panel.review(), window, cx);
                }
            }))
            .on_action(handle!(NextResult, NextResult))
            .on_action(handle!(PreviousResult, PreviousResult))
            .on_action(handle!(Commands, Commands))
            .on_action(handle!(Settings, Settings))
            .on_action(handle!(Shortcuts, Shortcuts))
            .on_action(handle!(NewFile, NewFile))
            .on_action(handle!(NewFolder, NewFolder))
            .on_action(handle!(MoveFile, MoveFile))
            .on_action(handle!(DeleteFile, DeleteFile))
            .on_action(handle!(NextReview, NextReview))
            .on_action(handle!(NextUnread, NextUnread))
            .on_action(cx.listener(|app, _: &PickPrevious, window, cx| {
                app.update_picker(-1, window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|app, _: &PickNext, window, cx| {
                app.update_picker(1, window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(|app, _: &PickPageUp, window, cx| {
                app.page_picker(false, window, cx);
            }))
            .on_action(cx.listener(|app, _: &PickPageDown, window, cx| {
                app.page_picker(true, window, cx);
            }))
            .on_action(cx.listener(|app, _: &PickSelected, window, cx| {
                app.choose(window, cx);
            }))
            .on_action(cx.listener(|app, _: &PrioritizeFollowUp, window, cx| {
                app.update_picker(0, window, cx);
                if let Some(cmd) = app
                    .picker
                    .as_ref()
                    .and_then(crate::picker::Picker::prioritize)
                {
                    app.act(cmd, window, cx);
                }
            }))
            .on_action(cx.listener(|app, _: &RemoveFollowUp, window, cx| {
                app.update_picker(0, window, cx);
                if let Some(item) = app
                    .picker
                    .as_ref()
                    .and_then(crate::picker::Picker::selected_follow_up)
                {
                    app.act(Command::RemoveFollowUp(item), window, cx);
                }
            }))
            .on_action(handle!(ShowFind, ShowFind))
            .on_action(handle!(MatchCase, MatchCase))
            .on_action(handle!(WholeWord, WholeWord))
            .on_action(handle!(FindSelection, FindSelection))
            .on_action(handle!(ShowReplace, ShowReplace))
            .on_action(handle!(ReplaceOne, ReplaceOne))
            .on_action(handle!(FindNext, FindNext))
            .on_action(handle!(FindPrevious, FindPrevious))
            .on_action(handle!(CloseFind, CloseFind))
            .on_action(handle!(StartChat, NewChat))
            .on_action(handle!(CancelField, CancelField))
            .on_action(handle!(AskAgent, Ask))
            .on_action(handle!(StopAgent, Stop))
            .on_action(handle!(Open, Pick))
            .on_action(handle!(Save, Save))
            .on_action(handle!(SaveAll, SaveAll))
            .on_action(handle!(CloseOtherSaved, CloseOtherSaved))
            .on_action(handle!(CopyTo, CopyTo))
            .on_action(handle!(ActivityList, ActivityList))
            .on_action(handle!(DraftRecovery, DraftRecovery))
            .on_action(handle!(CloseProject, CloseProject))
            .on_action(handle!(RemoveProject, RemoveProject))
            .on_action(handle!(SaveDraft, SaveDraft))
            .on_action(handle!(RecoverDraft, RecoverDraft))
            .on_action(handle!(Recover, Recover))
            .on_action(handle!(GoToLine, GoToLine))
            .on_action(handle!(GoToSymbol, GoToSymbol))
            .on_action(handle!(LocationBack, LocationBack))
            .on_action(handle!(LocationForward, LocationForward))
            .on_action(handle!(NextFile, NextFile))
            .on_action(handle!(PreviousFile, PreviousFile))
            .on_action(handle!(CloseFile, CloseFile))
            .on_action(handle!(ReopenFile, ReopenFile))
            .on_action(handle!(Review, Review))
            .on_action(handle!(Reload, Reload))
            .on_action(handle!(FocusChat, Draft))
            .on_action(handle!(FocusFile, FocusFile))
            .on_action(cx.listener(|app, _: &FocusNext, window, cx| {
                app.act(Command::Step(true), window, cx)
            }))
            .on_action(cx.listener(|app, _: &FocusPrevious, window, cx| {
                app.act(Command::Step(false), window, cx)
            }))
            .on_action(cx.listener(|app, _: &NextRegion, window, cx| {
                app.act(Command::Region(true), window, cx)
            }))
            .on_action(cx.listener(|app, _: &PreviousRegion, window, cx| {
                app.act(Command::Region(false), window, cx)
            }))
            .on_action(handle!(Sidebar, Sidebar))
            .on_action(handle!(Close, Close))
            .on_action(handle!(CloseWindow, CloseWindow))
            .on_action(handle!(Quit, CloseWindow))
            .on_action(handle!(LargerText, LargerText))
            .on_action(handle!(SmallerText, SmallerText))
            .on_action(handle!(DefaultText, DefaultText))
            .on_action(handle!(Narrower, Narrower))
            .on_action(handle!(Wider, Wider))
            .when(self.sidebar, |s| {
                s.child(self.navigation(width, viewport.height < px(600.), window, cx))
                    .child(
                        div()
                            .id("sidebar-divider")
                            .w(px(6.))
                            .h_full()
                            .flex_shrink_0()
                            .cursor_col_resize()
                            .hover(|s| s.bg(SURFACE_GRIP))
                            .on_drag(ResizeSidebar, |_, _, _, cx| cx.new(|_| gpui::EmptyView))
                            .on_drag_move::<ResizeSidebar>(cx.listener(
                                |app, ev: &gpui::DragMoveEvent<ResizeSidebar>, window, cx| {
                                    app.sidebar_width = sidebar_width(
                                        ev.event.position.x + px(3.),
                                        window.viewport_size().width,
                                    );
                                    cx.notify();
                                },
                            )),
                    )
            })
            .child(
                row()
                    .h_full()
                    .min_w_0()
                    .flex_1()
                    .py(px(7.))
                    .pr(px(7.))
                    .when(!self.sidebar, |s| s.pl(px(7.)))
                    .child(page),
            )
    }
}

#[cfg(test)]
#[test]
fn sidebar_leaves_space_for_review_at_the_minimum_window_width() {
    assert_eq!(sidebar_width(px(410.), px(730.)), px(220.));
    assert_eq!(sidebar_width(px(36.), px(1080.)), px(198.));
    assert_eq!(sidebar_width(px(310.), px(950.)), px(310.));
    assert_eq!(sidebar_width(px(720.), px(1600.)), px(420.));
}

#[cfg(test)]
#[test]
fn terminal_leaves_the_composer_and_some_transcript_visible() {
    for height in [470., 560., 774., 1400.] {
        let terminal = terminal_height(px(height), false);
        let chat = px(height) - px(CHROME) - terminal;
        assert!(chat >= px(CHAT_MINIMUM), "{height}: chat is {chat:?}");
        assert!(terminal >= px(102.), "{height}: terminal is {terminal:?}");
    }
    assert_eq!(terminal_height(px(470.), false), px(186.));
    assert_eq!(terminal_height(px(1400.), false), px(370.));
    assert_eq!(terminal_height(px(774.), true), px(706.));
}

fn ansi_color(color: vt100::Color, base: gpui::Rgba) -> gpui::Rgba {
    const PALETTE: [u32; 16] = [
        0x282c36, 0xff8895, 0x81dcb1, 0xe7c075, 0x78aaff, 0xcba4ff, 0x72d6e3, 0xdadfe8, 0x8590a7,
        0xffa8a5, 0xa7f2ca, 0xffda89, 0x98c0ff, 0xe1bfff, 0xadf4f5, 0xffffff,
    ];
    rgb(match color {
        vt100::Color::Default => return base,
        vt100::Color::Rgb(r, g, b) => (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
        vt100::Color::Idx(n) if n < 16 => PALETTE[n as usize],
        vt100::Color::Idx(n) if n >= 232 => u32::from(8 + (n - 232) * 10) * 0x010101,
        vt100::Color::Idx(n) => {
            let c = |k: u8| if k == 0 { 0 } else { 55 + 40 * u32::from(k) };
            let v = n - 16;
            c(v / 36) << 16 | c(v / 6 % 6) << 8 | c(v % 6)
        }
    })
}
fn terminal_line(
    screen: &vt100::Screen,
    y: u16,
    focused: bool,
    selection: Option<terminal::Selection>,
) -> gpui::StyledText {
    let mut s = String::new();
    let mut styles: Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> = Vec::new();
    let cursor = screen.cursor_position();
    for x in 0..screen.size().1.get() {
        let Some(c) = screen.cell(y, x) else { continue };
        if c.is_wide_continuation() {
            continue;
        }
        let from = s.len();
        s.push_str(if c.has_contents() { c.contents() } else { " " });
        let mut fg = ansi_color(c.fgcolor(), TEXT_TERMINAL);
        let mut bg = ansi_color(c.bgcolor(), SURFACE_TERMINAL);
        if c.inverse() {
            std::mem::swap(&mut fg, &mut bg);
        }
        if selection.is_some_and(|sel| sel.contains(screen, (y, x))) {
            fg = ACTION_PRIMARY_TEXT;
            bg = ACTION_PRIMARY;
        } else if focused && screen.scrollback() == 0 && !screen.hide_cursor() && cursor == (y, x) {
            fg = SURFACE_TERMINAL;
            bg = STATUS_INFO_FG;
        }
        let style = gpui::HighlightStyle {
            color: Some(fg.into()),
            background_color: Some(bg.into()),
            font_weight: c.bold().then_some(FontWeight::BOLD),
            ..Default::default()
        };
        if let Some((range, prev)) = styles.last_mut()
            && *prev == style
        {
            range.end = s.len();
        } else {
            styles.push((from..s.len(), style));
        }
    }
    gpui::StyledText::new(s).with_highlights(styles)
}

impl Axio {
    fn terminal_panel(
        &self,
        height: gpui::Pixels,
        width: gpui::Pixels,
        window: &Window,
        cx: &mut Context<Self>,
        grid: &mut Option<std::rc::Rc<terminal_click::Frame>>,
    ) -> AnyElement {
        let shell = self.work().shell().unwrap();
        let id = self.work().terminals.current().unwrap();
        let screen = shell.parser.screen();
        let focused = self.terminal_focus.is_focused(window) && shell.running();
        let composing = shell.mark.borrow().text.clone();
        let open = |cx: &mut Context<Self>| {
            let label = if width >= px(760.) * self.text_size.factor() {
                "Open location"
            } else {
                ""
            };
            button(
                "open-output",
                label,
                Icon::Location,
                Command::OpenOutput(self.output_target(cx)),
                cx,
            )
            .aria_label("Open selected terminal location in the project editor")
        };
        let add = |cx: &mut Context<Self>| {
            let label = if width >= px(640.) * self.text_size.factor() {
                "Add to draft"
            } else {
                ""
            };
            button(
                "add-output",
                label,
                Icon::Chat,
                Command::AddOutput(self.output_target(cx)),
                cx,
            )
            .aria_label("Add selected terminal output to the draft")
        };
        let compact = width < px(610.) * self.text_size.factor();
        let tabs = &self.work().terminals;
        let room = width / self.text_size.factor();
        let named = tabs
            .list()
            .filter(|(_, tab, _)| tabs.label(*tab).is_some())
            .count();
        let show_names = named > 0 && room >= px(840. + 80. * named as f32);
        let mut switches = row().flex_shrink_0().gap(px(2.));
        for (n, tab, running) in tabs.list() {
            let shell = tabs.shell_name(tab);
            let state = if running { shell } else { "exited" };
            let name = tabs
                .label(tab)
                .map_or_else(|| n.to_string(), |label| format!("{n} · {label}"));
            let label = if show_names {
                name.clone()
            } else if !compact && tabs.list().count() == 1 && named == 0 {
                format!("{shell} {n}")
            } else {
                n.to_string()
            };
            switches = switches.child(
                button(
                    ("shell", tab),
                    label,
                    None,
                    Command::SelectTerminal(tab),
                    cx,
                )
                .max_w(px(110.) * self.text_size.factor())
                .aria_label(format!("Terminal {name}, {state}"))
                .aria_toggled(if tab == id {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .px(px(6.))
                .when(tab == id, |s| s.bg(SURFACE_SELECTED))
                .when(!running, |s| s.text_color(TEXT_MUTED)),
            );
        }
        if !tabs.full() {
            switches = switches.child(
                button(
                    "new-terminal",
                    "+",
                    None,
                    Command::NewTerminal(self.index, Some(id)),
                    cx,
                )
                .aria_label("New terminal")
                .px(px(6.)),
            );
        }
        switches = switches.child(
            button(
                "close-terminal",
                "",
                Icon::Close,
                Command::CloseTerminal(id),
                cx,
            )
            .aria_label("Close current terminal")
            .px(px(4.)),
        );
        #[cfg(feature = "navigation-trial")]
        let switches = switches.on_children_prepainted(runner::terminal_tabs);
        let mut title = row()
            .px(px(12.))
            .h(px(40.))
            .flex_shrink_0()
            .gap(px(if compact { 5. } else { 7. }))
            .child(icon(Icon::Terminal))
            .child(switches)
            .when(
                room >= px(760.) && shell.selected.range().is_none() && !shell.selected.lost(),
                |s| {
                    let s = if let Some(other) = tabs.partner() {
                        s.child(
                            button(
                                "unsplit-terminal",
                                "Unsplit",
                                None,
                                Command::SingleTerminal(id, other),
                                cx,
                            )
                            .aria_label("Unsplit terminal and keep both tabs"),
                        )
                    } else if !tabs.full()
                        && split_width(width, terminal_cell(cx, self.text_size.factor())).is_some()
                    {
                        s.child(
                            button(
                                "split-terminal",
                                "Split",
                                None,
                                Command::SplitTerminal(id, None),
                                cx,
                            )
                            .aria_label("Split terminal with a new shell"),
                        )
                    } else {
                        s
                    };
                    s.child(
                        button(
                            "rename-terminal",
                            "Rename",
                            None,
                            Command::RenameTerminal(id),
                            cx,
                        )
                        .aria_label("Rename current terminal"),
                    )
                },
            )
            .when(focused && !composing.is_empty(), |s| {
                s.child(muted(composing).text_color(STATUS_INFO_FG).truncate())
            })
            .child(
                muted(match shell.exit {
                    _ if self.grid_link => {
                        keys::hint("⌘-click to open location", "Ctrl-click to open location")
                            .to_owned()
                    }
                    Some(code) => format!("Exited {code}"),
                    None if shell.selected.lost() => "Selection changed · select again".to_owned(),
                    None if screen.scrollback() > 0 => format!("{} lines up", screen.scrollback()),
                    None if tabs.pair().is_some()
                        && split_width(width, terminal_cell(cx, self.text_size.factor()))
                            .is_none() =>
                    {
                        "Widen to show both panes".to_owned()
                    }
                    None => tabs
                        .label(id)
                        .map(str::to_owned)
                        .unwrap_or_else(|| name(&self.project().root)),
                })
                .truncate(),
            )
            .child(div().flex_1());
        if let Some(reader) = &self.output {
            let controls = row();
            #[cfg(feature = "navigation-trial")]
            let controls = controls.on_children_prepainted(runner::snapshot_controls);
            return column()
                .h(height)
                .w_full()
                .flex_shrink_0()
                .bg(SURFACE_SUNKEN)
                .border_t_2()
                .border_color(FOCUS_RING)
                .child(
                    controls
                        .h(px(40.))
                        .px(px(10.))
                        .gap(px(6.))
                        .flex_shrink_0()
                        .child(icon(Icon::Terminal))
                        .child(
                            muted(if shell.running() {
                                "Snapshot · shell running"
                            } else {
                                "Snapshot · exited"
                            })
                            .truncate(),
                        )
                        .child(div().flex_1())
                        .child(open(cx))
                        .child(add(cx))
                        .child(button(
                            "refresh-output",
                            "Refresh",
                            Icon::Reload,
                            Command::FindOutput,
                            cx,
                        ))
                        .child(button(
                            "live-output",
                            "Back to shell",
                            Icon::Terminal,
                            Command::CloseFind,
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .key_context("TerminalReader")
                        .child(reader.view.clone()),
                )
                .into_any_element();
        }
        title = title
            .when(
                shell.selected.range().is_some() || shell.selected.lost(),
                |s| s.child(open(cx)).child(add(cx)),
            )
            .child(
                button(
                    "find-output",
                    if compact { "" } else { "Find" },
                    Icon::Search,
                    Command::FindOutput,
                    cx,
                )
                .aria_label("Find and copy terminal output"),
            )
            .child(if shell.running() {
                button(
                    "int",
                    if compact { "" } else { "Interrupt" },
                    Icon::Stop,
                    Command::Interrupt(id),
                    cx,
                )
                .aria_label("Interrupt the current command")
            } else {
                button(
                    "newsh",
                    if compact { "" } else { "Restart" },
                    Icon::Reload,
                    Command::Restart(id),
                    cx,
                )
                .aria_label("Restart this shell")
            })
            .child(
                button("max", "", Icon::Expand, Command::Expand, cx).aria_label(
                    if self.work().expanded {
                        "Restore split"
                    } else {
                        "Expand terminal"
                    },
                ),
            )
            .child(
                button("hide-term", "", Icon::Down, Command::Terminal, cx)
                    .aria_label("Hide terminal"),
            );
        #[cfg(feature = "navigation-trial")]
        if shell.selected.range().is_some() {
            title = title.on_children_prepainted(runner::grid_controls);
        }
        let cell = terminal_cell(cx, self.text_size.factor());
        let origin = self.grid_origin.clone();
        let live = move |app: &Axio| {
            app.work().panel && app.output.is_none() && app.work().terminals.current() == Some(id)
        };
        let app = cx.weak_entity();
        let focus = self.terminal_focus.clone();
        let mark = shell.mark.clone();
        let (y, x) = screen.cursor_position();
        let (rows, cols) = screen.size();
        let locate = move |app: &Axio, position: gpui::Point<gpui::Pixels>| {
            let delta = position - app.grid_origin.get();
            (
                ((delta.y / cell.height) as u16).min(rows.get() - 1),
                ((delta.x / cell.width) as u16).min(cols.get() - 1),
            )
        };
        let mut layouts = Vec::with_capacity(usize::from(rows.get()));
        let lines = (0..rows.get())
            .map(|y| {
                let line = terminal_line(screen, y, focused, shell.selected.range());
                layouts.push(line.layout().clone());
                div()
                    .h(cell.height)
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .child(line)
            })
            .collect::<Vec<_>>();
        let frame = std::rc::Rc::new(terminal_click::Frame::new(self, layouts, cx));
        let down = frame.clone();
        let hover = frame.clone();
        *grid = Some(frame.clone());
        let content = column()
            .id(("terminal-grid", id))
            .track_focus(&self.terminal_focus)
            // Tab goes to the shell here, so ⌃Tab is the way out.
            .key_context("Terminal TerminalGrid")
            .role(Role::Terminal)
            .aria_label("Project shell")
            .when(window.is_a11y_active(), |s| s.aria_value(screen.contents()))
            .flex_1()
            .px(px(13.))
            .overflow_hidden()
            .font_family(mono_family())
            .text_size(type_size(13.))
            .line_height(cell.height)
            .cursor_text()
            .when(self.grid_link, |s| s.cursor_pointer())
            .on_hover(cx.listener(|app, over: &bool, _, cx| {
                if !*over && app.grid_link {
                    app.grid_link = false;
                    cx.notify();
                }
            }))
            .child(
                canvas(
                    move |bounds, _, _| origin.set(bounds.origin),
                    move |b, _, w, cx| {
                        if focused {
                            let caret = Bounds::new(
                                gpui::point(
                                    b.origin.x + cell.width * f32::from(x),
                                    b.origin.y + cell.height * f32::from(y),
                                ),
                                cell,
                            );
                            w.handle_input(
                                &focus,
                                terminal::composition::Input {
                                    app: app.clone(),
                                    mark: mark.clone(),
                                    caret,
                                },
                                cx,
                            );
                        }
                    },
                )
                .w_full()
                .h(px(0.)),
            )
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |app, e: &gpui::MouseDownEvent, window, cx| {
                    if !live(app) {
                        return;
                    }
                    app.grid_press = None;
                    if e.modifiers == gpui::Modifiers::secondary_key(cx) {
                        if e.click_count == 1 {
                            app.grid_press = down.press(app, e.position, cx);
                        }
                        if e.click_count != 1 || app.grid_press.is_some() {
                            window.prevent_default();
                            cx.stop_propagation();
                            return;
                        }
                    }
                    let at = locate(app, e.position);
                    if let Some(t) = app.work_mut().shell_mut() {
                        t.selected.press(t.parser.screen(), at, e.click_count >= 2);
                    }
                    window.focus(&app.terminal_focus, cx);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |app, e: &gpui::MouseMoveEvent, _, cx| {
                if !live(app) {
                    return;
                }
                if !e.dragging() {
                    hover.hover(app, e.position, e.modifiers, cx);
                    return;
                }
                if let Some(press) = &app.grid_press {
                    if e.modifiers != gpui::Modifiers::secondary_key(cx) || !press.near(e.position)
                    {
                        app.grid_press = None;
                    }
                    return;
                }
                let at = locate(app, e.position);
                if let Some(t) = app.work_mut().shell_mut()
                    && t.selected.drag(t.parser.screen(), at)
                {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(move |app, e: &gpui::MouseUpEvent, window, cx| {
                    if !live(app) {
                        return;
                    }
                    if let Some(press) = app.grid_press.take() {
                        window.prevent_default();
                        cx.stop_propagation();
                        if e.modifiers == gpui::Modifiers::secondary_key(cx)
                            && frame
                                .press(app, e.position, cx)
                                .is_some_and(|up| press.matches(&up))
                        {
                            app.act(press.command(), window, cx);
                        }
                        return;
                    }
                    if let Some(t) = app.work_mut().shell_mut() {
                        t.selected.release();
                    }
                }),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(move |app, _, _, _| {
                    if !live(app) {
                        return;
                    }
                    app.grid_press = None;
                    if let Some(t) = app.work_mut().shell_mut() {
                        t.selected.release();
                    }
                }),
            )
            .on_key_down(cx.listener(|app, e: &gpui::KeyDownEvent, window, cx| {
                if let Some(t) = app.work_mut().shell_mut()
                    && !t.mark.borrow().text.is_empty()
                {
                    if e.keystroke.key == "escape"
                        || (e.keystroke.modifiers.control && e.keystroke.key == "c")
                    {
                        t.mark = Default::default();
                        cx.notify();
                        cx.stop_propagation();
                    }
                    return;
                }
                if let Some(t) = app.work_mut().shell_mut()
                    && t.scroll_key(&e.keystroke)
                {
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if let Some(bytes) = app.work().shell().and_then(|t| t.key_bytes(&e.keystroke)) {
                    app.send_keys(&bytes, window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|app, _: &SelectAll, window, cx| {
                app.act(Command::SelectOutput, window, cx)
            }))
            .on_action(cx.listener(|app, _: &Paste, window, cx| {
                let Some(t) = app.work().shell() else {
                    return;
                };
                let bytes = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .ok_or("The clipboard has no text. Copy some text, then paste again.")
                    .and_then(|text| {
                        let composing = !t.mark.borrow().text.is_empty();
                        terminal::paste_bytes(&text, composing, t.parser.screen())
                    });
                match bytes {
                    Ok(bytes) => app.send_keys(&bytes, window, cx),
                    Err(reason) => {
                        app.fail(reason);
                        cx.notify();
                    }
                }
            }))
            .on_action(cx.listener(|app, _: &Copy, _, cx| {
                if let Some(t) = app.work_mut().shell_mut() {
                    match t.selected.copy(t.parser.screen_mut()) {
                        Ok(text) => cx.write_to_clipboard(gpui::ClipboardItem::new_string(text)),
                        Err(reason) => {
                            app.fail(reason);
                            cx.notify();
                        }
                    }
                }
            }))
            .on_scroll(cx.listener(move |app, e: &gpui::ScrollEvent, _, cx| {
                if !live(app) {
                    return;
                }
                app.grid_press = None;
                let dy = f32::from(e.delta.pixel_delta(cell.height).y);
                if let Some(t) = app.work_mut().shell_mut()
                    && t.scroll_pixels(dy, cell.height.into())
                {
                    app.grid_link = false;
                    cx.notify();
                }
            }))
            .children(lines);
        let content =
            self.terminal_panes(content.into_any_element(), width, height, cell, window, cx);
        column()
            .w_full()
            .h(height)
            .flex_shrink_0()
            .bg(SURFACE_TERMINAL)
            .border_t_2()
            .border_color(if self.terminal_focus.is_focused(window) {
                FOCUS_RING
            } else {
                BORDER_DEFAULT
            })
            .when(!self.work().expanded, |panel| {
                panel.child(
                    div()
                        .id("resize-terminal")
                        .w_full()
                        .h(px(6.))
                        .flex_shrink_0()
                        .cursor_row_resize()
                        .hover(|s| s.bg(SURFACE_GRIP))
                        .on_click(cx.listener(|app, e: &gpui::ClickEvent, _, cx| {
                            if e.click_count() == 2 {
                                app.terminal_height = None;
                                cx.notify();
                            }
                        }))
                        .on_drag(ResizeTerminal, |_, _, _, cx| cx.new(|_| gpui::EmptyView))
                        .on_drag_move::<ResizeTerminal>(cx.listener(
                            |app, ev: &gpui::DragMoveEvent<ResizeTerminal>, w, cx| {
                                let height = w.viewport_size().height;
                                app.terminal_height = Some(clamp_height(
                                    height,
                                    height - ev.event.position.y - px(4.),
                                ));
                                cx.notify();
                            },
                        )),
                )
            })
            .child(title)
            .child(content)
            .into_any_element()
    }

    fn agent_controls(&self, width: gpui::Pixels, _window: &Window, cx: &mut Context<Self>) -> Div {
        let p = self.project();
        let a = &p.chat().agent;
        let work = self.work();
        let scale = self.text_size.factor();
        let mut controls = row().pb(px(3.)).px(px(5.)).gap(px(6.));
        if self.project_composer() {
            #[cfg(feature = "navigation-trial")]
            {
                controls = controls.on_children_prepainted(runner::prompt_controls);
            }
            controls = controls.child(
                button("insert-path", "@", None, Command::InsertPath, cx).aria_label(keys::hint(
                    "Insert file path, Command Shift M",
                    "Insert file path, Control Shift M",
                )),
            );
            let (label, name) = match p.chat().pictures.len() {
                0 => ("+".to_owned(), "Add picture".to_owned()),
                n => (format!("+ {n}"), format!("Add picture, {n} added")),
            };
            controls = controls.child(
                button("add-picture", label, None, Command::AddPicture, cx).aria_label(name),
            );
        }
        #[cfg(feature = "voice-local")]
        if cfg!(feature = "voice-integrated") {
            controls = controls.child(
                button("voice-mode", "Voice", Icon::Wave, Command::ToggleVoice, cx)
                    .aria_label("Show local voice controls without recording"),
            );
        }
        let can_send = p.allows_turn(agent::Mode::ReadOnly);
        controls = controls
            .child(self.choice_controls(cx))
            .child(div().flex_1())
            .when(can_send && !p.chat().note.trim().is_empty(), |s| {
                s.child(muted(keys::hint("⌘↩", "Ctrl+Enter")).mr(px(4.)))
            })
            .when(
                p.git && self.can_move_draft() && width >= px(240.) + px(260.) * scale,
                |s| {
                    // The composer is never wider than its column.
                    let roomy = width.min(px(736.)) >= px(300.) + px(420.) * scale;
                    let label = if roomy { "New worktree…" } else { "" };
                    s.child(
                        button(
                            "send-worktree",
                            label,
                            Icon::Branch,
                            Command::SendInWorktree,
                            cx,
                        )
                        .aria_label("Send in a new worktree"),
                    )
                },
            )
            .child(if a.running() {
                button_in(DANGER, "stop", "Stop", Icon::Stop, Command::Stop, cx)
            } else if work.active_count() > 1 {
                button_in(
                    RUNNING,
                    "running",
                    "Activity",
                    Icon::History,
                    Command::ActivityList,
                    cx,
                )
            } else if let Some(i) = work.chats.iter().position(|chat| chat.agent.running())
                && (!can_send || p.chat().note.trim().is_empty())
            {
                button_in(
                    RUNNING,
                    "running",
                    "View run",
                    Icon::Chat,
                    Command::Chat(self.index, i),
                    cx,
                )
            } else if p.chat().note.trim().is_empty() {
                row()
                    .id("send-empty")
                    .role(Role::Label)
                    .aria_label("Send · type a prompt first")
                    .h(px(32.))
                    .px(px(10.))
                    .gap(px(6.))
                    .rounded(px(8.))
                    .bg(SURFACE_DISABLED)
                    .text_color(TEXT_MUTED)
                    .child(icon(Icon::Up))
                    .child("Send")
            } else {
                button_in(PRIMARY, "send", "Send", Icon::Up, Command::Ask, cx).aria_label(
                    if a.consent.is_some() {
                        keys::hint("Send, Command Return", "Send, Control Enter")
                    } else {
                        keys::hint(
                            "Send for confirmation, Command Return",
                            "Send for confirmation, Control Enter",
                        )
                    },
                )
            });
        controls
    }

    /// What the chat's turns may do. It is a button while that can change.
    fn access_status(&self, cx: &mut Context<Self>) -> Div {
        let agent = &self.project().chat().agent;
        let color = if agent.alone() || agent.access == Some(agent::Mode::Alone) {
            STATUS_WARNING_FG
        } else {
            STATUS_INFO_FG
        };
        let fixed = if agent.alone() {
            Some(agent::Mode::Alone.label())
        } else if agent.held().is_some() {
            Some("Waits before its next change")
        } else if agent.reviewing() {
            Some(agent::Mode::Review.label())
        } else if agent.running() {
            Some(agent::Mode::ReadOnly.label())
        } else if self.local_composer() {
            Some("On this device")
        } else if self.index == 0 {
            Some("Read only by default")
        } else {
            None
        };
        let status = row().gap(px(7.)).flex_shrink_0().child(dot(color));
        match fixed {
            Some(text) => status.child(muted(text).text_color(color).flex_shrink_0()),
            None => {
                let label = agent
                    .access
                    .map_or("Asks when you send", agent::Mode::label);
                status.child(
                    button("access", label, Icon::Down, Command::Access, cx)
                        .text_size(type_size(12.))
                        .text_color(color)
                        .aria_label(format!("What this chat may do, {label}")),
                )
            }
        }
    }

    /// Whether the prompt has little room beside it.
    fn narrow_prompt(&self, window: &Window) -> bool {
        let width = window.viewport_size().width;
        let sidebar = if self.sidebar {
            sidebar_width(self.sidebar_width, width)
        } else {
            px(0.)
        };
        self.project().dock.is_some() || width - sidebar < px(720.) * self.text_size.factor()
    }

    /// Whether the chat may search the web, next to what else it may do. It
    /// always shows while that is on.
    fn web_status(&self, compact: bool, cx: &mut Context<Self>) -> Option<Div> {
        let agent = &self.project().chat().agent;
        let on = agent.web_search();
        if self.index == 0 || self.local_composer() || compact && !on {
            return None;
        }
        let label = if on {
            "Web search on"
        } else {
            "Web search off"
        };
        let status = row().flex_shrink_0().mr(px(8.));
        if !agent.offers_web_search() {
            return on.then(|| status.child(muted(label)));
        }
        let search = button("web-search", label, Icon::Search, Command::WebSearch, cx);
        Some(
            status.child(
                search
                    .text_size(type_size(12.))
                    .when(on, |s| s.text_color(STATUS_INFO_FG)),
            ),
        )
    }

    pub(super) fn local_composer(&self) -> bool {
        #[cfg(feature = "voice-local")]
        {
            self.voice_controls
        }
        #[cfg(not(feature = "voice-local"))]
        {
            false
        }
    }

    fn question(&self, width: gpui::Pixels, cx: &App) -> Option<(question::Card, gpui::Pixels)> {
        let (_, review) = self.project().chat().agent.pending_review()?;
        if review.open {
            return None;
        }
        let scale = self.text_size.factor();
        let room = question_width(width);
        let cell = terminal_cell(cx, scale * CODE_SIZE / 13.).width;
        let folder = project_label(&self.projects, self.index);
        let card = question::Card::new(review, &folder, (room / cell).max(0.) as usize)?;
        let height = question_height(&card, room, scale);
        Some((card, height))
    }

    fn question_card(&self, card: &question::Card, room: gpui::Pixels) -> Stateful<Div> {
        let scale = self.text_size.factor();
        let line = |text: &str| {
            div()
                .h(type_size(18.))
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(text.to_owned())
        };
        let code = |text: &str| line(text).px(px(6.));
        let whole = column();
        #[cfg(feature = "window-trial")]
        let whole = whole.on_children_prepainted(window_trial::interaction::measure_question);
        whole
            .id("question")
            .role(Role::Group)
            .aria_label(format!(
                "{} {} {} {}",
                card.title,
                card.note,
                card.path.concat(),
                card.rows.join("\n")
            ))
            .flex_shrink_0()
            .mt(px(4.))
            .p(px(8.))
            .border_1()
            .border_color(BORDER_DEFAULT)
            .rounded(px(8.))
            .bg(SURFACE_RAISED)
            .child(
                line(card.title)
                    .text_size(type_size(13.))
                    .line_height(type_size(18.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                muted(card.note.clone())
                    .min_h(type_size(16. * note_lines(&card.note, room, scale)))
                    .line_height(type_size(16.))
                    .flex_shrink_0(),
            )
            .child(
                column()
                    .flex_shrink_0()
                    .mt(px(6.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(DIFF_CONTEXT_BG)
                    .font_family(mono_family())
                    .text_size(type_size(CODE_SIZE))
                    .line_height(type_size(18.))
                    .children(
                        card.path
                            .iter()
                            .map(|row| code(row).font_weight(FontWeight::SEMIBOLD)),
                    )
                    .children(card.rows.iter().map(|row| {
                        let (fg, bg) = if card.path.is_empty() {
                            (TEXT_PRIMARY, DIFF_CONTEXT_BG)
                        } else {
                            diff_colors(row)
                        };
                        code(row).text_color(fg).bg(bg)
                    })),
            )
    }

    fn composer_actions(
        &self,
        width: gpui::Pixels,
        shown: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some((run, r)) = self.project().chat().agent.pending_review() else {
            #[cfg(feature = "voice-local")]
            if !self.voice_controls {
                return self.agent_controls(width, window, cx);
            }
            #[cfg(feature = "voice-local")]
            return self.prompt_controls(window, cx);
            #[cfg(not(feature = "voice-local"))]
            return self.agent_controls(width, window, cx);
        };
        let request = r.request;
        let compact = width < px(285. + 240. * self.text_size.factor());
        let part = r.missing().is_some();
        let review = if r.shell() {
            "Review command"
        } else if part {
            "Review part"
        } else {
            "Review change"
        };
        let ready = self.asked.as_ref().is_some_and(|asked| asked.ready);
        // A turn that can search the web asks about every command.
        let searching = self.project().chat().agent.web_search();
        let allow = (r.shell() && !searching && (r.open || shown)).then(|| {
            button(
                "allow-command",
                if compact { "" } else { "Allow in chat…" },
                Icon::Reload,
                Command::AllowInChat(run, request),
                cx,
            )
            .aria_label("Allow this command in this chat")
            .when(!ready, |s| s.opacity(0.6))
        });
        let primary_action = if r.open || shown {
            let (once, short) = match (r.shell(), r.open) {
                (true, true) => ("Run…", "Run…"),
                (true, false) => ("Run once", "Run"),
                (false, _) if part => ("Apply…", "Apply…"),
                (false, _) => ("Apply once", "Apply"),
            };
            // Each question has a button of its own, so that a press which
            // began on the one before ends nowhere.
            let id = format!("approve-{run}-{request}-{}", r.open);
            let label = if compact { short } else { once };
            let id = gpui::ElementId::Name(id.into());
            let face = face(id, label, Icon::Check, Some(PRIMARY)).aria_label(once);
            if ready {
                face.on_click(
                    cx.listener(move |app, event: &gpui::ClickEvent, window, cx| {
                        let held = event.is_keyboard() && !question::tapped(cx);
                        if event.click_count() == 1 && !held {
                            app.act(Command::DecideAction(run, request, true), window, cx);
                        }
                    }),
                )
            } else {
                face.opacity(0.6)
            }
        } else {
            button_in(
                PRIMARY,
                "review-action",
                if compact { "Review" } else { review },
                if r.shell() {
                    Icon::Terminal
                } else {
                    Icon::Diff
                },
                Command::ReviewAction(run, request, true),
                cx,
            )
            .aria_label(review)
        };
        let controls = row();
        #[cfg(feature = "window-trial")]
        let controls = controls.on_children_prepainted(window_trial::interaction::measure_review);
        controls
            .h(px(35.))
            .px(px(5.))
            .gap(px(4.))
            .child(button("stop", "", Icon::Stop, Command::Stop, cx).aria_label("Stop turn"))
            .when(r.open, |s| {
                s.child(
                    button(
                        "back-chat",
                        if compact { "" } else { "Chat" },
                        Icon::Chat,
                        Command::ReviewAction(run, request, false),
                        cx,
                    )
                    .aria_label("Back to chat"),
                )
            })
            .child(div().flex_1())
            .child(
                button(
                    "decline-note",
                    if compact { "" } else { "Note…" },
                    Icon::Pen,
                    Command::DeclineNote(run, request),
                    cx,
                )
                .aria_label("Decline with note"),
            )
            .child(button(
                "decline",
                "Decline",
                (!compact).then_some(Icon::Close),
                Command::DecideAction(run, request, false),
                cx,
            ))
            .children(allow)
            .child(primary_action)
    }

    /// What Axio last did and what it could not do. `near` puts them beside
    /// the composer. Both places take the height that `fit` counts, so the gap
    /// to the composer comes out of the padding.
    fn messages(&self, fit: &Fit, near: bool, cx: &mut Context<Self>) -> Said {
        let gap = |pad: gpui::Pixels| {
            if near { (pad * 2.).min(px(6.)) } else { px(0.) }
        };
        let text = || {
            div()
                .id("notice-text")
                .role(Role::Status)
                .aria_label(self.notice.text.clone())
                .overflow_y_scroll()
                .bg(STATUS_INFO_BG)
                .child(self.notice.text.clone())
        };
        let problem = self.notice.problem.as_ref().map(|problem| {
            let gap = gap(fit.problem_pad);
            row()
                .id("error")
                .role(Role::Alert)
                .flex_shrink_0()
                .pl(px(if near { 12. } else { 18. }))
                .pr(px(8.))
                .py(fit.problem_pad - gap / 2.)
                .mb(gap)
                .gap(px(10.))
                .bg(STATUS_DANGER_BG)
                .border_color(STATUS_DANGER_FG)
                .map(|s| {
                    if near {
                        s.border_1().rounded(px(9.))
                    } else {
                        s.border_t_1()
                    }
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .id("error-text")
                        .max_h(fit.problem)
                        .overflow_y_scroll()
                        .text_color(STATUS_DANGER_FG)
                        .child(problem.clone()),
                )
                .when(fit.beside, |s| {
                    s.child(text().flex_1().min_w_0().max_h(fit.problem).px(px(8.)))
                })
                .child(
                    button("dismiss", "Dismiss", Icon::Close, Command::Dismiss, cx)
                        .aria_label("Dismiss error"),
                )
        });
        let notice = (!self.notice.text.is_empty() && !fit.beside).then(|| {
            let gap = gap(fit.notice_pad);
            let said = text()
                .flex_shrink_0()
                .max_h(fit.notice - gap)
                .py(fit.notice_pad - gap / 2.)
                .px(px(if near { 12. } else { 18. }))
                .when(near, |s| s.rounded(px(9.)));
            if !self.notice.offers {
                return said.mb(gap);
            }
            row()
                .id("notice")
                .flex_shrink_0()
                .mb(gap)
                .bg(STATUS_INFO_BG)
                .when(near, |s| s.rounded(px(9.)))
                .child(said.flex_1().min_w_0())
                .child(button(
                    "choose-notifications",
                    "Choose…",
                    None,
                    Command::ChooseNotifications,
                    cx,
                ))
        });
        Said { problem, notice }
    }

    fn queue_row(&self) -> bool {
        let chat = self.project().chat();
        !chat.follow_ups.is_empty()
            || (!chat.note.is_empty()
                && (self.work().running()
                    || chat.agent.history.last().is_some_and(|a| !a.complete())))
    }

    fn conversation(
        &self,
        editor_height: gpui::Pixels,
        gpui::Size {
            width,
            height: room,
        }: gpui::Size<gpui::Pixels>,
        (margin, pictures): (gpui::Pixels, gpui::Pixels),
        (card, said): (Option<&question::Card>, Option<Said>),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let work = self.work();
        let p = self.project();
        let empty = !p.chat().has_messages();
        let (show_greeting, show_mark) = greeting(room, work.panel, self.text_size.factor());
        let messages = if empty && !show_greeting {
            column()
        } else if empty {
            column()
                .w_full()
                .justify_center()
                .items_center()
                .gap(px(14.))
                .pt(px(20.))
                .pb(px(14.))
                .when(show_mark, |s| s.child(mark(40.)))
                .child(
                    div()
                        .text_center()
                        .text_size(type_size(26.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if self.local_composer() {
                            "What’s on your mind?"
                        } else {
                            "What should we work on?"
                        }),
                )
                .child(muted(self.start_hint()))
        } else {
            // Return follows the link that Tab has selected in here.
            column()
                .key_context("Transcript")
                .w_full()
                .mb(px(8.))
                .border_2()
                .border_color(if self.transcript.focused(window, cx) {
                    FOCUS_RING
                } else {
                    CLEAR
                })
                .on_action(cx.listener(|app, _: &ActivateLink, _, _| {
                    app.transcript.activate();
                }))
                .child(self.transcript.view.clone())
        };
        let label = project_label(&self.projects, self.index);
        let compared = match &p.snapshot {
            Some(Ok(s)) if !p.stale && !s.branch.is_empty() => Some(&s.branch),
            Some(Ok(s)) if !p.stale && !s.base.is_empty() => Some(&s.base),
            _ => None,
        };
        let root = p.root.display();
        // A chat that doesn't work in the project's own folder says where. The
        // branch comes alone, as the end of a longer label may not fit.
        let (location, glyph, place) = match (group::branch(&self.projects, self.index), compared) {
            (Some(branch), _) => (branch.into(), Icon::Branch, format!("{label} · {root}")),
            (None, Some(at)) => (format!("{label} · {at}"), Icon::Folder, root.to_string()),
            (None, None) => (label, Icon::Folder, root.to_string()),
        };
        let context = row()
            .gap(px(7.))
            .h(px(33.))
            .flex_shrink_0()
            .child(
                button("finder", location, glyph, Command::Reveal, cx)
                    .aria_label(format!(
                        "{} · {place}",
                        keys::hint("Show in Finder", "Show project folder")
                    ))
                    .text_size(type_size(12.))
                    .min_w_0()
                    .flex_shrink(1.),
            )
            .child(div().flex_1())
            .when(
                !empty
                    && p.chat().note.is_empty()
                    && p.dock.is_none()
                    && window.viewport_size().width > px(840.) * self.text_size.factor(),
                |s| s.child(muted("↑  Recall prompt").mr(px(8.))),
            )
            .children(self.web_status(self.narrow_prompt(window), cx))
            .child(self.access_status(cx));
        #[cfg(not(feature = "voice-local"))]
        let context = self.dictation_row(context, cx);
        #[cfg(feature = "voice-local")]
        let context = self.conversation_row(context, cx);
        #[cfg(feature = "voice-local")]
        let context = if self.voice_controls && self.agent_draft_ready() && !work::scripted() {
            // An eligible draft is idle, so a voice message is what `context` shows.
            let feedback = self.voice_message.is_some();
            row()
                .h(px(33.))
                .flex_shrink_0()
                .gap(px(8.))
                .when(!feedback || !self.compact_prompt(window), |s| {
                    s.child(
                        self.choice_controls(cx)
                            .when(feedback, |s| s.max_w(px(280.)).overflow_hidden()),
                    )
                })
                .child(if feedback {
                    context.flex_1().min_w_0()
                } else {
                    div().flex_1()
                })
                .child(
                    button("agent-send", "Send to agent…", Icon::Up, Command::Ask, cx).aria_label(
                        keys::hint(
                            "Send draft to agent for confirmation, Command Return",
                            "Send draft to agent for confirmation, Control Enter",
                        ),
                    ),
                )
        } else {
            context
        };
        let prompt = div()
            .w_full()
            .h(editor_height)
            .child(self.editor.view.clone());
        let prompt = self.voice_prompt(prompt, cx);
        let prompt = prompt.when(self.project_composer(), |p| self.file_drop_target(p, cx));
        let composer = input(6., self.editor.focused(window, cx))
            .rounded(px(13.))
            .gap(px(2.))
            .flex_shrink_0()
            .w_full()
            .when(!p.chat().pictures.is_empty() && pictures > px(0.), |s| {
                let tray = &p.chat().pictures;
                s.child(pictures::row(tray, &self.shelf, pictures, window, cx))
            })
            .child(prompt)
            .when(self.queue_row(), |s| {
                let count = p.chat().follow_ups.len();
                let empty = p.chat().note.is_empty();
                let state = p.chat().queue_state();
                let narrow = width < px(285. + 240. * self.text_size.factor());
                let summary = if p.allows_turn(agent::Mode::ReadOnly) {
                    "Read only available"
                } else {
                    "Draft kept"
                };
                s.child(
                    row()
                        .pl(px(8.))
                        .justify_between()
                        .when(count == 0, |s| s.child(muted(summary)))
                        .when(count > 0, |s| {
                            s.child(
                                button(
                                    "review-queue",
                                    format!("{count} queued"),
                                    Icon::History,
                                    Command::FollowUps,
                                    cx,
                                )
                                .aria_label(format!(
                                    "Review {count} queued follow-ups in this window. {state}"
                                )),
                            )
                            .when(!narrow, |s| s.child(muted(state)))
                            .child(div().flex_1())
                        })
                        .when(count > 0 && empty && p.chat().queue_paused(), |s| {
                            let running = p.chat().agent.running();
                            s.child(
                                button(
                                    "send-queued",
                                    if running { "Resume" } else { "Send next" },
                                    Icon::Up,
                                    Command::SendQueued,
                                    cx,
                                )
                                .aria_label(if running {
                                    "Let the queue go on after this turn"
                                } else {
                                    "Send the next follow-up, then the rest in order"
                                }),
                            )
                        })
                        .when(
                            count > 0 && !p.chat().queue_paused() && !p.chat().agent.running(),
                            |s| {
                                s.child(
                                    button("pause-queue", "Pause", Icon::Stop, Command::Stop, cx)
                                        .aria_label("Keep the next follow-up from sending"),
                                )
                            },
                        )
                        .child(if empty {
                            button(
                                "load-next",
                                "Load next",
                                Icon::History,
                                Command::NextFollowUp,
                                cx,
                            )
                            .aria_label("Load next follow-up into the draft for review")
                        } else {
                            button("queue", "Queue", Icon::Chat, Command::QueueFollowUp, cx)
                                .aria_label(
                                    "Queue this follow-up to send after the turns before it",
                                )
                        }),
                )
            })
            .when_some(card, |s, card| {
                s.child(self.question_card(card, question_width(width)))
            })
            .child(self.composer_actions(width, card.is_some(), window, cx))
            // The box looks like one field, so a press beside the text or
            // between the buttons goes to the text. A button keeps its press.
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|app, _, window, cx| {
                    if !window.default_prevented() {
                        window.prevent_default();
                        app.focus_editor(window, cx);
                    }
                }),
            );
        #[cfg(feature = "window-trial")]
        let composer = composer.on_children_prepainted(window_trial::interaction::measure_composer);
        // The conversation spans the pane so its scroller sits at the edge.
        // It keeps its own text in the same column as the composer.
        let column_width = |d: Div| d.w_full().max_w(px(736.)).flex_shrink_0();
        column()
            .flex_1()
            .items_center()
            .pb(margin)
            .when(empty && !work.panel, |s| s.justify_center())
            .child(if empty {
                messages
                    .max_w(px(736.))
                    .px(px(20.))
                    .overflow_hidden()
                    .when(work.panel, |s| s.flex_1())
                    .when(!work.panel, |s| s.h(px(162.)))
            } else {
                messages.flex_1()
            })
            .children(said.map(|said| {
                let said = column()
                    .w_full()
                    .px(px(20.))
                    .children(said.problem)
                    .children(said.notice);
                #[cfg(feature = "window-trial")]
                let said = said.on_children_prepainted(window_trial::interaction::measure_said);
                if empty && !work.panel {
                    // Laid over the greeting, whose height keeps the composer
                    // in the middle.
                    column_width(column().h(px(0.)).relative())
                        .child(said.absolute().bottom_0().left_0())
                } else {
                    column_width(said)
                }
            }))
            .child(column_width(
                column().px(px(20.)).child(composer).child(context),
            ))
            .into_any_element()
    }
}

#[test]
fn side_by_side_never_squeezes_the_composer_or_file_actions() {
    assert_eq!(dock_width(Some(px(480.)), px(740.)), None);
    assert_eq!(dock_width(Some(px(700.)), px(920.)), Some(px(504.)));
    assert_eq!(dock_width(Some(px(100.)), px(920.)), Some(px(386.)));
    // Until somebody chooses, both sides get the same.
    assert_eq!(dock_width(None, px(1182.)), Some(px(591.)));
    assert_eq!(dock_width(None, px(802.)), Some(px(386.)));
}

#[test]
fn identical_folders_on_different_checkouts_get_distinct_labels() {
    let roots = ["/alpha/work/clock", "/beta/work/clock", "/beta/work/docs"].map(|p| Project {
        root: p.into(),
        ..Default::default()
    });
    assert_eq!(project_label(&roots, 0), "alpha/work/clock");
    assert_eq!(project_label(&roots, 1), "beta/work/clock");
    assert_eq!(project_label(&roots, 2), "docs");
}

#[test]
fn a_worktree_is_named_by_its_project_and_branch_while_that_is_open() {
    let open = |root: &str, linked| Project {
        root: root.into(),
        linked,
        ..Default::default()
    };
    let linked = |name| Some(group::tests::linked("/alpha/clock", name));
    let mut projects = [
        Project::default(),
        // The folder of a worktree often repeats the name of the project.
        open("/trees/clock", linked("fix-tide")),
        open("/alpha/clock", None),
        open("/beta/clock", None),
        open("/trees/loose", linked("loose (detached)")),
    ];
    let labels = |projects: &[Project]| {
        (1..5)
            .map(|i| project_label(projects, i))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels(&projects),
        [
            "alpha/clock · fix-tide",
            "alpha/clock",
            "beta/clock",
            "alpha/clock · loose (detached)"
        ]
    );
    projects[2] = Project::default();
    assert_eq!(
        labels(&projects),
        ["trees/clock", "", "beta/clock", "loose"]
    );
}

#[test]
fn long_prompts_keep_their_controls_and_leave_room_for_the_terminal() {
    for height in [470., 774., 1440.] {
        for (panel, expanded) in [(false, false), (true, false), (true, true)] {
            for extra in [0., 43., 43. + 44. + 22., 43. + 80. + 22.] {
                let layout = |lines: usize| {
                    chat_layout(
                        px(height),
                        panel,
                        expanded,
                        (px(extra), px(0.)),
                        (px(lines as f32 * 18.), px(18.)),
                        None,
                    )
                };
                let (one, _) = layout(1);
                let (eight, _) = layout(8);
                assert_eq!(layout(8), layout(20));
                if expanded {
                    assert_eq!(layout(1), (px(0.), px(height - CHROME - extra)));
                    continue;
                }
                assert_eq!(one, px(46.));
                if extra == 0. {
                    assert_eq!(eight, px(168.));
                }
                assert!(eight >= one);
                for lines in [1, 8, 20] {
                    let (editor, terminal) = layout(lines);
                    assert!(editor + terminal + px(98. + extra + CHROME) <= px(height));
                    if panel {
                        assert!(terminal >= px(102.));
                    } else {
                        assert_eq!(terminal, px(0.));
                    }
                }
            }
        }
    }
}

#[test]
fn messages_leave_the_composer_and_the_terminal_in_place() {
    for (height, scale) in [(677., 1.), (677., 1.5), (590., 1.), (720., 1.), (1440., 1.)] {
        let line = px(18. * scale);
        for requested in [None, Some(px(150.))] {
            let below = |problem, notice| {
                let rows = Rows {
                    problem,
                    notice,
                    ..Rows::default()
                };
                let fit = Fit::new(px(height), true, false, line, rows);
                let (editor, terminal) = chat_layout(
                    px(height),
                    true,
                    false,
                    (fit.extra(rows), fit.said(rows)),
                    (line, line),
                    requested,
                );
                (editor, terminal, fit.margin)
            };
            for (problem, notice) in [(false, true), (true, false), (true, true)] {
                assert_eq!(
                    below(problem, notice),
                    below(false, false),
                    "height={height} scale={scale} problem={problem} notice={notice}"
                );
            }
        }
    }
    // The smallest window has no room for an error. A notice that joins it
    // leaves the terminal's rows alone.
    let rows = |notice| {
        let rows = Rows {
            problem: true,
            notice,
            ..Rows::default()
        };
        let line = px(18.);
        let fit = Fit::new(px(470.), true, false, line, rows);
        let heights = (fit.extra(rows), fit.said(rows));
        let (_, terminal) = chat_layout(px(470.), true, false, heights, (line, line), None);
        grid_size(px(500.), terminal, size(px(8.), line)).0
    };
    assert_eq!(rows(false), rows(true));
}

#[test]
fn short_transcripts_drop_the_empty_greeting_before_it_clips() {
    assert_eq!(greeting(px(32.), false, 1.), (false, false));
    assert_eq!(greeting(px(110.), true, 1.), (true, false));
    assert_eq!(greeting(px(130.), false, 1.), (true, false));
    assert_eq!(greeting(px(162.), false, 1.), (true, true));
    assert_eq!(greeting(px(900.), true, 1.), (true, false));
    assert_eq!(greeting(px(150.), false, 1.5), (false, false));
    assert_eq!(greeting(px(210.), false, 1.5), (true, false));
    assert_eq!(greeting(px(310.), false, 1.5), (true, true));
}

#[test]
fn terminal_size_respects_the_prompt_and_measured_cells() {
    assert_eq!(
        grid_size(px(812.), px(448.), size(px(8.), px(20.))),
        (20, 101)
    );
    assert_eq!(
        grid_size(px(802.), px(228.), size(px(10.), px(18.))),
        (10, 80)
    );
    for h in [470., 774., 1440.] {
        let limits = |requested| {
            chat_layout(
                px(h),
                true,
                false,
                (px(0.), px(0.)),
                (px(144.), px(18.)),
                Some(px(requested)),
            )
        };
        let (prompt, big) = limits(3000.);
        assert_eq!(prompt, px(168.));
        assert!(big + prompt + px(CHROME + PROMPT_CHROME + 72.) <= px(h) || big == px(102.));
        assert_eq!(limits(-300.).1, px(102.));
        assert!(big >= px(102.));
    }
}

#[test]
fn large_text_never_clips_the_first_editable_line() {
    for (width, height) in [(730., 470.), (1180., 774.), (2560., 1440.)] {
        for scale in [0.85, 1., 1.5] {
            let line = px(20. * scale);
            for extra in [0., 43., 145.] {
                for lines in [1., 8., 20.] {
                    for requested in [None, Some(px(5.)), Some(px(1800.))] {
                        let (editor, term) = chat_layout(
                            px(height),
                            true,
                            false,
                            (px(extra), px(0.)),
                            (line * lines, line),
                            requested,
                        );
                        assert!(editor >= line + px(24.), "editor={editor:?} line={line:?}");
                        assert!(editor + term + px(CHROME + PROMPT_CHROME + extra) <= px(height));
                        let space = px(width) - sidebar_width(px(420.), px(width)) - px(46.);
                        let (rows, cols) =
                            grid_size(space, term, size(px(8. * scale), px(18. * scale)));
                        assert!(rows >= 2 && cols >= 25);
                    }
                }
            }
        }
    }
}

#[test]
fn combined_rows_leave_the_editor_controls_and_terminal_in_a_short_window() {
    let mut over = Vec::new();
    let mut questions = 0;
    for height in [470., 560., 774., 1440.] {
        for scale in [0.85, 1., 1.5] {
            let line = px(20. * scale);
            for (panel, expanded) in [(false, false), (true, false), (true, true)] {
                for (bits, question) in (0..128_u8).flat_map(|b| [(b, 0.), (b, 120.), (b, 320.)]) {
                    let on = |bit: u8| bits & (1 << bit) != 0;
                    let rows = Rows {
                        question: px(question * scale),
                        find: on(0),
                        // Replace opens Find, and an expanded terminal hides both the
                        // file and the composer.
                        replace: on(1) && on(0) && !expanded,
                        tools: on(2),
                        queue: on(3) && !expanded,
                        problem: on(4),
                        notice: on(5),
                        pictures: on(6) && !expanded,
                    };
                    if question > 0. {
                        if expanded || !Fit::takes_question(px(height), panel, line, rows) {
                            continue;
                        }
                        questions += 1;
                    }
                    let fit = Fit::new(px(height), panel, expanded, line, rows);
                    let extra = fit.extra(rows);
                    // Restates the heights render gives each row, apart from the estimate.
                    let mut drawn = px(16.) + fit.head;
                    for (shown, row) in [
                        (rows.find, fit.row),
                        (rows.replace, fit.row),
                        (rows.tools, fit.tools),
                        (rows.queue, px(34.)),
                        (
                            rows.problem,
                            fit.problem.max(px(32.)) + fit.problem_pad * 2. + px(1.),
                        ),
                        (rows.notice && !fit.beside, fit.notice),
                        (
                            rows.pictures && fit.pictures > px(0.),
                            fit.pictures + px(2.),
                        ),
                    ] {
                        if shown {
                            drawn += row;
                        }
                    }
                    for lines in [1., 8., 20.] {
                        for requested in [None, Some(px(5.)), Some(px(1800.))] {
                            let (editor, term) = chat_layout(
                                px(height),
                                panel,
                                expanded,
                                (extra, fit.said(rows)),
                                (line * lines, line),
                                requested,
                            );
                            let mut total = drawn + term + rows.question;
                            if !expanded {
                                assert!(editor >= line + px(24.));
                                total += editor + px(PROMPT_CHROME - 14.) + fit.margin;
                            }
                            if total > px(height) {
                                over.push((height, scale, panel, bits, total - px(height)));
                            }
                            if panel {
                                let cell = px(18. * scale).ceil();
                                let (rows, _) = grid_size(px(500.), term, size(px(8.), cell));
                                assert!(rows >= 2);
                                assert!(cell * f32::from(rows) + px(48.) <= term);
                            }
                        }
                    }
                    if height >= 774. {
                        assert_eq!(fit, Fit::ROOMY);
                    }
                    // A bounded message still shows its Dismiss button and a line.
                    assert!(fit.problem >= px(32.) && fit.notice >= px(34.));
                }
            }
        }
    }
    assert!(questions > 0);
    // The smallest window shows a short command. A long change takes a taller one.
    let alone = |height: f32, question: f32| {
        let rows = Rows {
            question: px(question),
            ..Rows::default()
        };
        Fit::takes_question(px(height), false, px(20.), rows)
    };
    assert!(alone(470., 120.) && !alone(470., 320.) && alone(774., 320.));
    over.sort_by(|a, b| b.4.partial_cmp(&a.4).unwrap());
    over.dedup();
    assert!(over.is_empty(), "{} overflow: {over:?}", over.len());
}

#[test]
fn split_terminal_width_accounts_for_both_gutters_and_zoom() {
    let cell = size(px(8.), px(18.));
    assert!(split_width(px(450.), cell).is_none());
    assert!(split_width(px(700.), size(px(12.), px(27.))).is_none());
    let width = split_width(px(700.), cell).unwrap();
    assert!(width >= px(320.) && width * 2. + px(26.) <= px(700.));
}

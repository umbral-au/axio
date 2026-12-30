//! How the parts of the window share its room.
use super::*;
#[cfg(test)]
use terminal::grid_size;

// Window padding, the page border and the header above the workspace.
pub(super) const CHROME: f32 = 68.;
// The composer, its context row and four lines of transcript.
const CHAT_MINIMUM: f32 = 216.;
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

// A confirmation in the header, which shows all of it or none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Heading {
    // The most it takes, with its padding.
    pub(super) width: gpui::Pixels,
    // What keeps its place in front of it.
    pub(super) title: bool,
    pub(super) project: bool,
}

impl Heading {
    // Above and below it: the edge of the header and a little space.
    pub(super) const MARGIN: f32 = 5.;
    pub(super) const LINE: f32 = 16.;
    pub(super) const PAD: (f32, f32) = (9., 2.);

    // `labels` is the width of the words and marks on the header's buttons, and
    // `lines` counts the lines that the confirmation takes at a width.
    pub(super) fn new(
        (space, head): (gpui::Pixels, gpui::Pixels),
        sidebar: bool,
        scale: f32,
        labels: gpui::Pixels,
        lines: impl Fn(gpui::Pixels) -> usize,
    ) -> Option<Self> {
        // Padding, gaps and the four buttons without their words.
        let mut room = space - px(28. + 16. + 36. + 3. * 44.) - labels;
        if !sidebar {
            // The window's own buttons and the one that shows the sidebar.
            room -= px(111.);
        }
        let title = px(7.) + px(120.) * scale;
        let project = title + px(214.) + px(6.) * scale;
        let tall = head - px(Self::MARGIN + 2. * Self::PAD.1);
        [
            (project, true, true),
            (title, true, false),
            (px(0.), false, false),
        ]
        .into_iter()
        .map(|(kept, title, project)| Self {
            width: (room - kept).min(px(340.) * scale).floor(),
            title,
            project,
        })
        // Narrower than this cuts words in two.
        .filter(|it| it.width >= px(110.) * scale)
        // A pixel less than it gets, since the layout rounds.
        .find(|it| {
            let lines = lines(it.width - px(2. * Self::PAD.0 + 1.));
            px(Self::LINE) * scale * lines <= tall
        })
    }
}

impl Rows {
    // Offers have a button of their own, and the header cuts nothing off.
    pub(super) fn in_heading(&mut self, reading: bool, offer: bool, whole: bool) -> bool {
        let above = self.notice && reading && !offer && whole;
        if above {
            self.notice = false;
        }
        above
    }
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
        Self::question_room(viewport, panel, line, rows) >= px(0.)
    }

    // The height that is left for a question beside `rows`.
    pub(super) fn question_room(
        viewport: gpui::Pixels,
        panel: bool,
        line: gpui::Pixels,
        rows: Rows,
    ) -> gpui::Pixels {
        Self::spare(viewport, panel, false, line) - Self::ROOMY.extra(rows) - px(72.)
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
                let heights = [(0., 0.), (120., 0.), (320., 0.), (0., 36.), (120., 252.)];
                for (bits, (question, strip)) in
                    (0..128_u8).flat_map(|b| heights.map(|height| (b, height)))
                {
                    let on = |bit: u8| bits & (1 << bit) != 0;
                    let rows = Rows {
                        question: px(question * scale),
                        strip: px(strip * scale),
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
                    if question + strip > 0. {
                        if expanded || !Fit::takes_question(px(height), panel, line, rows) {
                            continue;
                        }
                        questions += 1;
                        // The header places a confirmation before it knows of either.
                        let head = |rows| Fit::new(px(height), panel, false, line, rows).head;
                        let before = Rows {
                            question: px(0.),
                            strip: px(0.),
                            ..rows
                        };
                        assert_eq!(
                            head(rows),
                            head(before),
                            "height={height} scale={scale} panel={panel} bits={bits:b}"
                        );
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
                            let mut total = drawn + term + rows.question + rows.strip;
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

#[cfg(test)]
#[test]
fn short_status_messages_take_no_space_from_a_conversation() {
    for height in [px(470.), px(900.)] {
        for problem in [false, true] {
            let rows = Rows {
                problem,
                tools: true,
                find: true,
                queue: true,
                ..Default::default()
            };
            let layout = |rows| {
                let fit = Fit::new(height, true, false, px(30.), rows);
                (fit, fit.extra(rows))
            };
            let mut with_status = Rows {
                notice: true,
                ..rows
            };
            assert!(with_status.in_heading(true, false, true));
            assert_eq!(layout(with_status), layout(rows));
            let room = |rows| Fit::question_room(height, false, px(30.), rows);
            assert_eq!(room(with_status), room(rows));
            for (reading, offer, whole) in [
                (false, false, true),
                (true, true, true),
                (true, false, false),
            ] {
                let mut reserved = Rows {
                    notice: true,
                    ..rows
                };
                assert!(!reserved.in_heading(reading, offer, whole));
                assert!(reserved.notice);
            }
        }
    }
}

// Wraps between words, with letters as wide as `note_lines` takes them.
#[cfg(test)]
fn lines(text: &str, scale: f32, room: gpui::Pixels) -> usize {
    let fits = |letters: usize| px(letters as f32 * 13. * 0.56 * scale) <= room;
    let (mut lines, mut used) = (1, 0);
    for word in text.split(' ') {
        let next = used + usize::from(used > 0) + word.len();
        (lines, used) = if used == 0 || fits(next) {
            (lines, next)
        } else {
            (lines + 1, word.len())
        };
    }
    lines
}

#[test]
fn a_confirmation_is_in_the_header_only_when_all_of_it_shows() {
    let kept = "Draft kept. It changed during the model check, so send it again.";
    let at = |text: &str, viewport: f32, sidebar: bool, scale: f32, head: f32, marks: f32| {
        let left = if sidebar {
            sidebar_width(px(250.), px(viewport))
        } else {
            px(0.)
        };
        let space = px(viewport - 16.) - left;
        let labels = px(20. * 13. * 0.56 * scale + 15. * marks);
        let place = Heading::new((space, px(head)), sidebar, scale, labels, |room| {
            lines(text, scale, room)
        });
        if let Some(place) = place {
            // The padding of the header, the buttons and the gaps before them.
            let mut taken = px(6. + 22. + 36. + 3. * 44. + 4. * 4.) + labels;
            if !sidebar {
                taken += px(111.);
            }
            assert!(
                place.width + taken <= space,
                "{viewport} {scale}: {place:?} covers the buttons"
            );
            let rows = lines(text, scale, place.width - px(18.)) as f32;
            assert!(
                rows * 16. * scale + 4. <= head - 5.,
                "{viewport} {scale}: {rows} lines are cut off at {place:?}"
            );
        }
        place
    };
    assert_eq!(at(kept, 730., true, 1., 49., 0.), None);
    assert_eq!(at(kept, 730., true, 1.2, 49., 0.), None);
    assert_eq!(at(kept, 900., true, 1.2, 49., 0.), None);
    assert!(at("Draft saved", 730., true, 1., 49., 0.).is_some());
    let wide = at(kept, 1280., true, 1., 49., 0.).unwrap();
    assert!(wide.title && wide.project);
    // A short window lowers the header.
    for head in [41., 45., 49.] {
        for viewport in [730., 900., 1080., 1280., 1680.] {
            for scale in [0.85, 1., 1.1, 1.2, 1.5] {
                for sidebar in [false, true] {
                    for text in ["Draft saved", "Window layout reset.", kept] {
                        for marks in [0., 1., 2.] {
                            at(text, viewport, sidebar, scale, head, marks);
                        }
                    }
                }
            }
        }
    }
}

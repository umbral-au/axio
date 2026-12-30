use super::{Document, Span, State, model};
use crate::syntax;
const KEYWORD_INK: u8 = 128;
use crate::{markdown::*, theme::*};
use gpui::{prelude::*, *};
use std::{cell::RefCell, ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

const BASE_LINE: f32 = 20.;
/// Longer than a key takes that comes with the text it ended, and shorter than
/// the way to the next key.
const ENDED: std::time::Duration = std::time::Duration::from_millis(100);

fn sent_top(y: usize, scale: f32) -> usize {
    y.saturating_sub((12. * scale).round() as usize)
}

fn line_at(text: &str, i: usize) -> Range<usize> {
    let start = text[..i]
        .rmatch_indices(model::newline)
        .next()
        .map_or(0, |(n, s)| n + s.len());
    let end = text[i..].find(model::newline).map_or(text.len(), |n| i + n);
    start..end
}

fn boundary(line: &WrappedLine, wrap: &WrapBoundary) -> usize {
    line.runs()[wrap.run_ix].glyphs[wrap.glyph_ix].index
}

// The first insertion point on a wrapped row also ends the preceding
// row. Use the new row consistently for the caret, hit testing and IME.
fn caret_point(line: &WrappedLine, index: usize, line_height: Pixels) -> Point<Pixels> {
    let row = line
        .wrap_boundaries
        .partition_point(|b| boundary(line, b) <= index);
    let start = if row == 0 {
        0
    } else {
        boundary(line, &line.wrap_boundaries[row - 1])
    };
    let layout = &line.unwrapped_layout;
    point(
        layout.x_for_index(index) - layout.x_for_index(start),
        line_height * row as f32,
    )
}

fn hit_line(line: &WrappedLine, p: Point<Pixels>, line_height: Pixels) -> usize {
    let index = line
        .closest_index_for_position(p, line_height)
        .unwrap_or_else(|i| i);
    if let Some(b) = line.wrap_boundaries.get((p.y / line_height) as usize) {
        let end = boundary(line, b);
        if index >= end {
            return line.text[..end]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i);
        }
    }
    index
}

struct Row {
    range: Range<usize>,
    origin: Point<Pixels>,
    line: WrappedLine,
}
pub struct Pane {
    focus: FocusHandle,
    raw: Rc<RefCell<Document>>,
    state: Rc<State>,
    rows: Vec<Row>,
    drag: Option<usize>,
    width: Pixels,
    height: Pixels,
    line_height: Pixels,
    top: Pixels,
    painted_revision: u64,
    page: isize,
    goal: Option<(u64, Pixels)>,
    settled: Option<Task<()>>,
}
impl Focusable for Pane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Pane {
    pub(super) fn new(
        raw: Rc<RefCell<Document>>,
        state: Rc<State>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let focus = cx.focus_handle().tab_stop(true);
            cx.on_focus(&focus, window, |this: &mut Self, _, cx| {
                this.state.focused.set(true);
                this.changed(false, cx);
            })
            .detach();
            cx.on_blur(&focus, window, |this, _, cx| {
                this.state.focused.set(false);
                this.drag = None;
                this.state.released();
                let mut d = this.raw.borrow_mut();
                d.end_run();
                d.stamp += 1;
                d.marked = None;
                drop(d);
                this.changed(false, cx);
            })
            .detach();
            Self {
                focus,
                raw,
                state,
                rows: vec![],
                drag: None,
                width: px(8.),
                height: px(0.),
                line_height: px(BASE_LINE),
                top: px(0.),
                painted_revision: 0,
                page: 1,
                goal: None,
                settled: None,
            }
        })
    }
    fn changed(&self, edit: bool, cx: &mut Context<Self>) {
        self.state.changed(edit);
        cx.notify();
    }
    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = k.modifiers;
        let mut d = self.raw.borrow_mut();
        d.key_down(k.key_char.as_deref());
        let key = k.key.as_str();
        // The message box takes Alt+Enter as a new line, like Shift+Enter.
        let line = key == "enter" && d.mode == 3;
        if d.marked.is_some() || m.alt && !line || m.platform {
            return;
        }
        let rev = d.revision;
        match key {
            "backspace" | "delete" if d.editable() => d.delete(key == "backspace", m.control),
            "enter" if d.editable() && !d.field() && !m.control => d.newline(),
            "tab" if d.mode == 1 && !m.control => d.indent(m.shift),
            "up" | "down" if d.mode == 3 && !m.shift && d.recall(key == "up") => {}
            "left" | "right" | "home" | "end" | "up" | "down" | "pageup" | "pagedown" => {
                let mut goal = None;
                let at = match key {
                    "left" | "right" if !m.shift && !d.range().is_empty() => {
                        if key == "left" {
                            d.range().start
                        } else {
                            d.range().end
                        }
                    }
                    "left" | "right" => d.step(key == "left", m.control),
                    "home" if m.control => 0,
                    "end" if m.control => d.text.len(),
                    "home" => line_at(&d.text, d.caret).start,
                    "end" => line_at(&d.text, d.caret).end,
                    _ => {
                        let offset = match key {
                            "up" => -1,
                            "down" => 1,
                            "pageup" => -self.page,
                            _ => self.page,
                        };
                        let Some((at, x)) = self.vertical(&d, offset, w) else {
                            return;
                        };
                        goal = Some(x);
                        at
                    }
                };
                let anchor = if m.shift { d.anchor } else { at };
                d.select(anchor, at);
                if d.mode == 13 {
                    self.state.scroll_away();
                    d.top_row = None;
                }
                self.goal = goal.map(|x| (d.stamp, x));
            }
            _ => return,
        }
        let edit = rev != d.revision;
        drop(d);
        self.changed(edit, cx);
        cx.stop_propagation();
    }
    fn hit(&self, p: Point<Pixels>) -> usize {
        for row in &self.rows {
            if p.y < row.origin.y {
                return row.range.start;
            }
            if p.y < row.origin.y + row.line.size(self.line_height).height {
                let index = hit_line(&row.line, p - row.origin, self.line_height);
                return row.range.start + index.min(row.range.len());
            }
        }
        self.rows.last().map_or(0, |r| r.range.end)
    }
    fn position(&self, i: usize) -> Option<Point<Pixels>> {
        let row = self
            .rows
            .iter()
            .find(|r| r.range.start <= i && i <= r.range.end)?;
        Some(row.origin + caret_point(&row.line, i - row.range.start, self.line_height))
    }
    fn link(&self, i: usize) -> Option<String> {
        let spans = self.state.spans.borrow();
        spans.iter().find(|s| s.range.contains(&i))?.link.clone()
    }
    fn mouse(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.focus, cx);
        let mut d = self.raw.borrow_mut();
        let i = self.hit(e.position);
        if !d.text.is_char_boundary(i) {
            return;
        }
        self.state.pressed.set(d.mode == 13);
        let mut anchor = if e.modifiers.shift { d.anchor } else { i };
        let mut end = i;
        if e.click_count >= 3 {
            if let Some(r) = model::lines(&d.text).find(|r| r.start <= i && i <= r.end) {
                anchor = r.start;
                end = r.end;
            }
        } else if e.click_count == 2 {
            let word = d.word_at(i);
            anchor = word.start;
            end = word.end;
        } else {
            // The click that brings the window back never lifts a limit.
            let lifts = self.link(i).is_some_and(|to| to.starts_with("axio:go-on/"));
            let skips = lifts && crate::ui::brings_to_front(e, w);
            self.drag = (!skips).then_some(i);
        }
        d.select(anchor, end);
        drop(d);
        self.changed(false, cx);
    }
    // A key that ends a word comes together with its text or right after it. By
    // the time the timer runs, it has been handed over.
    fn composed(&mut self, was_marked: bool, cx: &mut Context<Self>) {
        if !self.raw.borrow_mut().composed(was_marked) {
            return;
        }
        self.settled = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ENDED).await;
            let _ = this.update(cx, |this, _| this.raw.borrow_mut().ended = false);
        }));
    }
    fn input(&self, r: Option<Range<usize>>, text: &str, typing: bool, cx: &mut Context<Self>) {
        let mut d = self.raw.borrow_mut();
        if !d.editable() || text.contains('\0') || d.field() && text.contains(model::newline) {
            return;
        }
        if let Some(r) = r.map(|r| bytes(&d.text, r)).or_else(|| d.marked.clone()) {
            d.select(r.start, r.end);
            d.insert(text);
        } else if typing {
            d.type_text(text, std::time::Instant::now());
        } else {
            d.insert(text);
        }
        drop(d);
        self.changed(true, cx);
    }
    fn copy(&self, cx: &mut Context<Self>) {
        let d = self.raw.borrow();
        if !d.range().is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(d.text[d.range()].to_string()));
        }
    }
    // Use the same shaping for painting and movement, even for rows just
    // outside the viewport. A short line clamps the caret, not its goal.
    fn vertical(&self, d: &Document, by: isize, w: &Window) -> Option<(usize, Pixels)> {
        let mut range = line_at(&d.text, d.caret);
        let mut line = self.shape(d, &range, w)?;
        let p = caret_point(&line, d.caret - range.start, self.line_height);
        let x = self
            .goal
            .filter(|(stamp, _)| *stamp == d.stamp)
            .map_or(p.x, |(_, x)| x);
        let mut row = (p.y / self.line_height) as isize + by;
        while row < 0 {
            let Some((before, _)) = d.text[..range.start].grapheme_indices(true).next_back() else {
                return Some((0, x));
            };
            range = line_at(&d.text, before);
            line = self.shape(d, &range, w)?;
            row += line.wrap_boundaries.len() as isize + 1;
        }
        while row > line.wrap_boundaries.len() as isize {
            let Some(separator) = d.text[range.end..].graphemes(true).next() else {
                return Some((d.text.len(), x));
            };
            row -= line.wrap_boundaries.len() as isize + 1;
            range = line_at(&d.text, range.end + separator.len());
            line = self.shape(d, &range, w)?;
        }
        let i = hit_line(
            &line,
            point(x, self.line_height * row as f32),
            self.line_height,
        );
        Some((range.start + i.min(range.len()), x))
    }
    fn shape(&self, d: &Document, r: &Range<usize>, w: &Window) -> Option<WrappedLine> {
        let spans = self.state.spans.borrow();
        let mono = matches!(d.mode, 1 | 2 | 9);
        let selection = d.range();
        let content = &d.text[r.clone()];
        let start = spans.partition_point(|s| s.range.end <= r.start);
        let mut runs = vec![];
        let mut i = r.start;
        let mut current = start;
        loop {
            while current < spans.len() && spans[current].range.end <= i {
                current += 1;
            }
            let span = spans.get(current);
            let mut end = r.end;
            if let Some(s) = span {
                end = end.min(if s.range.start > i {
                    s.range.start
                } else {
                    s.range.end
                });
            }
            for p in [selection.start, selection.end] {
                if p > i {
                    end = end.min(p);
                }
            }
            let style = span.filter(|s| s.range.contains(&i));
            let bits = style.map_or(0, |s| s.style);
            let mut font = if mono || bits & CODE != 0 {
                gpui::font(crate::ui::mono_family())
            } else {
                w.text_style().font()
            };
            if bits & BOLD != 0 {
                font.weight = FontWeight::BOLD;
            }
            if bits & ITALIC != 0 {
                font.style = FontStyle::Italic;
            }
            let color = if bits == KEYWORD_INK || style.is_some_and(|s| s.link.is_some()) {
                STATUS_INFO_FG
            } else if bits & MUTED != 0 {
                TEXT_MUTED
            } else if bits & SUCCESS != 0 {
                STATUS_SUCCESS_FG
            } else if bits & WARNING != 0 {
                STATUS_WARNING_FG
            } else {
                TEXT_PRIMARY
            };
            runs.push(TextRun {
                len: (end - i).max(1),
                font,
                color: color.into(),
                background_color: if selection.contains(&i) {
                    Some(SURFACE_GRIP.into())
                } else {
                    style.filter(|s| s.prompt).map(|_| SURFACE_PROMPT.into())
                },
                underline: None,
                strikethrough: (bits & STRIKE != 0).then_some(StrikethroughStyle::default()),
            });
            i = end;
            if i >= r.end {
                break;
            }
        }
        let string = if content.is_empty() {
            " ".to_owned()
        } else {
            content.to_owned()
        };

        w.text_system()
            .shape_text(
                string.into(),
                self.line_height * (14. / BASE_LINE),
                &runs,
                (!(d.mode == 1 && d.unwrapped)).then_some(self.width),
                None,
            )
            .ok()?
            .pop()
    }
    fn paint(&mut self, b: Bounds<Pixels>, w: &mut Window, cx: &mut Context<Self>) {
        let mut d = self.raw.borrow_mut();
        let d = &mut *d;
        let scale = w.rem_size() / px(16.);
        let next_line = px((BASE_LINE * scale).round());
        let resized = next_line != self.line_height;
        let ruler = matches!(d.mode, 1 | 2);
        let gutter = if ruler {
            px(56.) * scale
        } else {
            px(super::TEXT_LEFT)
        };
        let width = (b.size.width - gutter - px(6.)).max(px(8.));
        // Keep the old top character in view while a wrapped paragraph
        // reflows. A new buffer, explicit reveal or live tail takes priority.
        let anchor = if (d.mode == 1 || (d.mode == 13 && !self.state.follows(d)))
            && !d.reveal
            && (resized || width != self.width || d.revision != self.painted_revision)
        {
            d.top_row
                .map(|(at, dy)| (at, dy.min(f32::from(next_line) as usize - 1)))
        } else if resized
            && d.revision == self.painted_revision
            && !d.reveal
            && d.scroll != 0
            && d.scroll != usize::MAX
        {
            self.rows.first().map(|row| {
                let offset = (self.top - row.origin.y).max(px(0.));
                let i = hit_line(&row.line, point(px(0.), offset), self.line_height);
                (
                    row.range.start + i,
                    f32::from(offset) as usize % (f32::from(self.line_height) as usize),
                )
            })
        } else {
            None
        };
        if resized {
            self.goal = None;
            self.line_height = next_line;
        }
        // Larger text, a pane beside the chat or a longer prompt can push the
        // end out of view. None of them is somebody scrolling up to read.
        if (resized
            || width != self.width
            || b.size.height != self.height
            || d.revision != self.painted_revision)
            && d.mode == 13
            && self.state.follows(d)
            && !d.reveal
        {
            d.scroll = usize::MAX;
        }
        self.top = b.top();
        if d.revision != self.painted_revision {
            if d.mode == 1 {
                *self.state.spans.borrow_mut() = syntax::spans(&d.key, &d.text)
                    .into_iter()
                    .map(|(range, ink)| Span {
                        range,
                        prompt: false,
                        link: None,
                        style: match ink {
                            syntax::KEYWORD => KEYWORD_INK,
                            syntax::STRING => SUCCESS,
                            syntax::COMMENT => MUTED,
                            _ => WARNING,
                        },
                    })
                    .collect();
            } else if d.mode == 2 {
                self.state.spans.borrow_mut().clear();
            }
        }
        let grew = d.revision != self.painted_revision;
        self.painted_revision = d.revision;
        self.width = width;
        self.height = b.size.height;
        self.page = ((b.size.height / self.line_height) as isize - 1).max(1);
        let height = f32::from(b.size.height).max(1.) as usize;
        let selection = d.range();
        let mut y = 0;
        let mut rows = std::collections::VecDeque::new();
        let mut max = 0;
        let follow = d.scroll == usize::MAX;
        let sent = self.state.sent.take();
        if sent != 0 && follow {
            self.state.ask(sent);
        }
        let question = self.state.question_at();
        let mut question_top = None;
        let mut anchor = anchor.filter(|_| !follow);
        let caret = d.caret;
        for (index, r) in model::lines(&d.text).enumerate() {
            let Some(line) = self.shape(d, &r, w) else {
                continue;
            };
            let h = f32::from(line.size(self.line_height).height) as usize;
            if question == Some(r.start) {
                question_top = Some(sent_top(y, scale));
            }
            if let Some((at, dy)) = anchor
                && r.start <= at
                && at <= r.end
                && d.text.is_char_boundary(at)
            {
                d.scroll = y
                    + f32::from(caret_point(&line, at - r.start, self.line_height).y) as usize
                    + dy;
                anchor = None;
            }
            if d.reveal && r.start <= caret && caret <= r.end {
                let point = caret_point(&line, caret - r.start, self.line_height);
                if d.unwrapped && d.mode == 1 {
                    let x = f32::from(point.x);
                    d.left = d.left.min(x).max(x - f32::from(self.width) + 3.);
                }
                let top = y + f32::from(point.y) as usize;
                // Leave a keyboard target above Latest. The document still
                // clamps to its full height, so reaching the end hides it.
                let visible = if d.mode == 13 && !self.state.pressed.get() {
                    height - crate::transcript::latest_strip(height as f32, scale)
                } else {
                    height
                };
                d.scroll = d
                    .scroll
                    .min(top)
                    .max((top + f32::from(self.line_height) as usize).saturating_sub(visible));
                d.reveal = false;
            }
            max = (y + h).saturating_sub(height);
            rows.push_back((index, r, y, line));
            y += h;
            // Retain only rows that can still be visible after bottom
            // clamping, including when following a long streaming reply.
            while rows.get(1).is_some_and(|row| row.2 <= max.min(d.scroll)) {
                rows.pop_front();
            }
            if !follow
                && !d.reveal
                && anchor.is_none()
                && d.mode != 3
                && y > d.scroll.saturating_add(height)
            {
                break;
            }
        }
        // Keep enough scroll extent for the question to stand at the top.
        // Manual scrolling still uses the requested offset, even before the
        // reply fills the space below it. New words that need more end it. A
        // smaller window or larger text can be taken back, so they don't.
        if let Some(top) = question_top {
            if grew && follow && max > top {
                self.state.question.set(0);
            }
            max = max.max(top);
        }
        d.scroll = d.scroll.min(max);
        if d.unwrapped && d.mode == 1 {
            let extent = rows
                .iter()
                .map(|(_, _, _, line)| {
                    f32::from(line.size(self.line_height).width - self.width) + 3.
                })
                .fold(0.0_f32, f32::max);
            d.left = d.left.clamp(0., extent);
        } else {
            d.left = 0.;
        }
        if d.mode == 13 {
            self.state
                .painted(d, d.scroll == max && y <= height + d.scroll);
        }
        if d.mode == 3 && (self.state.height.replace(y) != y || resized) {
            self.state.line.set(f32::from(self.line_height) as usize);
            self.state.changed(false);
        }
        self.rows.clear();
        for (index, range, offset, line) in rows {
            let origin = b.origin + point(gutter - px(d.left), px(offset as f32 - d.scroll as f32));
            if origin.y >= b.bottom() {
                break;
            }
            if origin.y + line.size(self.line_height).height <= b.top() {
                continue;
            }
            if ruler {
                let (label, ink) = if d.mode == 2 {
                    let mark = d.review_marks.get(index).copied().unwrap_or(b' ');
                    let (symbol, foreground, background) = match mark & !crate::project::NO_EOL {
                        b'+' => ("+", STATUS_SUCCESS_FG, Some(DIFF_ADDED_BG)),
                        b'-' => ("−", STATUS_DANGER_FG, Some(DIFF_REMOVED_BG)),
                        _ => ("", TEXT_MUTED, None),
                    };
                    if let Some(bg) = background {
                        w.paint_quad(fill(
                            Bounds::new(
                                point(b.left(), origin.y),
                                size(b.size.width, line.size(self.line_height).height),
                            ),
                            bg,
                        ));
                    }
                    let eof = if mark & crate::project::NO_EOL != 0 {
                        " EOF"
                    } else {
                        ""
                    };
                    (format!("{symbol}{eof}"), foreground)
                } else {
                    ((index + 1).to_string(), TEXT_MUTED)
                };
                let run = TextRun {
                    len: label.len(),
                    font: gpui::font(crate::ui::mono_family()),
                    color: ink.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let gutter_line =
                    w.text_system()
                        .shape_line(label.into(), px(12.) * scale, &[run], None);
                let _ = gutter_line.paint(
                    point(b.left() + px(3.), origin.y),
                    self.line_height,
                    TextAlign::Right,
                    Some(gutter - px(13.)),
                    w,
                    cx,
                );
            }
            let mask = (d.mode == 1 && d.unwrapped).then_some(ContentMask {
                bounds: Bounds::new(
                    b.origin + point(gutter, px(0.)),
                    size(self.width, b.size.height),
                ),
            });
            w.with_content_mask(mask, |w| {
                let _ =
                    line.paint_background(origin, self.line_height, TextAlign::Left, None, w, cx);
                let _ = line.paint(origin, self.line_height, TextAlign::Left, None, w, cx);
            });
            self.rows.push(Row {
                range,
                origin,
                line,
            });
        }
        let clock = self.state.elapsed.borrow();
        let pause = self.state.thinking.get().then_some("Thinking");
        for (index, label) in [
            (self.state.clock.get(), clock.as_deref()),
            (self.state.pause.get(), pause),
        ] {
            let (Some(at), Some(label)) = (index.and_then(|i| self.position(i)), label) else {
                continue;
            };
            let run = TextRun {
                len: label.len(),
                font: w.text_style().font(),
                color: TEXT_MUTED.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line =
                w.text_system()
                    .shape_line(label.to_owned().into(), px(12.) * scale, &[run], None);
            let _ = line.paint(at, self.line_height, TextAlign::Left, None, w, cx);
        }
        // Paint on the Copy link without changing selectable text or wraps.
        if let Some((start, end)) = self.state.copied.get()
            && let (Some(at), Some(to)) = (self.position(start), self.position(end))
            && at.y == to.y
        {
            let width = to.x - at.x;
            let fill_color = if selection.contains(&start) {
                SURFACE_GRIP
            } else {
                SURFACE_PANEL
            };
            w.paint_quad(fill(
                Bounds::new(at, size(width, self.line_height)),
                fill_color,
            ));
            let run = TextRun {
                len: "Copied".len(),
                font: w.text_style().font(),
                color: STATUS_SUCCESS_FG.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            // Adjacent actions are separated by three spaces.
            let label = |size| {
                w.text_system()
                    .shape_line("Copied".into(), size, std::slice::from_ref(&run), None)
            };
            let size = px(14.) * scale;
            let full = label(size);
            let room = (width + px(6.) * scale).min(b.right() - at.x);
            let label = if full.width > room {
                label(size * (room / full.width))
            } else {
                full
            };
            let _ = label.paint(at, self.line_height, TextAlign::Left, None, w, cx);
        }
        // A hidden tab can reflow before its next draw. Remember the top
        // character even when the caret is far outside the visible rows.
        if matches!(d.mode, 1 | 13) {
            d.top_row = self.rows.first().map(|row| {
                let dy = f32::from(b.top() - row.origin.y).max(0.) as usize;
                let height = f32::from(self.line_height) as usize;
                let at = (dy / height)
                    .checked_sub(1)
                    .and_then(|i| row.line.wrap_boundaries.get(i))
                    .map_or(0, |wrap| boundary(&row.line, wrap));
                (row.range.start + at, dy % height)
            });
        }
        if d.editable()
            && selection.is_empty()
            && self.focus.is_focused(w)
            && let Some(origin) = self.position(caret)
            && origin.x >= b.left() + gutter
        {
            w.paint_quad(fill(
                Bounds::new(origin, size(px(1.5), self.line_height)),
                TEXT_PRIMARY,
            ));
        }
    }
}

impl Render for Pane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let d = self.raw.borrow();
        let role = if !d.editable() {
            Role::Document
        } else if d.field() {
            Role::TextInput
        } else {
            Role::MultilineTextInput
        };
        div()
            .id("text-pane")
            .role(role)
            .aria_label(d.name)
            .aria_value(d.text.clone())
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .cursor_text()
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &crate::Copy, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &crate::Cut, _, cx| {
                this.copy(cx);
                let mut d = this.raw.borrow_mut();
                if d.editable() && !d.range().is_empty() {
                    d.insert("");
                    this.changed(true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &crate::Paste, w, cx| {
                if let Some(item) = cx.read_from_clipboard() {
                    this.paste(item, w, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &crate::Undo, _, cx| {
                this.raw.borrow_mut().history(false);
                this.changed(true, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::Redo, _, cx| {
                this.raw.borrow_mut().history(true);
                this.changed(true, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::SelectAll, _, cx| {
                let mut d = this.raw.borrow_mut();
                let len = d.text.len();
                d.select(0, len);
                this.changed(false, cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button.is_none() {
                    this.drag = None;
                    this.state.released();
                } else if this.drag.is_some() && e.dragging() {
                    let i = this.hit(e.position);
                    let mut d = this.raw.borrow_mut();
                    let anchor = d.anchor;
                    if d.text.is_char_boundary(i) {
                        d.select(anchor, i);
                        this.changed(false, cx);
                    }
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.drag = None;
                    this.state.released();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e: &MouseUpEvent, _, _| {
                    this.state.released();
                    let i = this.hit(e.position);
                    if this.drag.take() == Some(i)
                        && this.raw.borrow().range().is_empty()
                        && let Some(link) = this.link(i)
                    {
                        this.state.events.link(link);
                    }
                }),
            )
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                let mut d = this.raw.borrow_mut();
                d.reveal = false;
                if d.mode == 13 {
                    // A reply can arrive before paint records the new scroll.
                    this.state.scroll_away();
                    d.top_row = None;
                }
                if d.mode == 1 && d.unwrapped {
                    d.left -= f32::from(e.delta.pixel_delta(this.line_height).x);
                }
                d.scroll = d.scroll.saturating_add_signed(-f32::from(
                    e.delta.pixel_delta(this.line_height).y,
                ) as isize);
                cx.notify();
                cx.stop_propagation();
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, cx| {
                        let focus = entity.read(cx).focus.clone();
                        w.handle_input(&focus, ElementInputHandler::new(b, entity.clone()), cx);
                        entity.update(cx, |pane, cx| pane.paint(b, w, cx));
                    },
                )
                .size_full(),
            )
    }
}

fn units(text: &str, r: Range<usize>) -> Range<usize> {
    text[..r.start].encode_utf16().count()..text[..r.end].encode_utf16().count()
}
fn bytes(text: &str, r: Range<usize>) -> Range<usize> {
    model::utf8(text, r.start)..model::utf8(text, r.end)
}
impl EntityInputHandler for Pane {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let d = self.raw.borrow();
        let r = bytes(&d.text, r);
        *adjusted = Some(units(&d.text, r.clone()));
        d.text.get(r).map(str::to_string)
    }
    fn selected_text_range(
        &mut self,
        ignore: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let d = self.raw.borrow();
        (d.editable() || !ignore).then(|| UTF16Selection {
            range: units(&d.text, d.range()),
            reversed: d.anchor > d.caret,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let d = self.raw.borrow();
        d.marked.clone().map(|r| units(&d.text, r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let was = self.raw.borrow_mut().marked.take().is_some();
        self.composed(was, cx);
        self.changed(false, cx);
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was = self.raw.borrow().marked.is_some();
        self.input(r, text, true, cx);
        self.composed(was, cx);
    }
    fn paste(&mut self, item: ClipboardItem, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.raw.borrow().mode, 0 | 3) {
            let pictures = crate::pictures::copied(&item);
            if !pictures.is_empty() {
                self.state.pictures.borrow_mut().extend(pictures);
                return self.changed(false, cx);
            }
        }
        if let Some(text) = item.text() {
            self.input(None, &text, false, cx);
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (rev, was) = {
            let d = self.raw.borrow();
            (d.revision, d.marked.is_some())
        };
        self.input(r, text, false, cx);
        let mut d = self.raw.borrow_mut();
        if d.revision != rev && !text.is_empty() {
            let start = d.caret - text.len();
            d.marked = Some(start..d.caret);
            if let Some(sel) = selection {
                let sel = bytes(text, sel);
                d.select(start + sel.start, start + sel.end);
            }
        }
        // A Compose key marks nothing. Its press comes before anything else runs.
        d.begins = text.is_empty() && !was;
        if d.begins {
            cx.spawn(async move |this, cx| {
                let _ = this.update(cx, |this, _| this.raw.borrow_mut().begins = false);
            })
            .detach();
        }
        drop(d);
        self.composed(was, cx);
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = bytes(&self.raw.borrow().text, r);
        let p = self.position(r.start)?;
        let end = self.position(r.end).unwrap_or(p);
        Some(Bounds::new(
            p,
            size((end.x - p.x).max(px(1.)), self.line_height),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(
            self.raw
                .borrow()
                .text
                .get(..self.hit(p))?
                .encode_utf16()
                .count(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::sent_top;
    #[test]
    fn a_sent_question_has_room_above_it_at_every_text_size() {
        assert_eq!(sent_top(0, 1.), 0);
        assert_eq!(sent_top(100, 0.85), 90);
        assert_eq!(sent_top(100, 1.), 88);
        assert_eq!(sent_top(100, 1.5), 82);
    }
}

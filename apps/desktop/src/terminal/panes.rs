//! Only the selected pane owns focus, marked text and keyboard actions.
use super::*;
use crate::Command;
use crate::theme::*;
use crate::ui::{column, dot, mono_family, muted, row, sidebar_width};
use gpui::{AnyElement, Pixels, Role, Size, div};

pub(super) fn split_width(area: Pixels, cell: Size<Pixels>) -> Option<Pixels> {
    // The outer panel already budgets one pair of 13px gutters.
    let inner = (area - px(28.)) * 0.5;
    (inner >= cell.width * 36.).then_some(inner)
}

fn heading(height: Pixels, cell: Size<Pixels>) -> Pixels {
    if height >= px(52.) + cell.height * 4. {
        cell.height + px(4.)
    } else {
        px(0.)
    }
}

impl Axio {
    pub(crate) fn fits_terminal_pair(&self, window: &Window, cx: &App) -> bool {
        let width = window.viewport_size().width;
        let sidebar = if self.layout.sidebar {
            sidebar_width(self.layout.sidebar_width, width)
        } else {
            px(0.)
        };
        split_width(
            width - sidebar - px(46.),
            terminal_cell(cx, self.text_size.factor()),
        )
        .is_some()
    }

    pub(crate) fn resize_terminals(&mut self, width: Pixels, height: Pixels, cell: Size<Pixels>) {
        let panes = self
            .work()
            .terminals
            .pair()
            .and_then(|_| split_width(width, cell));
        let (rows, cols) = if let Some(inner) = panes {
            grid_size(inner, height - heading(height, cell), cell)
        } else {
            grid_size(width, height, cell)
        };
        if let Some(shell) = self.work_mut().shell_mut() {
            shell.resize(rows, cols);
        }
        if panes.is_some()
            && let Some(shell) = self.work_mut().terminals.partner_mut()
        {
            shell.resize(rows, cols);
        }
    }

    pub(super) fn terminal_panes(
        &self,
        active: AnyElement,
        width: Pixels,
        height: Pixels,
        cell: Size<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tabs = &self.work().terminals;
        let Some(pair) = tabs.pair().filter(|_| split_width(width, cell).is_some()) else {
            return active;
        };
        let id = tabs.partner().unwrap();
        let shell = tabs.partner_shell().unwrap();
        let screen = shell.parser.screen();
        let label = |tab| {
            let (n, _, running) = tabs.list().find(|(_, key, _)| *key == tab).unwrap();
            let name = tabs.label(tab).unwrap_or_else(|| tabs.shell_name(tab));
            format!("{n} · {name}{}", if running { "" } else { " · Exited" })
        };
        let current = move |app: &Axio| {
            app.work().panel
                && app.find.output.is_none()
                && app.work().terminals.pair() == Some(pair)
                && app.work().terminals.partner() == Some(id)
        };
        let other = column()
            .id(("terminal-grid", id))
            .role(Role::Terminal)
            .aria_label(format!("Terminal {}. Select to focus.", label(id)))
            .when(window.is_a11y_active(), |s| s.aria_value(screen.contents()))
            .flex_1()
            .px(px(13.))
            .overflow_hidden()
            .font_family(mono_family())
            .text_size(type_size(13.))
            .line_height(cell.height)
            .cursor_pointer()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |app, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    if current(app) && app.fits_terminal_pair(w, cx) {
                        app.act(Command::Terminal(terminal::Command::Select(id)), w, cx);
                    }
                }),
            )
            .on_scroll(cx.listener(move |app, e: &gpui::ScrollEvent, w, cx| {
                let dy = f32::from(e.delta.pixel_delta(cell.height).y);
                if current(app)
                    && app.fits_terminal_pair(w, cx)
                    && let Some(shell) = app.work_mut().terminals.partner_mut()
                    && shell.scroll_pixels(dy, cell.height.into())
                {
                    cx.notify();
                }
            }))
            .children((0..screen.size().0.get()).map(|y| {
                div()
                    .h(cell.height)
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .child(terminal_line(screen, y, false, shell.selected.range()))
            }))
            .into_any_element();
        let h = heading(height, cell);
        let pane = |tab, grid: AnyElement| {
            let selected = tab != id;
            column()
                .flex_1()
                .overflow_hidden()
                .when(h > px(0.), |s| {
                    s.child(
                        row()
                            .h(h)
                            .flex_shrink_0()
                            .px(px(12.))
                            .gap(px(7.))
                            .when(selected, |s| s.bg(SURFACE_SELECTED).child(dot(FOCUS_RING)))
                            .child(muted(label(tab)).truncate())
                            .when(selected, |s| s.child(muted("Selected"))),
                    )
                })
                .child(grid)
        };
        let (left, right) = if pair[0] == id {
            (other, active)
        } else {
            (active, other)
        };
        let panes = div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(pane(pair[0], left))
            .child(div().w(px(2.)).flex_shrink_0().bg(BORDER_DEFAULT))
            .child(pane(pair[1], right));
        #[cfg(feature = "navigation-trial")]
        let panes = panes.on_children_prepainted(runner::terminal_panes);
        panes.into_any_element()
    }
}

#[test]
fn split_terminal_width_accounts_for_both_gutters_and_zoom() {
    let cell = size(px(8.), px(18.));
    assert!(split_width(px(450.), cell).is_none());
    assert!(split_width(px(700.), size(px(12.), px(27.))).is_none());
    let width = split_width(px(700.), cell).unwrap();
    assert!(width >= px(320.) && width * 2. + px(26.) <= px(700.));
}

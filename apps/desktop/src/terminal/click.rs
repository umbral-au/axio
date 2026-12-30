use super::*;
use crate::Command;
use gpui::{Pixels, Point, TextLayout};
use std::rc::Rc;

pub(crate) struct Frame {
    target: work::OutputTarget,
    mark: terminal::composition::Mark,
    grid: terminal::Grid,
    layouts: Vec<TextLayout>,
}

pub(crate) struct TerminalPress {
    target: work::OutputTarget,
    position: Point<Pixels>,
    token: String,
}

impl TerminalPress {
    pub(super) fn near(&self, position: Point<Pixels>) -> bool {
        let d = self.position - position;
        d.x.abs() <= px(3.) && d.y.abs() <= px(3.)
    }

    pub(super) fn matches(&self, up: &Self) -> bool {
        self.target == up.target && self.token == up.token && self.near(up.position)
    }

    pub(super) fn command(self) -> Command {
        Command::Terminal(terminal::Command::OpenOutputAt(self.target, self.token))
    }
}

impl Frame {
    pub(crate) fn hover(
        &self,
        app: &mut Axio,
        position: Point<Pixels>,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Axio>,
    ) {
        let linked = modifiers == gpui::Modifiers::secondary_key(cx)
            && self.press(app, position, cx).is_some();
        if linked != app.grid_link {
            app.grid_link = linked;
            cx.notify();
        }
    }

    pub(super) fn new(app: &Axio, layouts: Vec<TextLayout>, cx: &App) -> Self {
        let shell = app.work().shell().unwrap();
        Self {
            target: app.output_target(cx),
            mark: shell.mark.clone(),
            grid: terminal::Grid::new(shell.parser.screen()),
            layouts,
        }
    }

    pub(super) fn press(
        &self,
        app: &mut Axio,
        position: Point<Pixels>,
        cx: &App,
    ) -> Option<TerminalPress> {
        if app.output_target(cx) != self.target {
            return None;
        }
        let shell = app.work_mut().shell_mut()?;
        if !Rc::ptr_eq(&shell.mark, &self.mark) || !self.mark.borrow().text.is_empty() {
            return None;
        }
        // Use the painted glyph advances. A fallback glyph can occupy a
        // different width from the nominal number of terminal cells.
        let row = self
            .layouts
            .iter()
            .position(|layout| layout.bounds().contains(&position))?;
        let byte = self.layouts[row].index_for_position(position).ok()?;
        let token = self
            .grid
            .diagnostic(&mut shell.parser, row as u16, byte, |y| {
                self.layouts[usize::from(y)].text()
            })?;
        Some(TerminalPress {
            target: self.target.clone(),
            position,
            token,
        })
    }
}

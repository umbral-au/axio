//! How the layout of an open project is taken and given back.
use super::*;
use crate::storage::layout::{DOCK_UNSET, MAX_CURSOR, MAX_TABS, allowed};
use crate::{Axio, px};

impl Axio {
    pub fn apply_panes(&mut self, panes: Panes) {
        self.set_text_size(panes.text_size);
        self.layout.sidebar = panes.visible;
        self.layout.sidebar_chosen = panes.visible;
        self.layout.sidebar_width = px(f32::from(panes.sidebar));
        self.layout.dock_width = (panes.dock != DOCK_UNSET).then(|| px(f32::from(panes.dock)));
        self.layout.terminal_height = panes.terminal.map(|h| px(f32::from(h)));
    }

    pub(crate) fn current_panes(&self) -> Panes {
        let size = |v| f32::from(v).round().clamp(1., 16384.) as u16;
        Panes {
            visible: self.layout.sidebar,
            text_size: self.text_size,
            sidebar: size(self.layout.sidebar_width),
            dock: self.layout.dock_width.map_or(DOCK_UNSET, size),
            terminal: self.layout.terminal_height.map(size),
        }
    }

    pub fn capture_layout(&mut self) {
        if self.project().panes.is_some() {
            self.project_mut().panes = Some(self.current_panes());
        }
        let p = &mut self.projects[self.index];
        if p.editing() && !p.review {
            p.positions
                .insert(p.active.clone().unwrap(), self.document.cursor());
        }
    }
}

impl Layout {
    pub fn collect(p: &Project) -> Option<Self> {
        let panes = p.panes?;
        // An edit can outgrow the file limit. Reading refuses larger cursors.
        let cursor = |s: &String| p.positions.get(s).map_or(0, |at| (*at).min(MAX_CURSOR));
        let mut tabs = p
            .tabs
            .iter()
            .filter(|s| allowed(s))
            .rev()
            .take(MAX_TABS)
            .map(|s| (s.clone(), cursor(s)))
            .collect::<Vec<_>>();
        tabs.reverse();
        let active = p.active.clone().filter(|s| allowed(s));
        if let Some(name) = &active
            && !tabs.iter().any(|(s, _)| s == name)
        {
            if tabs.len() == MAX_TABS {
                tabs.remove(0);
            }
            tabs.insert(0, (name.clone(), cursor(name)));
        }
        Some(Self {
            panes,
            tabs,
            active,
        })
    }

    pub fn restore(&self, p: &mut Project) {
        p.panes = Some(self.panes);
        let previous = p.active.clone();
        let mut order = Vec::new();
        for (name, cursor) in &self.tabs {
            // Restore clean files through the ordinary bounded, link-safe reader.
            if !p.buffers.contains_key(name) && p.select(name).is_err() {
                continue;
            }
            let text = &p.buffers[name].text;
            let mut offset = 0;
            for ch in text.chars() {
                if offset + ch.len_utf16() > *cursor {
                    break;
                }
                offset += ch.len_utf16();
            }
            p.positions.entry(name.clone()).or_insert(offset);
            order.push(name.clone());
        }
        p.tabs.retain(|s| !order.contains(s));
        order.append(&mut p.tabs);
        p.tabs = order;
        p.active = self
            .active
            .clone()
            .filter(|s| p.tabs.contains(s))
            .or(previous)
            .or_else(|| p.tabs.last().cloned());
        if p.active.is_some() {
            p.dock = Some(project::Dock::Editor);
            p.review = false;
        }
    }
}

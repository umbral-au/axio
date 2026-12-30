// Optional project metadata shares the draft store's lease, expiry and erase.
use super::*;
use crate::{Axio, px};

const MAX_TABS: usize = 16;
const MAX_CURSOR: usize = 1024 * 1024;
// What every version saves while nobody has chosen a width for the pane.
const DOCK_UNSET: u16 = 400;

#[derive(Clone, Copy, PartialEq)]
pub struct Panes {
    visible: bool,
    text_size: crate::theme::TextSize,
    sidebar: u16,
    pub(super) dock: u16,
    terminal: Option<u16>,
}

impl Default for Panes {
    fn default() -> Self {
        Self {
            visible: true,
            text_size: Default::default(),
            sidebar: 242,
            dock: DOCK_UNSET,
            terminal: None,
        }
    }
}

impl Panes {
    pub(super) fn json(self) -> Value {
        json!({"visible":self.visible,"text_percent":self.text_size.percent(),"sidebar":self.sidebar,"dock":self.dock,"terminal":self.terminal})
    }
    pub(super) fn parse(state: &Value) -> Option<Self> {
        let size = |v: &Value| {
            v.as_u64()
                .filter(|n| (1..=16384).contains(n))
                .map(|n| n as u16)
        };
        Some(Self {
            visible: state["visible"].as_bool()?,
            text_size: match state.get("text_percent") {
                None => Default::default(),
                Some(v) => crate::theme::TextSize::read(v.as_u64()?)?,
            },
            sidebar: size(&state["sidebar"])?,
            dock: size(&state["dock"])?,
            terminal: if state["terminal"].is_null() {
                None
            } else {
                Some(size(&state["terminal"])?)
            },
        })
    }
}

impl Axio {
    pub fn apply_panes(&mut self, panes: Panes) {
        self.set_text_size(panes.text_size);
        self.sidebar = panes.visible;
        self.sidebar_width = px(f32::from(panes.sidebar));
        self.dock_width = (panes.dock != DOCK_UNSET).then(|| px(f32::from(panes.dock)));
        self.terminal_height = panes.terminal.map(|h| px(f32::from(h)));
    }

    pub(super) fn current_panes(&self) -> Panes {
        let size = |v| f32::from(v).round().clamp(1., 16384.) as u16;
        Panes {
            visible: self.sidebar,
            text_size: self.text_size,
            sidebar: size(self.sidebar_width),
            dock: self.dock_width.map_or(DOCK_UNSET, size),
            terminal: self.terminal_height.map(size),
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

#[derive(Clone, PartialEq)]
pub(super) struct Layout {
    panes: Panes,
    tabs: Vec<(String, usize)>,
    active: Option<String>,
}

pub(super) fn allowed(name: &str) -> bool {
    name.len() <= 4096
        && project::visible(Path::new(name))
        && project::relative_name(Path::new(name)) == name
        && !sensitive_name(name)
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

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.tabs.iter().map(|(name, _)| name)
    }

    pub fn json(&self) -> Value {
        let mut state = self.panes.json();
        state["version"] = json!(1);
        state["tabs"] = json!(self.tabs);
        state["active"] = json!(self.active);
        state
    }

    pub fn read(row: &Value, now: u64) -> Option<(Self, u64)> {
        let time = row["changed"].as_u64()?;
        let state = &row["state"];
        let items = state["tabs"].as_array()?;
        if now.checked_sub(time)? >= TTL || state["version"] != 1 || items.len() > MAX_TABS {
            return None;
        }
        let panes = Panes::parse(state)?;
        let mut tabs = Vec::new();
        for item in items {
            let name = item[0].as_str()?;
            let at = item[1].as_u64()?;
            if !allowed(name) || at > MAX_CURSOR as u64 || tabs.iter().any(|(s, _)| s == name) {
                return None;
            }
            tabs.push((name.to_owned(), at as usize));
        }
        let active = state["active"]
            .as_str()
            .filter(|s| tabs.iter().any(|(name, _)| name == s))
            .map(str::to_owned);
        Some((
            Self {
                panes,
                tabs,
                active,
            },
            time,
        ))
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

#[test]
fn legacy_panes_default_to_normal_text_and_bad_sizes_are_refused() {
    let mut row = json!({"changed":1, "state":{"version":1,"visible":true,"sidebar":242,
        "dock":400,"terminal":null,"tabs":[],"active":null}});
    let read =
        |row: &Value| Layout::read(row, 2).map(|(layout, _)| layout.json()["text_percent"].clone());
    assert_eq!(read(&row), Some(json!(100)));
    for n in [85, 90, 100, 110, 120, 130, 140, 150] {
        row["state"]["text_percent"] = json!(n);
        assert_eq!(read(&row), Some(json!(n)));
    }
    for bad in [
        json!(84),
        json!(101),
        json!(151),
        json!(0),
        json!("125"),
        json!(null),
    ] {
        row["state"]["text_percent"] = bad;
        assert!(read(&row).is_none());
    }
}

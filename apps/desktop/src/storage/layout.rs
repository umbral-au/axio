// Optional project metadata shares the draft store's lease, expiry and erase.
use super::*;

pub(crate) const MAX_TABS: usize = 16;
pub(crate) const MAX_CURSOR: usize = 1024 * 1024;
// What every version saves while nobody has chosen a width for the pane.
pub(crate) const DOCK_UNSET: u16 = 400;

#[derive(Clone, Copy, PartialEq)]
pub struct Panes {
    pub(crate) visible: bool,
    pub(crate) text_size: crate::theme::TextSize,
    pub(crate) sidebar: u16,
    pub(crate) dock: u16,
    pub(crate) terminal: Option<u16>,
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

#[derive(Clone, PartialEq)]
pub(crate) struct Layout {
    pub(crate) panes: Panes,
    pub(crate) tabs: Vec<(String, usize)>,
    pub(crate) active: Option<String>,
}

pub(crate) fn allowed(name: &str) -> bool {
    name.len() <= 4096
        && project::visible(Path::new(name))
        && project::relative_name(Path::new(name)) == name
        && !sensitive_name(name)
}

impl Layout {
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

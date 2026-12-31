//! Named colour roles for the workspace.
//!
//! Views take every colour from here, so a palette changes in one place and
//! the tests below hold each pairing that a view draws to a contrast floor:
//! 4.5:1 for text and 3:1 for the focus ring and status marks.

use gpui::Rgba;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TextSize(u8);
impl Default for TextSize {
    fn default() -> Self {
        Self(100)
    }
}
impl TextSize {
    const STEPS: [u8; 8] = [85, 90, 100, 110, 120, 130, 140, 150];
    pub fn read(n: u64) -> Option<Self> {
        let n = u8::try_from(n).ok()?;
        Self::STEPS.contains(&n).then_some(Self(n))
    }
    pub fn percent(self) -> u8 {
        self.0
    }
    pub fn factor(self) -> f32 {
        f32::from(self.0) / 100.
    }
    pub fn step(self, larger: bool) -> Self {
        let i = Self::STEPS.binary_search(&self.0).unwrap();
        let next = if larger {
            (i + 1).min(Self::STEPS.len() - 1)
        } else {
            i.saturating_sub(1)
        };
        Self(Self::STEPS[next])
    }
}

pub fn type_size(points: f32) -> gpui::Rems {
    gpui::rems(points / 16.)
}

const fn solid(rgb: u32) -> Rgba {
    tint(rgb, 0xff)
}
const fn tint(rgb: u32, alpha: u8) -> Rgba {
    Rgba {
        r: ((rgb >> 16) & 0xff) as f32 / 255.,
        g: ((rgb >> 8) & 0xff) as f32 / 255.,
        b: (rgb & 0xff) as f32 / 255.,
        a: alpha as f32 / 255.,
    }
}

pub const SURFACE_CANVAS: Rgba = solid(0x151822);
pub const SURFACE_PANEL: Rgba = solid(0x101115);
pub const SURFACE_RAISED: Rgba = solid(0x1c202a);
pub const SURFACE_SUNKEN: Rgba = solid(0x12141a);
pub const SURFACE_INPUT: Rgba = solid(0x1b1d23);
pub const SURFACE_PROMPT: Rgba = solid(0x20293b);
pub const SURFACE_TERMINAL: Rgba = solid(0x101217);
pub const SURFACE_DISABLED: Rgba = solid(0x292e3a);
pub const SURFACE_SIDEBAR_START: Rgba = solid(0x142347);
pub const SURFACE_SIDEBAR_END: Rgba = solid(0x131925);
// Laid over another surface.
pub const SURFACE_TINT: Rgba = tint(0xffffff, 0x12);
pub const SURFACE_HOVER: Rgba = tint(0xffffff, 0x18);
pub const SURFACE_ACTIVE: Rgba = tint(0xffffff, 0x26);
pub const SURFACE_SELECTED: Rgba = tint(0x8caeff, 0x38);
/// In a list with the keyboard: the row that Return takes, and the fainter one
/// under the pointer, which only a click takes.
pub const SURFACE_CHOSEN: Rgba = tint(0x8caeff, 0x40);
pub const SURFACE_POINTED: Rgba = tint(0xffffff, 0x08);
pub const SURFACE_GRIP: Rgba = tint(0x83aaff, 0x66);

pub const TEXT_PRIMARY: Rgba = solid(0xf0f2f7);
pub const TEXT_SECONDARY: Rgba = solid(0xc1c8d8);
pub const TEXT_MUTED: Rgba = solid(0xa9b2c4);
pub const TEXT_TERMINAL: Rgba = solid(0xdbe1ef);
pub const ICON: Rgba = solid(0xc5d3f0);

pub const BORDER_DEFAULT: Rgba = solid(0x2b2e37);
pub const BORDER_SUBTLE: Rgba = solid(0x262932);
pub const BORDER_STRONG: Rgba = solid(0x5d667c);
pub const BORDER_ON_TINT: Rgba = tint(0xffffff, 0x19);

pub const ACTION_PRIMARY: Rgba = solid(0x345fcc);
pub const ACTION_PRIMARY_TEXT: Rgba = solid(0xffffff);
pub const ACTION_SECONDARY: Rgba = solid(0x242932);
pub const ACTION_DANGER: Rgba = solid(0x763d50);

/// The colours of a button that stands out: at rest, under the mouse and held
/// down. Each is solid, because the grey that marks other buttons would hide
/// the fill and make this one look switched off.
#[derive(Clone, Copy)]
pub struct Fill {
    pub rest: Rgba,
    pub hover: Rgba,
    pub press: Rgba,
    pub text: Rgba,
}
pub const PRIMARY: Fill = Fill {
    rest: ACTION_PRIMARY,
    hover: solid(0x3d69d6),
    press: solid(0x284da9),
    text: ACTION_PRIMARY_TEXT,
};
pub const DANGER: Fill = Fill {
    rest: ACTION_DANGER,
    hover: solid(0x87475c),
    press: solid(0x623243),
    text: TEXT_PRIMARY,
};
pub const RUNNING: Fill = Fill {
    rest: STATUS_SUCCESS_BG,
    hover: solid(0x294e4a),
    press: solid(0x19312f),
    text: TEXT_PRIMARY,
};

pub const STATUS_SUCCESS_FG: Rgba = solid(0x87dfbd);
pub const STATUS_SUCCESS_BG: Rgba = solid(0x203e3b);
pub const STATUS_WARNING_FG: Rgba = solid(0xeab77e);
pub const STATUS_WARNING_BG: Rgba = solid(0x2b2933);
pub const STATUS_DANGER_FG: Rgba = solid(0xffabb2);
pub const STATUS_DANGER_BG: Rgba = solid(0x3a1d27);
pub const STATUS_INFO_FG: Rgba = solid(0x9ab9ff);
pub const STATUS_INFO_BG: Rgba = solid(0x222a3e);
pub const STATUS_NEUTRAL_FG: Rgba = solid(0x8390a8);

pub const DIFF_ADDED_BG: Rgba = solid(0x142923);
pub const DIFF_REMOVED_BG: Rgba = solid(0x351e27);
pub const DIFF_HUNK_BG: Rgba = solid(0x192239);
pub const DIFF_CONTEXT_BG: Rgba = solid(0x11141b);

// Drawn as a border inside the focused control, so it must stand out from
// the control's own fill as well as from the surface around it.
pub const FOCUS_RING: Rgba = solid(0xc2d5ff);
pub const CLEAR: Rgba = tint(0, 0);

/// Lies over what a question or a list covers.
pub const DIM: Rgba = tint(0x000000, 0x90);

/// How a solid colour looks below `DIM`, for a part that no layer can cover.
pub fn dimmed(color: Rgba) -> Rgba {
    let left = 1. - DIM.a;
    Rgba {
        r: color.r * left,
        g: color.g * left,
        b: color.b * left,
        a: color.a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn over(top: Rgba, base: Rgba) -> Rgba {
        let mix = |t: f32, b: f32| t * top.a + b * (1. - top.a);
        Rgba {
            r: mix(top.r, base.r),
            g: mix(top.g, base.g),
            b: mix(top.b, base.b),
            a: 1.,
        }
    }
    fn luminance(c: Rgba) -> f32 {
        let linear = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }
    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    // Each opaque surface, then every state tint over the surfaces that
    // hold controls.
    fn surfaces() -> Vec<(String, Rgba)> {
        let opaque = [
            ("canvas", SURFACE_CANVAS),
            ("panel", SURFACE_PANEL),
            ("raised", SURFACE_RAISED),
            ("sunken", SURFACE_SUNKEN),
            ("input", SURFACE_INPUT),
            ("terminal", SURFACE_TERMINAL),
            ("sidebar start", SURFACE_SIDEBAR_START),
            ("sidebar end", SURFACE_SIDEBAR_END),
            ("secondary action", ACTION_SECONDARY),
            ("info", STATUS_INFO_BG),
            ("error", STATUS_DANGER_BG),
        ];
        let mut all: Vec<_> = opaque.iter().map(|(n, c)| ((*n).to_owned(), *c)).collect();
        for (state, top) in [
            ("tint", SURFACE_TINT),
            ("hover", SURFACE_HOVER),
            ("active", SURFACE_ACTIVE),
            ("selected", SURFACE_SELECTED),
        ] {
            for (name, base) in &opaque[1..8] {
                all.push((format!("{state} on {name}"), over(top, *base)));
            }
        }
        // Only lists have these rows.
        for (state, top) in [("chosen", SURFACE_CHOSEN), ("pointed", SURFACE_POINTED)] {
            for (name, base) in &opaque[1..4] {
                all.push((format!("{state} on {name}"), over(top, *base)));
            }
        }
        all
    }

    // Somebody who looks at a list sees at once which row Return takes, also with
    // the pointer on another one.
    #[test]
    fn the_chosen_row_of_a_list_stands_out_far_more_than_the_one_under_the_pointer() {
        for base in [SURFACE_PANEL, SURFACE_RAISED, SURFACE_SUNKEN] {
            let shows = |fill| contrast(over(fill, base), base);
            assert!(shows(SURFACE_CHOSEN) >= 1.6);
            assert!(shows(SURFACE_POINTED) <= 1.1);
        }
    }

    // Each filled button in every state, with the colour of its text.
    fn fills() -> impl Iterator<Item = (String, Rgba, Rgba)> {
        let fills = [
            ("primary", PRIMARY),
            ("danger", DANGER),
            ("running", RUNNING),
        ];
        fills.into_iter().flat_map(|(name, fill)| {
            let states = [
                ("rest", fill.rest),
                ("hover", fill.hover),
                ("press", fill.press),
            ];
            states.map(|(state, bg)| (format!("{name} {state}"), bg, fill.text))
        })
    }

    #[test]
    fn a_filled_button_stays_filled_under_the_mouse() {
        for (name, bg, _) in fills() {
            assert_eq!(bg.a, 1., "{name} shows what is behind it");
        }
        for fill in [PRIMARY, DANGER, RUNNING] {
            assert!(luminance(fill.hover) > luminance(fill.rest));
            assert!(luminance(fill.press) < luminance(fill.rest));
        }
    }

    #[test]
    fn text_meets_the_contrast_floor_on_every_surface_it_is_drawn_on() {
        let mut pairs = Vec::new();
        for (surface, bg) in surfaces() {
            for (text, fg) in [
                ("primary", TEXT_PRIMARY),
                ("secondary", TEXT_SECONDARY),
                ("muted", TEXT_MUTED),
                ("success", STATUS_SUCCESS_FG),
                ("warning", STATUS_WARNING_FG),
                ("danger", STATUS_DANGER_FG),
                ("info", STATUS_INFO_FG),
            ] {
                pairs.push((format!("{text} on {surface}"), fg, bg));
            }
        }
        for (name, fg, bg) in [
            ("prompt", TEXT_PRIMARY, SURFACE_PROMPT),
            ("disabled action", TEXT_MUTED, SURFACE_DISABLED),
            ("terminal", TEXT_TERMINAL, SURFACE_TERMINAL),
            ("added line", STATUS_SUCCESS_FG, DIFF_ADDED_BG),
            ("removed line", STATUS_DANGER_FG, DIFF_REMOVED_BG),
            ("hunk header", STATUS_INFO_FG, DIFF_HUNK_BG),
            ("context line", TEXT_SECONDARY, DIFF_CONTEXT_BG),
            (
                "error dismiss hover",
                TEXT_PRIMARY,
                over(SURFACE_HOVER, STATUS_DANGER_BG),
            ),
            (
                "error dismiss active",
                TEXT_PRIMARY,
                over(SURFACE_ACTIVE, STATUS_DANGER_BG),
            ),
        ] {
            pairs.push((name.to_owned(), fg, bg));
        }
        for (name, bg, fg) in fills() {
            pairs.push((name, fg, bg));
        }
        let failures: Vec<_> = pairs
            .iter()
            .map(|(name, fg, bg)| (name, contrast(*fg, *bg)))
            .filter(|(_, ratio)| *ratio < 4.5)
            .map(|(name, ratio)| format!("{name}: {ratio:.2}"))
            .collect();
        assert!(failures.is_empty(), "below 4.5:1: {failures:#?}");
    }

    #[test]
    fn the_focus_ring_and_status_marks_stand_out_from_what_they_sit_on() {
        let mut pairs: Vec<_> = surfaces()
            .into_iter()
            .map(|(name, bg)| (format!("ring on {name}"), FOCUS_RING, bg))
            .collect();
        pairs.push(("ring on prompt".into(), FOCUS_RING, SURFACE_PROMPT));
        for (name, fill, _) in fills() {
            pairs.push((format!("ring on {name}"), FOCUS_RING, fill));
        }
        pairs.push(("icon on panel".into(), ICON, SURFACE_PANEL));
        pairs.push((
            "icon on sidebar".into(),
            ICON,
            over(SURFACE_SELECTED, SURFACE_SIDEBAR_START),
        ));
        pairs.push(("neutral mark".into(), STATUS_NEUTRAL_FG, SURFACE_SUNKEN));
        for (name, bg) in [
            ("sidebar start", SURFACE_SIDEBAR_START),
            ("sidebar end", SURFACE_SIDEBAR_END),
            ("raised", SURFACE_RAISED),
        ] {
            let selected = over(SURFACE_SELECTED, bg);
            pairs.push((format!("neutral mark on {name}"), STATUS_NEUTRAL_FG, bg));
            pairs.push((
                format!("neutral mark on selected {name}"),
                STATUS_NEUTRAL_FG,
                selected,
            ));
        }
        pairs.push(("input edge".into(), BORDER_STRONG, SURFACE_PANEL));
        pairs.push(("icon on error".into(), ICON, STATUS_DANGER_BG));
        pairs.push((
            "ring on hovered dismiss".into(),
            FOCUS_RING,
            over(SURFACE_HOVER, STATUS_DANGER_BG),
        ));
        let failures: Vec<_> = pairs
            .iter()
            .map(|(name, fg, bg)| (name, contrast(*fg, *bg)))
            .filter(|(_, ratio)| *ratio < 3.)
            .map(|(name, ratio)| format!("{name}: {ratio:.2}"))
            .collect();
        assert!(failures.is_empty(), "below 3:1: {failures:#?}");
    }
}

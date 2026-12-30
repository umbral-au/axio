// Both ends of the private review pipe check the exact text. Refuse
// formatting controls, fillers, variation selectors and tags instead of
// stripping them and approving bytes that were never displayed.
pub fn visible(text: &str, diff: bool) -> bool {
    !text.trim().is_empty()
        && text.chars().all(|c| {
            if diff && matches!(c, '\n' | '\t') {
                return true;
            }
            !hidden(c)
        })
}

/// Characters that show nothing: controls, formatting, fillers, variation
/// selectors and tags.
pub fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}'
            | '\u{70f}' | '\u{890}'..='\u{891}' | '\u{8e2}' | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{110bd}' | '\u{110cd}' | '\u{13430}'..='\u{1343f}'
            | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}')
}

/// The longest change shown whole, in bytes. Ordinary code of this length
/// opens in about 0.3 s in a debug build of Desktop, and 2 MiB takes twice that.
pub const PREVIEW_LIMIT: usize = 1024 * 1024;

// Why a change that nobody could read in full is refused. Desktop knows these
// exact words and tells its user the same in others.
pub const TOO_LONG: &str = "This change is too long to review in full in Desktop";
pub const INVISIBLE: &str =
    "This change has characters that do not show, so nobody can review it in Desktop";

// Desktop tells its user's own refusals from a rule's by this exact reason.
pub const DECLINED: &str = "Declined in Desktop";
// Starts the reason for a decline with a note, which follows as a JSON string
// so that it cannot be mistaken for the engine's own words.
pub const NOTED: &str = "Declined in Desktop. The user gave this instruction with the decline, which approves no action: ";
pub const NOTE_LIMIT: usize = 1024;

pub fn note(text: &str) -> bool {
    text.len() <= NOTE_LIMIT && text.trim() == text && visible(text, false)
}

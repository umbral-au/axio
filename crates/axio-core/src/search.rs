//! What a provider's own web search came to, and the pages it found.

/// How far a web search came.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Found {
    Running,
    Done,
    /// The provider refused or could not finish the search, or the turn
    /// stopped first.
    Failed,
    /// The provider runs the search only after the reply's tool calls have
    /// their results. A search item of the next reply has its outcome.
    Later,
}

impl Found {
    /// The name a session record and a turn's output use.
    pub fn name(self) -> &'static str {
        match self {
            Found::Running => "running",
            Found::Done => "done",
            Found::Failed => "failed",
            Found::Later => "later",
        }
    }

    pub fn named(name: &str) -> Option<Found> {
        [Found::Running, Found::Done, Found::Failed, Found::Later]
            .into_iter()
            .find(|found| found.name() == name)
    }
}

/// The longest address kept, in bytes.
const URL_LIMIT: usize = 2048;
/// The longest title kept, in characters.
const TITLE_LIMIT: usize = 200;
/// The longest words kept of what a search looked for, in characters.
const WORDS_LIMIT: usize = 4000;

/// A page a web search found or a reply cites. Addresses and titles come
/// from the open web, so only a plain web address becomes a source, and
/// neither can break out of the text or the link it is shown in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    url: String,
    title: String,
}

impl Source {
    /// `None` unless `url` is an `http` or `https` address with a plain
    /// host name, no user name and at most 2,048 bytes.
    pub fn new(url: &str, title: &str) -> Option<Source> {
        let (scheme, rest) = url.split_once("://")?;
        let scheme = ["https", "http"]
            .into_iter()
            .find(|known| scheme.eq_ignore_ascii_case(known))?;
        let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        let (name, port) = host.split_once(':').unwrap_or((host, "0"));
        let plain = name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name.len() <= 253
            && (name.bytes()).all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
            && (1..=5).contains(&port.len())
            && port.bytes().all(|b| b.is_ascii_digit());
        if !plain || url.len() > URL_LIMIT {
            return None;
        }
        let mut url = format!("{scheme}://{}", host.to_ascii_lowercase());
        for c in path.chars() {
            match c {
                // These could end a Markdown link or a table cell early.
                '(' | ')' | '<' | '>' | '[' | ']' | '{' | '}' | '\\' | '"' | '`' | '|' | '^' => {
                    url.push_str(&format!("%{:02X}", c as u32));
                }
                c if c.is_ascii_graphic() => url.push(c),
                c if c.is_control() || c.is_whitespace() => return None,
                c => {
                    for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                        url.push_str(&format!("%{byte:02X}"));
                    }
                }
            }
        }
        let shown = (title.chars()).map(|c| if c.is_control() { ' ' } else { c });
        (url.len() <= URL_LIMIT).then(|| Source {
            url,
            title: line(shown.filter(|c| !hidden(*c)), TITLE_LIMIT),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// The page's own title, on one line. It may be empty.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The host as a person reads it.
    pub fn host(&self) -> &str {
        let rest = self.url.split_once("://").map_or("", |(_, rest)| rest);
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        host.strip_prefix("www.").unwrap_or(host)
    }

    /// A Markdown link that shows the host.
    pub fn link(&self) -> String {
        format!("[{}]({})", self.host(), self.url)
    }
}

/// What a search looked for, on one line. It left the user's machine, so a
/// character nobody would see becomes `\u{fffd}`, and `…` says that some of
/// it is missing.
pub fn words(text: &str) -> String {
    let shown = |c: char| match c {
        c if c.is_control() => ' ',
        c if hidden(c) => '\u{fffd}',
        c => c,
    };
    line(text.chars().map(shown), WORDS_LIMIT)
}

/// Characters that show nothing: controls, formatting, fillers, variation
/// selectors and tags. Desktop and the engine keep the same list for what
/// they ask the user to review.
fn hidden(c: char) -> bool {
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

/// `text` on one line of at most `limit` characters and a `…` after them.
fn line(text: impl Iterator<Item = char>, limit: usize) -> String {
    let shown: String = text.collect();
    let mut line = String::new();
    for word in shown.split_whitespace() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if let Some((end, _)) = line.char_indices().nth(limit) {
        line.truncate(end);
        line.push('…');
    }
    line
}

#[test]
fn saved_search_names_match_the_turn_output() {
    use axio_protocol::status;

    for (found, name) in [
        (Found::Running, status::RUNNING),
        (Found::Done, status::DONE),
        (Found::Failed, status::FAILED),
        (Found::Later, status::LATER),
    ] {
        assert_eq!(found.name(), name);
        assert_eq!(Found::named(name), Some(found));
    }
}

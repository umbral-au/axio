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
        (url.len() <= URL_LIMIT).then(|| Source {
            url,
            title: clean(title),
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

/// `text` on one line, without characters that are invisible or reorder
/// what is around them, and shortened.
fn clean(text: &str) -> String {
    let hidden = |c: char| {
        matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let shown: String = text
        .chars()
        .filter(|c| !hidden(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut line = String::new();
    for word in shown.split_whitespace() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if let Some((end, _)) = line.char_indices().nth(TITLE_LIMIT) {
        line.truncate(end);
        line.push('…');
    }
    line
}

use std::borrow::Cow;

#[derive(Clone, Debug)]
pub enum Token<'a> {
    // Fixed words come from the dictionary and are never changed again.
    Word { text: Cow<'a, str>, fixed: bool },
    // The recogniser adds marks by itself. `said` tells apart one that the
    // speaker asked for.
    Mark { ch: char, said: bool },
    Line(usize),
}

impl<'a> Token<'a> {
    fn heard(text: &'a str) -> Self {
        Self::Word {
            text: Cow::Borrowed(text),
            fixed: false,
        }
    }

    pub fn word(&self) -> Option<&str> {
        match self {
            Self::Word { text, .. } => Some(text),
            _ => None,
        }
    }

    pub fn heard_word(&self) -> Option<&str> {
        match self {
            Self::Word { text, fixed: false } => Some(text),
            _ => None,
        }
    }

    pub fn is(&self, words: &[&str]) -> bool {
        self.heard_word()
            .is_some_and(|word| words.iter().any(|w| same_word(word, w)))
    }
}

pub fn phrase(tokens: &[Token<'_>], words: &[&str]) -> bool {
    tokens.len() >= words.len()
        && tokens
            .iter()
            .zip(words)
            .all(|(token, word)| token.is(&[word]))
}

pub fn is_mark(ch: char) -> bool {
    matches!(ch, '.' | ',' | '?' | '!' | ':' | ';')
}

pub fn ends_sentence(ch: char) -> bool {
    matches!(ch, '.' | '?' | '!' | '…')
}

pub fn closes(ch: char) -> bool {
    matches!(ch, '"' | '\'' | '”' | '’' | ')' | ']' | '}' | '`')
}

/// A full stop after one of these ends the word, not the sentence.
pub fn abbreviation(word: &str) -> bool {
    let mut parts = word.split('.');
    (word.contains('.') && parts.all(|part| part.chars().count() == 1))
        || ["vs", "mr", "mrs", "ms", "dr", "approx"]
            .iter()
            .any(|short| same_word(word, short))
}

pub fn read(heard: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut chars = heard.char_indices().peekable();
    let mut start = 0;
    let mut previous = ' ';
    while let Some((index, ch)) = chars.next() {
        // Numbers, addresses and file names contain marks of their own.
        let mark = is_mark(ch)
            && !chars.peek().is_some_and(|&(_, next)| match ch {
                // Also "./run", "../run" and ".env".
                '.' => {
                    let word = previous.is_alphanumeric() || previous.is_whitespace();
                    next == '/'
                        || word && next.is_alphanumeric()
                        || previous.is_whitespace() && next == '.'
                }
                ',' => previous.is_ascii_digit() && next.is_ascii_digit(),
                ':' => matches!(next, '/' | '\\') || next.is_ascii_digit(),
                _ => false,
            });
        if mark || ch.is_whitespace() {
            if start < index {
                tokens.push(Token::heard(&heard[start..index]));
            }
            if mark {
                tokens.push(Token::Mark { ch, said: false });
            } else if ch == '\n' {
                line(&mut tokens, 1);
            }
            start = index + ch.len_utf8();
        }
        previous = ch;
    }
    if start < heard.len() {
        tokens.push(Token::heard(&heard[start..]));
    }
    tokens
}

pub fn line(tokens: &mut Vec<Token<'_>>, count: usize) {
    if let Some(Token::Line(lines)) = tokens.last_mut() {
        *lines += count;
    } else {
        tokens.push(Token::Line(count));
    }
}

pub fn same_word(left: &str, right: &str) -> bool {
    if left.is_ascii() && right.is_ascii() {
        left.eq_ignore_ascii_case(right)
    } else {
        folded(left).eq(folded(right))
    }
}

// An accent can be one character or a letter with a mark after it. This
// covers the accents of western European languages.
fn folded(word: &str) -> impl Iterator<Item = char> + '_ {
    const ACCENTS: [(char, char, char); 27] = [
        ('à', 'a', '\u{300}'),
        ('á', 'a', '\u{301}'),
        ('â', 'a', '\u{302}'),
        ('ã', 'a', '\u{303}'),
        ('ä', 'a', '\u{308}'),
        ('å', 'a', '\u{30a}'),
        ('ç', 'c', '\u{327}'),
        ('è', 'e', '\u{300}'),
        ('é', 'e', '\u{301}'),
        ('ê', 'e', '\u{302}'),
        ('ë', 'e', '\u{308}'),
        ('ì', 'i', '\u{300}'),
        ('í', 'i', '\u{301}'),
        ('î', 'i', '\u{302}'),
        ('ï', 'i', '\u{308}'),
        ('ñ', 'n', '\u{303}'),
        ('ò', 'o', '\u{300}'),
        ('ó', 'o', '\u{301}'),
        ('ô', 'o', '\u{302}'),
        ('õ', 'o', '\u{303}'),
        ('ö', 'o', '\u{308}'),
        ('ù', 'u', '\u{300}'),
        ('ú', 'u', '\u{301}'),
        ('û', 'u', '\u{302}'),
        ('ü', 'u', '\u{308}'),
        ('ý', 'y', '\u{301}'),
        ('ÿ', 'y', '\u{308}'),
    ];
    word.chars().flat_map(char::to_lowercase).flat_map(|ch| {
        let (base, mark) = ACCENTS
            .iter()
            .find(|(accented, ..)| *accented == ch)
            .map_or((ch, None), |&(_, base, mark)| (base, Some(mark)));
        std::iter::once(base).chain(mark)
    })
}

/// Paths, addresses, flags, file names, handles and names in code.
pub fn code(word: &str) -> bool {
    let mut last = [' '; 2];
    word.contains(|c: char| matches!(c, '_' | '/' | '\\' | '`' | '@') || c.is_numeric())
        || ["--", "#", "$"].iter().any(|start| word.starts_with(start))
        || word.chars().any(|ch| {
            let inside = last[1].is_lowercase() && ch.is_uppercase()
                || last[0].is_alphabetic() && last[1] == '.' && ch.is_alphabetic();
            last = [last[1], ch];
            inside
        })
}

fn first_letter(word: &str) -> Option<(usize, char)> {
    word.char_indices()
        .find(|&(_, c)| !matches!(c, '"' | '\'' | '“' | '‘' | '(' | '[' | '{'))
        .filter(|(_, c)| c.is_alphabetic())
}

pub fn capitalised(word: &str) -> Cow<'_, str> {
    match first_letter(word) {
        Some((at, ch)) if ch.is_lowercase() && !code(word) => {
            let (before, rest) = (&word[..at], &word[at + ch.len_utf8()..]);
            Cow::Owned(format!("{before}{}{rest}", ch.to_uppercase()))
        }
        _ => Cow::Borrowed(word),
    }
}

/// Drops the capital a recogniser puts on the first word of everything.
/// `I` and words with more capitals keep theirs.
pub fn uncapitalised(word: &str) -> Cow<'_, str> {
    let Some((at, ch)) = first_letter(word).filter(|(_, c)| c.is_uppercase()) else {
        return Cow::Borrowed(word);
    };
    let rest = &word[at + ch.len_utf8()..];
    let i = ch == 'I' && !rest.starts_with(char::is_alphanumeric);
    if i || rest.contains(char::is_uppercase) {
        return Cow::Borrowed(word);
    }
    Cow::Owned(format!("{}{}{rest}", &word[..at], ch.to_lowercase()))
}

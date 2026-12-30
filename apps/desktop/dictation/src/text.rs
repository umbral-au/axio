//! Clean up what a recogniser heard and fit it to the text around the cursor.
//!
//! The words themselves are kept. Only fillers, corrections that the speaker
//! asked for, spoken marks, dictionary entries, spelling, capitals and spaces
//! change.
mod marks;
mod place;
mod speech;
mod spelling;
mod symbols;
mod tokens;
mod words;

pub use place::Place;
pub use spelling::Spelling;
use tokens::Token;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// Sentences with capitals and marks.
    #[default]
    Sentences,
    /// Commands and code: only what was said, with symbols by name.
    Symbols,
}

/// A word or phrase as it is heard, and how to write it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub heard: String,
    pub written: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rules<'a> {
    pub style: Style,
    pub spelling: Spelling,
    pub words: &'a [Entry],
}

struct Written {
    text: String,
    // The text belongs directly to what is before or after it, like a comma.
    joins_before: bool,
    joins_after: bool,
}

/// The text to insert at `place`. Empty when nothing is left to write.
pub fn write(heard: &str, place: Place<'_>, rules: &Rules<'_>) -> String {
    let tokens = words::replace(speech::clean(tokens::read(heard)), rules.words);
    let written = match rules.style {
        Style::Sentences => sentences(marks::speak(tokens), heard, place, rules.spelling),
        Style::Symbols => symbols::write(tokens),
    };
    place.fit(written)
}

fn sentences(
    mut tokens: Vec<Token<'_>>,
    heard: &str,
    place: Place<'_>,
    spelling: Spelling,
) -> Written {
    let fresh = place.starts_sentence();
    let goes_on = place.goes_on();
    if goes_on
        && let Some(Token::Mark {
            ch: '.',
            said: false,
        }) = tokens.last()
    {
        tokens.pop();
    }
    let joins_before = !matches!(tokens.first(), Some(Token::Word { .. }));
    let mut text = String::with_capacity(heard.len());
    let mut capital = fresh;
    let mut previous: Option<&Token<'_>> = None;
    for token in &tokens {
        match token {
            Token::Mark { ch, .. } => {
                text.push(*ch);
                capital = tokens::ends_sentence(*ch)
                    && !(*ch == '.'
                        && previous
                            .and_then(Token::word)
                            .is_some_and(tokens::abbreviation));
            }
            Token::Line(count) => {
                text.extend(std::iter::repeat_n('\n', *count));
                capital = true;
            }
            Token::Word { text: word, fixed } => {
                let closes = matches!(previous, Some(Token::Mark { .. }))
                    && word.chars().all(tokens::closes);
                if !closes && text.ends_with(|c: char| !c.is_whitespace()) {
                    text.push(' ');
                }
                if *fixed {
                    text.push_str(word);
                } else {
                    let word = spelling.of(word);
                    if capital {
                        text.push_str(&tokens::capitalised(&word));
                    } else if previous.is_none() && !place.names(&word, heard) {
                        text.push_str(&tokens::uncapitalised(&word));
                    } else {
                        text.push_str(&word);
                    }
                }
                capital &= !word.contains(char::is_alphanumeric);
            }
        }
        previous = Some(token);
    }
    if fresh
        && !goes_on
        && text.ends_with(|c: char| !c.is_whitespace() && !tokens::is_mark(c) && c != '…')
    {
        text.push('.');
    }
    Written {
        text,
        joins_before,
        joins_after: false,
    }
}

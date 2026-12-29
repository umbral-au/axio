//! Commands and code, spoken with the names of the symbols.
use super::Written;
use super::tokens::{self, Token, uncapitalised};

#[derive(Clone, Copy)]
enum Fit {
    // Touches the text on both sides.
    Tight,
    // Touches only the text after it, or before it.
    Open,
    Close,
    // Opens the first time and closes the next.
    Quote,
    Spaced,
}
use Fit::*;

// The first match wins, so longer names come before their beginnings.
const NAMES: [(&[&str], &str, Fit); 43] = [
    (&["dot", "dot", "slash"], "../", Open),
    (&["dot", "slash"], "./", Open),
    (&["dot", "dot"], "..", Tight),
    (&["dot"], ".", Tight),
    (&["tilde", "slash"], "~/", Open),
    (&["slash"], "/", Tight),
    (&["backslash"], "\\", Tight),
    (&["underscore"], "_", Tight),
    (&["dash", "dash"], "--", Open),
    (&["dash"], "-", Tight),
    (&["hyphen"], "-", Tight),
    (&["open", "paren"], "(", Tight),
    (&["close", "paren"], ")", Close),
    (&["open", "bracket"], "[", Tight),
    (&["close", "bracket"], "]", Close),
    (&["open", "brace"], "{", Tight),
    (&["close", "brace"], "}", Close),
    (&["quote"], "\"", Quote),
    (&["double", "quote"], "\"", Quote),
    (&["single", "quote"], "'", Quote),
    (&["backtick"], "`", Quote),
    (&["at", "sign"], "@", Tight),
    (&["pound", "sign"], "#", Open),
    (&["hash"], "#", Open),
    (&["dollar", "sign"], "$", Open),
    (&["percent", "sign"], "%", Close),
    (&["plus"], "+", Tight),
    (&["equals"], "=", Tight),
    (&["asterisk"], "*", Open),
    (&["pipe"], "|", Spaced),
    (&["ampersand"], "&", Spaced),
    (&["less", "than"], "<", Spaced),
    (&["greater", "than"], ">", Spaced),
    (&["comma"], ",", Close),
    (&["colon"], ":", Close),
    (&["semicolon"], ";", Close),
    (&["full", "stop"], ".", Close),
    (&["question", "mark"], "?", Close),
    (&["exclamation", "mark"], "!", Close),
    (&["exclamation", "point"], "!", Close),
    (&["new", "line"], "\n", Tight),
    (&["newline"], "\n", Tight),
    (&["new", "paragraph"], "\n\n", Tight),
];

pub fn write(tokens: Vec<Token<'_>>) -> Written {
    let mut text = String::new();
    let mut joins_before = false;
    let mut joined = true;
    let mut start = true;
    let mut quotes: Vec<&str> = Vec::new();
    let mut at = 0;
    while let Some(token) = tokens.get(at) {
        let rest = &tokens[at..];
        at += 1;
        let word = match token {
            Token::Line(count) => {
                text.extend(std::iter::repeat_n('\n', *count));
                (joined, start) = (true, true);
                continue;
            }
            // The recogniser added this one. In code, only what is said counts.
            Token::Mark { ch, .. } => {
                start |= tokens::ends_sentence(*ch);
                continue;
            }
            Token::Word { text, .. } => text,
        };
        // "Word dot" writes the word itself.
        if token.is(&["word"]) && named(&rest[1..]).is_some() {
            space(&mut text, joined);
            text.push_str(tokens[at].word().unwrap_or_default());
            (joined, start) = (false, false);
            at += 1;
            continue;
        }
        let Some((name, symbol, fit)) = named(rest) else {
            space(&mut text, joined);
            let extension = text.ends_with('.')
                && joined
                && word.len() <= 4
                && word.chars().all(|c| c.is_ascii_uppercase());
            if matches!(token, Token::Word { fixed: true, .. }) {
                text.push_str(word);
            } else if extension {
                text.push_str(&word.to_ascii_lowercase());
            } else if start {
                text.push_str(&uncapitalised(word));
            } else {
                text.push_str(word);
            }
            (joined, start) = (false, false);
            continue;
        };
        at += name.len() - 1;
        let fit = match fit {
            // A single letter after a dash is an option.
            Tight if *symbol == "-" && name == &["dash"] && letter(tokens.get(at)) => Open,
            Quote if quotes.contains(symbol) => {
                quotes.retain(|open| open != symbol);
                Close
            }
            Quote => {
                quotes.push(symbol);
                Open
            }
            fit => *fit,
        };
        if text.is_empty() {
            joins_before = matches!(fit, Tight | Close);
        }
        if matches!(fit, Open | Spaced) {
            space(&mut text, joined);
        }
        text.push_str(symbol);
        joined = matches!(fit, Tight | Open);
        start = false;
    }
    Written {
        joins_after: joined,
        text,
        joins_before,
    }
}

fn space(text: &mut String, joined: bool) {
    if !joined {
        text.push(' ');
    }
}

fn letter(token: Option<&Token<'_>>) -> bool {
    token
        .and_then(Token::heard_word)
        .is_some_and(|word| word.len() == 1)
}

fn named(tokens: &[Token<'_>]) -> Option<&'static (&'static [&'static str], &'static str, Fit)> {
    NAMES.iter().find(|(name, ..)| tokens::phrase(tokens, name))
}

//! The dictionary. The longest phrase wins, and its text is final.
use std::borrow::Cow;

use super::Entry;
use super::tokens::{Token, same_word};

pub fn replace<'a>(tokens: Vec<Token<'a>>, entries: &[Entry]) -> Vec<Token<'a>> {
    let mut entries: Vec<(Vec<&str>, &str)> = entries
        .iter()
        .map(|e| (e.heard.split_whitespace().collect(), e.written.as_str()))
        .filter(|(heard, _): &(Vec<_>, _)| !heard.is_empty())
        .collect();
    if entries.is_empty() {
        return tokens;
    }
    entries.sort_by_key(|(heard, _)| std::cmp::Reverse(heard.len()));
    let mut out = Vec::with_capacity(tokens.len());
    let mut at = 0;
    while let Some(token) = tokens.get(at) {
        let found = entries.iter().find_map(|(heard, written)| {
            Some((heard.len(), found(&tokens[at..], heard, written)?))
        });
        if let Some((length, text)) = found {
            out.push(Token::Word {
                text: Cow::Owned(text),
                fixed: true,
            });
            at += length;
        } else {
            out.push(token.clone());
            at += 1;
        }
    }
    out
}

fn found(tokens: &[Token<'_>], heard: &[&str], written: &str) -> Option<String> {
    let first = tokens[0].word()?;
    let start = first
        .find(|c: char| !matches!(c, '"' | '\'' | '“' | '‘' | '(' | '[' | '{'))
        .unwrap_or(0);
    let (last, front) = heard.split_last()?;
    for (index, word) in front.iter().enumerate() {
        let actual = tokens.get(index)?.word()?;
        if !same_word(&actual[if index == 0 { start } else { 0 }..], word) {
            return None;
        }
    }
    let actual = tokens.get(front.len())?.word()?;
    let actual = &actual[if front.is_empty() { start } else { 0 }..];
    let end = end(actual, last)?;
    Some(format!("{}{written}{}", &first[..start], &actual[end..]))
}

// "Reef's" and "reef-based" contain the word "reef". "reef.toml" does not.
fn end(actual: &str, word: &str) -> Option<usize> {
    actual
        .char_indices()
        .filter(|(_, c)| matches!(c, '\'' | '’' | '-' | '"' | '”' | ')' | ']' | '}'))
        .map(|(at, _)| at)
        .chain([actual.len()])
        .find(|at| same_word(&actual[..*at], word))
}

//! Marks and line breaks that the speaker asks for by name.
use super::tokens::{self, Token};

enum Said {
    Mark(char),
    Lines(usize),
}

const NAMES: [(&[&str], Said); 11] = [
    (&["full", "stop"], Said::Mark('.')),
    (&["period"], Said::Mark('.')),
    (&["comma"], Said::Mark(',')),
    (&["colon"], Said::Mark(':')),
    (&["semicolon"], Said::Mark(';')),
    (&["question", "mark"], Said::Mark('?')),
    (&["exclamation", "mark"], Said::Mark('!')),
    (&["exclamation", "point"], Said::Mark('!')),
    (&["new", "line"], Said::Lines(1)),
    (&["newline"], Said::Lines(1)),
    (&["new", "paragraph"], Said::Lines(2)),
];

// "Remove the trailing comma" talks about a mark and does not ask for one.
const BEFORE: [&str; 31] = [
    "a", "an", "the", "each", "every", "my", "your", "his", "its", "our", "their", "by", "per",
    "or", "of", "as", "with", "without", "use", "using", "add", "insert", "remove", "word",
    "trailing", "leading", "missing", "extra", "stray", "single", "double",
];
const AFTER: [&str; 8] = [
    "separated",
    "delimited",
    "character",
    "characters",
    "operator",
    "symbol",
    "sign",
    "splice",
];
const PERIODS: [&str; 13] = [
    "trial",
    "grace",
    "billing",
    "notice",
    "time",
    "retention",
    "waiting",
    "holding",
    "short",
    "long",
    "same",
    "previous",
    "current",
];

pub fn speak(tokens: Vec<Token<'_>>) -> Vec<Token<'_>> {
    let mut out: Vec<Token<'_>> = Vec::with_capacity(tokens.len());
    let mut at = 0;
    while let Some(token) = tokens.get(at) {
        let Some((name, said)) = NAMES
            .iter()
            .find(|(name, _)| tokens::phrase(&tokens[at..], name))
            .filter(|(name, _)| !talked_about(name, out.last(), tokens.get(at + name.len())))
        else {
            out.push(token.clone());
            at += 1;
            continue;
        };
        at += name.len();
        // The pause around the name can make the recogniser add marks.
        while matches!(tokens.get(at), Some(Token::Mark { said: false, .. })) {
            at += 1;
        }
        match said {
            Said::Mark(ch) => {
                while matches!(out.last(), Some(Token::Mark { said: false, .. })) {
                    out.pop();
                }
                out.push(Token::Mark {
                    ch: *ch,
                    said: true,
                });
            }
            Said::Lines(count) => {
                while let Some(Token::Mark {
                    ch: ',' | ';',
                    said: false,
                }) = out.last()
                {
                    out.pop();
                }
                tokens::line(&mut out, *count);
            }
        }
    }
    out
}

fn talked_about(name: &[&str], before: Option<&Token<'_>>, after: Option<&Token<'_>>) -> bool {
    let period = name == ["period"];
    before.is_some_and(|t| t.is(&BEFORE) || period && t.is(&PERIODS))
        || after.is_some_and(|t| t.is(&AFTER) || period && t.is(&["of"]))
}

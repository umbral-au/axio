//! Take out what the speaker did not mean to say.
use super::tokens::{Token, ends_sentence, same_word};

// "Er" and "ah" are words as well and stay.
const FILLERS: [&str; 7] = ["um", "umm", "uh", "uhh", "uhm", "erm", "hmm"];

// "We should strike that." is a sentence, not a correction.
const INSIDE: [&str; 20] = [
    "to", "should", "can", "could", "will", "would", "must", "might", "may", "not", "don't", "i",
    "we", "you", "they", "he", "she", "it", "let's", "and",
];

// "No, scratch that." These lead up to a correction and are not its target.
const LEADS: [&str; 7] = ["no", "oh", "wait", "sorry", "actually", "ah", "er"];

pub fn clean(tokens: Vec<Token<'_>>) -> Vec<Token<'_>> {
    let mut kept: Vec<Token<'_>> = Vec::with_capacity(tokens.len());
    let mut corrected = false;
    let mut filler = false;
    let mut at = 0;
    while let Some(token) = tokens.get(at) {
        if let Some(length) = correction(&tokens[at..], kept.last()) {
            take_back(&mut kept);
            at += length;
            while matches!(tokens.get(at), Some(Token::Mark { .. })) {
                at += 1;
            }
            corrected = true;
            filler = false;
            continue;
        }
        at += 1;
        if token.is(&FILLERS) {
            while let Some(&Token::Mark { ch, .. }) = tokens.get(at) {
                match kept.last_mut() {
                    Some(Token::Word { .. }) => break,
                    // Of the marks on both sides, the one that ends a sentence stays.
                    Some(Token::Mark { ch: last, .. }) if !ends_sentence(*last) => *last = ch,
                    _ => {}
                }
                at += 1;
            }
            filler = true;
            continue;
        }
        let repeat = filler
            && matches!(
                (token.word(), kept.last().and_then(Token::word)),
                (Some(word), Some(last)) if same_word(word, last)
            );
        filler = false;
        if !repeat {
            kept.push(token.clone());
            corrected = false;
        }
    }
    if corrected
        && let Some(Token::Mark {
            ch: ',' | ':' | ';',
            ..
        }) = kept.last()
    {
        kept.pop();
    }
    kept
}

fn correction(tokens: &[Token<'_>], before: Option<&Token<'_>>) -> Option<usize> {
    if !tokens[0].is(&["scratch", "strike"]) || before.is_some_and(|word| word.is(&INSIDE)) {
        return None;
    }
    let that = 1 + tokens[1..]
        .iter()
        .take_while(|t| matches!(t, Token::Mark { .. }))
        .count();
    (tokens.get(that)?.is(&["that"]) && !matches!(tokens.get(that + 1), Some(Token::Word { .. })))
        .then_some(that + 1)
}

// A pause right before the correction still belongs to the clause that goes.
fn take_back(kept: &mut Vec<Token<'_>>) {
    let word = |t: &Token<'_>| matches!(t, Token::Word { .. });
    while let Some(last) = kept.iter().rposition(word) {
        let start = kept[..last]
            .iter()
            .rposition(|t| !word(t))
            .map_or(0, |mark| mark + 1);
        let lead = kept[start..=last].iter().all(|t| t.is(&LEADS));
        kept.truncate(start);
        if !lead {
            return;
        }
    }
    kept.clear();
}

//! Australian, British or American spelling, word by word.
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use super::tokens::code;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spelling {
    #[default]
    Australian,
    British,
    American,
}

struct Lists {
    british: HashMap<&'static str, &'static str>,
    american: HashMap<&'static str, &'static str>,
    // American spellings that Australian English has too, such as program.
    shared: Vec<&'static str>,
}

static LISTS: LazyLock<Lists> = LazyLock::new(|| {
    let mut lists = Lists {
        british: HashMap::new(),
        american: HashMap::new(),
        shared: Vec::new(),
    };
    for line in include_str!("spelling.txt").lines() {
        let mut words = line.split(' ');
        let (Some(american), Some(british)) = (words.next(), words.next()) else {
            continue;
        };
        if american == "#" {
            continue;
        }
        lists.british.insert(american, british);
        lists.american.insert(british, american);
        if words.next().is_some() {
            lists.shared.push(american);
        }
    }
    lists
});

impl Spelling {
    fn find(self, word: &str) -> Option<&'static str> {
        match self {
            Self::Australian if LISTS.shared.contains(&word) => None,
            Self::Australian | Self::British => LISTS.british.get(word).copied(),
            Self::American => LISTS.american.get(word).copied(),
        }
    }

    pub(super) fn of(self, word: &str) -> Cow<'_, str> {
        if code(word) {
            return Cow::Borrowed(word);
        }
        let mut out = String::new();
        let mut kept = 0;
        for part in word.split(|c: char| !c.is_alphabetic()) {
            let at = part.as_ptr() as usize - word.as_ptr() as usize;
            if let Some(other) = self.part(part) {
                out.push_str(&word[kept..at]);
                out.push_str(&other);
                kept = at + part.len();
            }
        }
        if kept == 0 {
            return Cow::Borrowed(word);
        }
        out.push_str(&word[kept..]);
        Cow::Owned(out)
    }

    // Only lower case and a first capital are ordinary words.
    fn part(self, part: &str) -> Option<Cow<'static, str>> {
        let lower = part.to_lowercase();
        let other = self.find(&lower)?;
        if part == lower {
            return Some(Cow::Borrowed(other));
        }
        let mut letters = part.chars();
        let first = letters.next().is_some_and(char::is_uppercase);
        (first && !letters.any(char::is_uppercase))
            .then(|| super::tokens::capitalised(other).into_owned().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_complete_and_goes_both_ways() {
        let list = include_str!("spelling.txt");
        let pairs = list.lines().filter(|l| !l.starts_with('#')).count();
        assert!(pairs > 2_600);
        assert_eq!(LISTS.british.len(), pairs);
        assert_eq!(LISTS.american.len(), pairs);
        assert_eq!(LISTS.shared, ["livable", "program", "programs"]);
        // The licence asks for this notice wherever the list goes.
        for notice in [
            "modified extract",
            "Copyright 2000-2019 by Kevin Atkinson",
            "Copyright 2016 by Benjamin Titze",
            "Copyright 1993, Geoff Kuenning",
            "SUCH DAMAGE.",
        ] {
            assert!(list.contains(notice), "{notice}");
        }
    }
}

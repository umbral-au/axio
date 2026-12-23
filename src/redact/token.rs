/// Prefixes of common keys and tokens. A word that starts with one is
/// taken for a credential when it is long enough and mixes letters and
/// digits, which a key nearly always does and an ordinary word rarely.
const PREFIXES: [&str; 15] = [
    "sk-",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "xoxr-",
    "xoxs-",
    "AIza",
    "npm_",
];
const SHORTEST_TOKEN: usize = 20;

pub fn secret(word: &str) -> bool {
    let aws = word.len() == 20
        && (word.starts_with("AKIA") || word.starts_with("ASIA"))
        && word
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    aws || PREFIXES.iter().any(|prefix| {
        word.len() >= SHORTEST_TOKEN
            && word.strip_prefix(prefix).is_some_and(|rest| {
                rest.bytes().any(|b| b.is_ascii_digit())
                    && rest.bytes().any(|b| b.is_ascii_alphabetic())
            })
    })
}

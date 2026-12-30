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

const KEY_MARK: &str = "[redacted private key]";

/// Replaces each private-key block, from its `BEGIN` line to its `END`
/// line or, without one, the end of the text.
pub fn private_keys(text: &str) -> String {
    const BEGIN: &str = "-----BEGIN ";
    const END: &str = "-----END ";
    const DASHES: &str = "-----";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(BEGIN) {
        let after = &rest[start + BEGIN.len()..];
        let label = after
            .find(DASHES)
            .filter(|&end| after[..end].ends_with("PRIVATE KEY") && !after[..end].contains('\n'));
        let Some(label) = label else {
            out.push_str(&rest[..start + BEGIN.len()]);
            rest = after;
            continue;
        };
        out.push_str(&rest[..start]);
        out.push_str(KEY_MARK);
        let body = &after[label + DASHES.len()..];
        rest = body
            .find(END)
            .map(|end| &body[end + END.len()..])
            .and_then(|tail| tail.find(DASHES).map(|close| &tail[close + DASHES.len()..]))
            .unwrap_or("");
    }
    out.push_str(rest);
    out
}

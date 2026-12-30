//! Which names and texts may hold a credential. Axio doesn't show, save or
//! send these on its own.

pub fn sensitive_path(path: &str) -> bool {
    for part in path.to_ascii_lowercase().split('/') {
        // A source file such as token.rs is often ordinary project code.
        let (stem, extension) = part.split_once('.').unwrap_or((part, ""));
        if matches!(
            stem,
            "password"
                | "passwords"
                | "passwd"
                | "secret"
                | "secrets"
                | "token"
                | "tokens"
                | "private_key"
                | "private-key"
                | "api_key"
                | "api-key"
                | "apikey"
                | "kubeconfig"
        ) && matches!(
            extension,
            "" | "txt"
                | "json"
                | "yaml"
                | "yml"
                | "toml"
                | "csv"
                | "ini"
                | "conf"
                | "xml"
                | "dat"
                | "bak"
        ) {
            return true;
        }
        if [
            "id_rsa",
            "id_dsa",
            "id_ecdsa",
            "id_ed25519",
            "credentials",
            "secrets.",
            "passwords.",
            "auth.json",
            "env.",
        ]
        .iter()
        .any(|s| part.starts_with(s))
            || [".key", ".pem", ".pfx", ".p12", ".jks", ".keystore", ".env"]
                .iter()
                .any(|s| part.ends_with(s))
        {
            return true;
        }
    }
    false
}

// A path comes from the project tree, so words joined by separators are
// expected at any length. Credentials and random values are still refused.
pub fn sensitive_name(name: &str) -> bool {
    sensitive_path(name)
        || known_secret(name)
        || credentials(name, &[])
        || tokens(name).any(|(_, token)| opaque(token) && !readable(token))
}

pub fn sensitive(key: &str, text: &str) -> bool {
    let name = key.strip_prefix("f:");
    if name.is_some_and(sensitive_path) || known_secret(text) {
        return true;
    }
    let code = if name.is_some_and(|name| name.ends_with(".rs")) {
        rust_code(text)
    } else {
        Vec::new()
    };
    credentials(text, &code)
        || tokens(text).any(|(at, token)| {
            let identifier = is_code(&code, at) && !token.contains('-');
            let path = !code.is_empty() && token.contains('/');
            opaque(token) && !((identifier || path) && readable(token))
        })
}

pub fn known_secret(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "\0",
        "-----begin ",
        "bearer ",
        "github_pat_",
        "ghp_",
        "akia",
        "xoxb-",
        "xoxp-",
    ]
    .iter()
    .any(|s| lower.contains(s))
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .any(|s| s.starts_with("sk-"))
}

pub fn credentials(text: &str, code: &[u8]) -> bool {
    let lower = text.to_ascii_lowercase();
    let mut end = 0;
    lower.split_inclusive(['=', ':']).any(|part| {
        end += part.len();
        if !part.ends_with(['=', ':']) {
            return false;
        }
        let name = part[..part.len() - 1]
            .trim_end_matches([' ', '\t', '"', '\''])
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && !"_-. ".contains(c))
            .next()
            .unwrap_or_default();
        [
            "password",
            "passwd",
            "passphrase",
            "token",
            "secret",
            "api_key",
            "api key",
            "apikey",
            "api-key",
            "authorization",
            "private_key",
            "access_key",
            "cookie",
            "pwd",
        ]
        .iter()
        .any(|s| name.contains(s))
            && !computed(code, end)
    })
}

pub fn tokens(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && !"_-+/=".contains(c))
        .map(|token| (token.as_ptr() as usize - text.as_ptr() as usize, token))
}

pub fn opaque(token: &str) -> bool {
    let letters = token.contains(|c: char| c.is_ascii_alphabetic());
    let digits = token.contains(|c: char| c.is_ascii_digit());
    (token.len() >= 32 && (letters || digits)) || (token.len() >= 20 && letters && digits)
}

// Identifiers and paths join words. Random values mix case and digits, or run
// on without vowels or breaks.
pub fn readable(token: &str) -> bool {
    let (mut words, mut letters, mut numbered) = (0, 0, 0);
    for part in token.split(|c: char| !c.is_ascii_alphanumeric()) {
        if part.contains(|c: char| c.is_ascii_digit()) {
            if part.len() > 6 {
                return false;
            }
            numbered += 1;
        } else if !part.is_empty() {
            let upper = part.bytes().filter(u8::is_ascii_uppercase).count();
            let longest = |split: fn(char) -> bool| part.split(split).map(str::len).max();
            if (upper > 1 && upper != part.len() && upper * 4 > part.len())
                || longest(|c| c.is_ascii_uppercase()) > Some(16)
                || longest(|c| c.is_ascii_lowercase()) > Some(16)
                || longest(|c| "aeiouyAEIOUY".contains(c)) > Some(5)
            {
                return false;
            }
            words += 1;
            letters += part.len();
        }
    }
    let lowercase = !token.contains(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit());
    words >= numbered * 2 && (lowercase || letters >= words * 4)
}

// Mark strings and comments in Rust with quotes and blank out characters.
// Unfinished text could hide where a string starts, so treat it all as quoted.
fn rust_code(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut code = bytes.to_vec();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        let mut fill = b'"';
        let length = if rest.starts_with(b"//") {
            Some(text[at..].find('\n').unwrap_or(rest.len()))
        } else if rest.starts_with(b"/*") {
            let mut depth = 0;
            let mut end = 0;
            loop {
                let Some(pair) = rest.get(end..end + 2) else {
                    break None;
                };
                match pair {
                    b"/*" => depth += 1,
                    b"*/" => depth -= 1,
                    _ => {
                        end += 1;
                        continue;
                    }
                }
                end += 2;
                if depth == 0 {
                    break Some(end);
                }
            }
        } else if rest[0] == b'"' {
            let before = text[..at].trim_end_matches('#');
            let raw = before.strip_suffix('r').is_some_and(|s| {
                let s = s.strip_suffix(['b', 'c']).unwrap_or(s);
                !s.ends_with(|c: char| c.is_alphanumeric() || c == '_')
            });
            if raw {
                let close = format!("\"{}", "#".repeat(at - before.len()));
                text[at + 1..].find(&close).map(|n| n + 1 + close.len())
            } else {
                let mut escaped = false;
                rest[1..]
                    .iter()
                    .position(|b| {
                        let end = *b == b'"' && !escaped;
                        escaped = *b == b'\\' && !escaped;
                        end
                    })
                    .map(|n| n + 2)
            }
        } else if rest[0] == b'\'' {
            fill = b' ';
            let mut chars = text[at + 1..].char_indices();
            match chars.next() {
                Some((_, '\\')) => text[at..]
                    .get(3..)
                    .and_then(|s| s.find('\''))
                    .map(|n| n + 4),
                // Otherwise this is a lifetime.
                _ => Some(match chars.next() {
                    Some((n, '\'')) => n + 2,
                    _ => 1,
                }),
            }
        } else {
            at += 1;
            continue;
        };
        let Some(length) = length else {
            return vec![b'"'; bytes.len()];
        };
        code[at..at + length].fill(fill);
        at += length;
    }
    code
}

fn is_code(code: &[u8], at: usize) -> bool {
    code.get(at).is_some_and(|b| *b != b'"')
}

// `token: Option<String>` and `token = next()` name a secret without holding
// one. A string or long number in the value, or any quoted text later on the
// line where it ends, may hold one.
fn computed(code: &[u8], at: usize) -> bool {
    if !is_code(code, at - 1) {
        return false;
    }
    let comparison = code[at - 1] == b'=' && code.get(at) == Some(&b'=');
    let (mut depth, mut angles, mut digits) = (0, 0, 0);
    let (mut previous, mut number) = (b' ', false);
    for (i, &b) in code[at..].iter().enumerate().take(4096) {
        let ends = match b {
            b'"' => return false,
            b'{' => comparison && depth == 0,
            b')' | b']' | b'}' | b';' => depth == 0,
            b',' => depth == 0 && angles == 0,
            _ => false,
        };
        if ends {
            let mut line = code[at + i..].iter().take_while(|b| **b != b'\n');
            return line.all(|b| *b != b'"');
        }
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'<' => angles += 1,
            b'>' if angles > 0 && !b"-=".contains(&previous) => angles -= 1,
            _ => {}
        }
        if !previous.is_ascii_alphanumeric() && previous != b'_' {
            number = b.is_ascii_digit();
        }
        if number && b.is_ascii_alphanumeric() {
            digits += 1;
        }
        if digits >= 8 {
            return false;
        }
        previous = b;
    }
    false
}

#[cfg(test)]
mod tests;

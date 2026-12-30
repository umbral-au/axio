use super::super::Answer;
use super::super::tests::{answered, begun, below, call, feed, hrefs};
use super::*;
use crate::project::Chat;

/// A chat whose only step is a command that failed with `text`.
fn failed(text: &str) -> Chat {
    let mut answer: Answer = begun();
    feed(
        &mut answer,
        &call(1, "shell", serde_json::json!({"command":"make"})),
    );
    feed(&mut answer, &[answered(1, "failed", text)]);
    let mut chat = Chat::default();
    chat.agent.history.push(answer);
    chat
}

/// What the chat shows of a failed command's output.
fn shown(text: &str) -> String {
    below(&failed(text))[1..].join("\n")
}

/// A home folder, in parts so the privacy check finds no path here.
fn home() -> String {
    format!("/{}/someone", "home")
}

#[test]
fn output_keeps_what_tells_why_a_command_failed() {
    let commit = "0123456789abcdef0123456789abcdef01234567";
    for (text, expected) in [
        // Paths, with the place in the file.
        (
            format!(
                "  File \"{}/harbour/tests/test_departure_board.py\", line 4, in <module>",
                home()
            ),
            "  File \"~/harbour/tests/test_departure_board.py\", line 4, in <module>".into(),
        ),
        (
            "  --> crates/harbour-board/src/redact/token.rs:12:5".into(),
            String::new(),
        ),
        (
            "/usr/lib/x86_64-linux-gnu/libtide.so.3: not found".into(),
            String::new(),
        ),
        (
            "app/src/main/java/com/example/harbour/MainActivity.kt".into(),
            String::new(),
        ),
        (
            "/usr/lib/python3.12/site-packages/harbour/board.py:7: in total".into(),
            String::new(),
        ),
        (
            "    at Object.total (/srv/harbour/node_modules/@tide/board/dist/index.js:12:5)".into(),
            String::new(),
        ),
        (
            "cannot open ./assets/pictures/harbour/entrance".into(),
            String::new(),
        ),
        // The name of a test.
        (
            "test board::tests::a_late_ship_moves_to_the_end_of_the_list ... FAILED".into(),
            String::new(),
        ),
        // A commit, where git says that it is one.
        (format!("commit {commit} (HEAD -> main)"), String::new()),
        // The missing name, and lines that only divide.
        ("KeyError: 'departure'".into(), String::new()),
        (format!("{0} FAILURES {0}", "=".repeat(35)), String::new()),
        ("-".repeat(70), String::new()),
        // Columns, so a marker stands under what it marks.
        ("    total([])\n    ~~~~~^^^^".into(), String::new()),
        ("a\tb\n1234567\tc".into(), "a       b\n1234567 c".into()),
        ("one\n\n\ntwo".into(), String::new()),
        // Diagnostics about a source file with a name like that of a secret.
        (
            "src/token.rs:12:5: error[E0425]: cannot find `tide`".into(),
            String::new(),
        ),
        (
            "src/auth.c:4:2: fatal error: tide.h: No such file".into(),
            String::new(),
        ),
        (
            "tests/test_auth.py:12: AssertionError".into(),
            String::new(),
        ),
        ("    at login (src/auth.js:12:5)".into(), String::new()),
        // What tests and tools say about themselves.
        ("--- PASS: TestTide (0.00s)".into(), String::new()),
        ("12 tests passed: 3 skipped".into(), String::new()),
        ("======= test_token =======".into(), String::new()),
        ("  --token <TOKEN>  Reads the tide".into(), String::new()),
        ("sort -u tide.txt".into(), String::new()),
        // Colours, titles and links that a program sent to a terminal.
        (
            "\u{1b}[1;31merror\u{1b}[0m: \u{1b}]8;;tide\u{1b}\\low\u{1b}]8;;\u{7} \u{9b}2Jtide\u{1b}(B".into(),
            "error: low tide".into(),
        ),
    ] {
        let expected = if expected.is_empty() {
            text.clone()
        } else {
            expected
        };
        assert_eq!(shown(&text), expected);
    }
}

// Shapes that the engine or Desktop hid before they shared their judgement.
// Tokens come in parts, so nothing here looks like a real one to a scanner.
#[test]
fn output_hides_every_shape_of_secret() {
    let hex = "0123456789abcdef".repeat(4);
    let mixed = "Ab12Cd34Ef56Gh78Ij90Kl12Mn34Op56Qr78St90";
    let slashed = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
    let wordy = "AbCdEfGh/ijKlMnOp/qrStUvWx/yZaBcDeF";
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.c2lnbmF0dXJlMTIzNDU2Nzg5MA";
    let mut secrets = vec![
        // Provider and service keys.
        format!("sk-ant-{}-{mixed}", "api03"),
        format!("sk-proj-{mixed}"),
        format!("{}_{mixed}", "ghp"),
        format!("{}_pat_11{mixed}", "github"),
        format!("{}-{mixed}", "glpat"),
        format!("{}-123456789012-{mixed}", "xoxb"),
        format!("{}{mixed}", "AIza"),
        format!("{}_{mixed}", "npm"),
        format!("{}_live_{mixed}", "sk"),
        format!("{}IOSFODNN7EXAMPLE", "AKIA"),
        // The engine knows this one without a digit in it.
        format!("{}ABCDEFGHIJKLMNOP", "AKIA"),
        // Base64, with and without slashes.
        slashed.into(),
        wordy.into(),
        format!("{mixed}+/{mixed}=="),
        "dGhlIHRpZGUgdHVybnMgYXQgbm9vbg==".into(),
        jwt.into(),
        // Slashes cut these into parts that nearly read like words.
        "4TTML/ahYaobNq/WEZBW".into(),
        "2ggxOV//ZLBAWL/mqvmF".into(),
        "zbtEsPojhut/Bv0f3/NR9xuh//xhysoK".into(),
        "tk7LhX/Gy6/burBquoVv".into(),
        // Hexadecimal keys, also with the length of a commit.
        hex[..32].into(),
        hex[..40].into(),
        hex.clone(),
        hex[..40].to_uppercase(),
        // Long runs of letters and joined words.
        "RandomLettersOnlyKeyWithNoDigitsAtAllHere".into(),
        "correct_horse_battery_staple_again".into(),
        "correct-horse-battery-staple-again".into(),
    ];
    for value in secrets.clone() {
        // Neither a slash nor a file ending makes it a path.
        secrets.push(format!("/{value}"));
        secrets.push(format!("./{value}.json"));
        secrets.push(format!("~/{value}/x.txt"));
    }
    // What looks like the words of a path is one with a slash before it.
    secrets.retain(|s| !(s.contains('/') && (s.contains("correct") || s.contains("RandomL"))));
    let mut leaks = Vec::new();
    for value in &secrets {
        for line in [
            value.clone(),
            format!("    got '{value}', wanted more"),
            format!("\t({value})"),
        ] {
            let out = shown(&line);
            let core = value.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            let core = core.split(".json").next().unwrap();
            let core = core.split("/x.txt").next().unwrap();
            if out.contains(core) || !out.contains("[redacted]") {
                leaks.push(format!("{line:?} shows {out:?}"));
            }
        }
    }
    for (line, value) in [
        // Named values, also where the name looks like a file or a type.
        ("password=hunter2 more".into(), "hunter2"),
        (
            "  \"api_key\": \"short1\", \"model\": \"m\"".into(),
            "short1",
        ),
        ("AuthError: hunter2".into(), "hunter2"),
        ("src/token.rs:12:password=hunter2".into(), "hunter2"),
        ("open /cmGmvyzbt/NYU/l0582 failed".into(), "NYU"),
        ("src/token.rs:hunter2".into(), "hunter2"),
        ("src/keys.py:3:PASSWORD = \"hunter2\"".into(), "hunter2"),
        ("src/keys.py:3:    PASSWORD : \"hunter2\"".into(), "hunter2"),
        (format!("src/token.rs:12:{mixed}:key=1"), "Ab12"),
        ("config/api.key:123456".into(), "123456"),
        ("token.rs:123456".into(), "123456"),
        ("config/token.json:1234567".into(), "1234567"),
        ("--out=/srv/api_key=hunter2".into(), "hunter2"),
        (format!("KeyError: 'sk-proj-{mixed}'"), "Ab12"),
        ("KeyError: token=hunter2".into(), "hunter2"),
        // With spaces around the sign, in brackets and in other forms.
        ("PASSWORD = \"hunter2\"".into(), "hunter2"),
        ("api_key : hunter2".into(), "hunter2"),
        ("config[\"password\"] = \"hunter2\"".into(), "hunter2"),
        ("tokens[0]=hunter2".into(), "hunter2"),
        ("DB_PASS=hunter2".into(), "hunter2"),
        ("dbPass: hunter2".into(), "hunter2"),
        ("pass=hunter2".into(), "hunter2"),
        ("passphrase: hunter2".into(), "hunter2"),
        // Behind a place in a source file, whatever stands there.
        ("src/token.rs:12: hunter2".into(), "hunter2"),
        ("src/token.rs:12:hunter2".into(), "hunter2"),
        ("src/token.rs:12:5:hunter2".into(), "hunter2"),
        (
            "src/auth.go:4: const password string = \"hunter2\"".into(),
            "hunter2",
        ),
        ("src/auth.py:12: login('bob', 'hunter2')".into(), "hunter2"),
        (
            "src/auth.py:12: error: password hunter2 is wrong".into(),
            "hunter2",
        ),
        ("at src/auth.py:12, password hunter2".into(), "hunter2"),
        // Options that name a secret, or a user with one.
        ("deploy --password hunter2 now".into(), "hunter2"),
        ("deploy --token hunter2".into(), "hunter2"),
        ("deploy --token \"hunter2 tide\"".into(), "tide"),
        ("keytool -storepass hunter2".into(), "hunter2"),
        ("curl -u bob:hunter2 tide".into(), "hunter2"),
        ("curl -u \"bob:my hunter2\"".into(), "hunter2"),
        ("curl -ubob:hunter2 tide".into(), "hunter2"),
        ("curl --user=bob:hunter2 tide".into(), "hunter2"),
        ("['deploy', '--password', 'hunter2']".into(), "hunter2"),
        // Colours in a name must not hide what it is.
        ("pass\u{1b}[31mword\u{1b}[0m=hunter2".into(), "hunter2"),
        ("api\u{9b}1m_key: hunter2".into(), "hunter2"),
        ("tok\u{1b}]0;tide\u{7}en=hunter2".into(), "hunter2"),
        // Bearer and basic headers.
        ("Authorization: Bearer abc/def".into(), "abc/def"),
        ("< bearer   /abc/def".into(), "abc/def"),
        ("proxy: Basic dTpw".into(), "dTpw"),
        // Addresses and what stands in them.
        (
            "GET https://api.example.invalid/v1?api_key=k9&x=1".into(),
            "k9",
        ),
        ("https://user:hunter2@example.invalid/v1".into(), "hunter2"),
        ("postgres://app:hunter2@db/harbour".into(), "hunter2"),
        ("mail ops@example.invalid now".into(), "ops"),
        ("node_modules/@tide/board/hunter2@db".into(), "hunter2"),
        (
            "https://hooks.example.invalid/services/harbour/entrance/tide".into(),
            "entrance",
        ),
        (format!("https://api.example.invalid/{slashed}"), "K7MDENG"),
        // Only git's own word makes a commit, and only of its exact length.
        (format!("commit {hex}"), "89abcdef"),
        (format!("commit {}", hex[..40].to_uppercase()), "89ABCDEF"),
        (format!("commit {}", &hex[..32]), "89abcdef"),
        (format!("commit: {}", &hex[..40]), "89abcdef"),
        // A key inside a path, and next to a name after `::`.
        (format!("/srv/harbour/sk-proj-{mixed}/board.rs"), "Ab12"),
        (
            format!("/srv/harbour/{}ABCDEFGHIJKLMNOP/board.rs", "AKIA"),
            "ABCDEFGHIJKL",
        ),
        // Words with a slash or a prefix, which a key may consist of too.
        ("correct/horse/battery/staple/again".into(), "horse"),
        (
            "open /pbdHnaq/BslUHXRNhah/Ngo/MufoaAqx failed".into(),
            "/pbdHnaq/BslUHXRNhah/Ngo/MufoaAqx",
        ),
        (
            "/srv/harbour/sk-harbour-entrance-tide-4/board.rs".into(),
            "tide-4",
        ),
        (
            format!("board::{}_harbour_entrance_tide_board_4", "ghp"),
            "tide_board_4",
        ),
        (format!("board::{mixed}"), "Ab12"),
        (
            "board::RandomLettersOnlyKeyWithNoDigitsAtAllHere".into(),
            "Random",
        ),
        // An invisible character must not break a key in two.
        (format!("Ab12Cd34Ef\u{7}{mixed}"), "Ab12"),
    ] {
        let line: String = line;
        let out = shown(&line);
        if out.contains(value) || !out.contains("[redacted]") {
            leaks.push(format!("{line:?} shows {out:?}"));
        }
    }
    assert!(leaks.is_empty(), "{}", leaks.join("\n"));
}

#[test]
fn output_hides_a_private_key_as_a_whole() {
    let begin = format!("-----BEGIN RSA {} KEY-----", "PRIVATE");
    let end = format!("-----END RSA {} KEY-----", "PRIVATE");
    let body = "MIIEpAIBAAKCAQEA\n/usr/share/lib/harbour/of/words/only\nshortend";
    let whole = format!("before\n{begin}\n{body}\n{end}\nafter");
    assert_eq!(shown(&whole), "before\n[redacted private key]\nafter");
    // Without an end, nothing after it can be told from the key.
    let open = format!("before\n{begin}\n{body}\nafter");
    assert_eq!(shown(&open), "before\n[redacted private key]");
    // The key goes before the output is shortened, so its last lines cannot
    // stand alone below the gap.
    let filler = "Zm9v\n".repeat(40);
    let long = format!("{begin}\n{filler}shortend\n{end}\nafter");
    assert_eq!(shown(&long), "[redacted private key]\nafter");
}

// Random values with slashes in them, wherever a path could stand.
#[test]
fn a_random_value_is_never_taken_for_a_path() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut slashed = 0;
    for round in 0..12_000 {
        // Half of them without `+`, which no path here may hold, and with more
        // slashes than chance gives, so the hard cases are common.
        let alphabet: &[u8] = if round % 2 == 0 {
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        } else {
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789///"
        };
        let length = [32, 40, 44, 64][round / 2 % 4];
        let value: String = (0..length)
            .map(|_| alphabet[(next() >> 33) as usize % alphabet.len()] as char)
            .collect();
        slashed += usize::from(value.contains('/'));
        for line in [
            value.clone(),
            format!("/{value}"),
            format!("~/{value}"),
            format!("../{value}"),
            format!("{value}.pem"),
            format!("/srv/harbour/{value}/board.rs:12:5"),
        ] {
            let out = redact(&line, None);
            assert!(!out.contains(&value), "{line:?} shows {out:?}");
        }
    }
    assert!(slashed > 8_000);
}

#[test]
fn long_output_shows_its_start_and_its_end() {
    let text: Vec<_> = (1..=60).map(|n| format!("line {n}")).collect();
    let mut chat = failed(&text.join("\n"));
    let mut expected = text[..8].to_vec();
    expected.push("36 lines left out   Show all".into());
    expected.extend_from_slice(&text[44..]);
    assert_eq!(below(&chat)[1..], expected);
    assert_eq!(hrefs(&chat, "Show all"), ["axio:all/0/1"]);

    assert!(chat.agent.history[0].widen(1));
    assert_eq!(
        below(&chat)[0],
        "Command make · Failed   Hide output   Show less"
    );
    assert_eq!(below(&chat)[1..], text);
    assert_eq!(hrefs(&chat, "Show less"), ["axio:all/0/1"]);
    assert!(chat.agent.history[0].widen(1));
    assert_eq!(below(&chat)[1..], expected);

    // 24 lines are few enough, and then there is nothing to widen.
    let mut few = failed(&text[..24].join("\n"));
    assert_eq!(below(&few)[1..], text[..24]);
    assert!(!few.agent.history[0].widen(1));
}

#[test]
fn a_long_line_shows_both_of_its_ends() {
    let long = format!("start {} end", "tide ".repeat(2000));
    let chat = failed(&long);
    let lines = below(&chat);
    assert!(lines[1].starts_with("start tide"), "{}", lines[1]);
    assert_eq!(lines[2], "Part of a long line left out   Show all");
    assert!(lines[3].ends_with("tide  end"), "{}", lines[3]);
    assert!(lines[1].len() + lines[3].len() <= 2000);
    // A cut never splits a character.
    failed(&"é—".repeat(3000));
}

#[test]
fn output_has_a_limit_even_when_all_of_it_shows() {
    let text: Vec<_> = (1..=9000).map(|n| format!("line {n}")).collect();
    let mut chat = failed(&text.join("\n"));
    chat.agent.history[0].widen(1);
    let lines = below(&chat);
    assert_eq!(lines.len(), 1 + 2000 + 1);
    assert_eq!(lines[1], "line 1");
    assert!(lines.contains(&"[7000 lines left out]".to_owned()));
    assert_eq!(lines.last().unwrap(), "line 9000");
    let wide = failed(&"tide ".repeat(100_000));
    assert!(wide.agent.history[0].tools[0].output.len() <= 64 * 1024 + 100);
}

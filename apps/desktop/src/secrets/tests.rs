use super::*;

#[test]
fn ordinary_rust_code_is_eligible_for_recovery() {
    for code in [
        "fn a_late_worker_cannot_restore_text_after_the_final_save() {}",
        "fn names_that_are_not_valid_utf8_still_match_by_their_bytes() {}",
        "let info: JobObjectBasicAccountingInformation = read();",
        "const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;",
        "// ------------------------------------------------",
        "header(\"application/x-www-form-urlencoded\");",
        "struct Page { token: Option<String>, tokens: HashMap<String, usize> }",
        "fn next<'a>(token: &'a str, quote: char) -> bool { quote == '\"' }",
        "let token = self.tokens.next()?;\nif token == end {\n    say(\"done\");\n}",
        "use crate::token::Kind;",
        "const TOKEN_LIMIT: usize = 200_000;",
    ] {
        assert!(!sensitive("f:src/lib.rs", code), "{code}");
    }
}

#[test]
fn secrets_in_rust_code_are_refused_with_or_without_an_edit() {
    let filler = "fn a_late_worker_cannot_restore_text_after_the_final_save() {}\n";
    for code in [
        "let password = \"example\";",
        "const API_TOKEN: &str =\n    \"example\";",
        "static TOKENS: Map<String, String> = map(\"example\");",
        "let token = pick(a > b, \"example\");",
        "let token = find(')', \"example\");",
        "let secret = if live { \"example\" } else { key };",
        "if password == \"example\" {}",
        "login(Login { password: r#\"example\"# });",
        "json!({\"token\": \"example\"});",
        "let text = r#\"{\"token\": 1}\"#;",
        "// password: example",
        "/* outer /* inner */ password = example; */",
        "let text = \"\npassword = example;\n\";",
        "let private_key = [0x3a, 0x91, 0x5c, 0xe2, 0x07];",
        "let pwd = 48213377;",
        "struct Login { password: String } // example",
        "let password = read(); // example",
        "password = example",
        "let text = \"open;\nlet other = \"password = example; \";",
        "let x = \"ghp_example\";",
        "let x = \"-----BEGIN PRIVATE KEY-----\";",
        "let x = \"sk-example\";",
        "let x = \"correct_horse_battery_staple_again\";",
        "let x = \"correct-horse-battery-staple-again\";",
        "let x = \"\nlet y = \"correct-horse-battery-staple-again\";\n\";",
        "let x = \"kR7vQ2mZx9LpT4wYb8Nc\";",
        "let x = \"wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY\";",
        "let x = \"9f86d081884c7d659a2feaa0c55ad015\";",
        "let x = \"550e8400-e29b-41d4-a716-446655440000\";",
        "// qzkwvjxhqpbtmrnclfgdqzkwvjxhqpbtmrnc",
        "let k = 0xcbf2_9ce4_8422_2325_84c7_d659;",
    ] {
        let whole = format!("{filler}{code}\n{filler}");
        for text in [code, &whole] {
            assert!(sensitive("f:src/lib.rs", text), "{text}");
        }
    }
    // Only Rust syntax is understood. Everything else is free text.
    for key in ["p:0", "", "f:notes.md", "f:config.yaml"] {
        assert!(sensitive(key, "token: String,"), "{key}");
        assert!(sensitive(key, filler), "{key}");
    }
    assert!(sensitive("f:src/secrets.rs", "fn main() {}"));
}

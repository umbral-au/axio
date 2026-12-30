use std::time::{Duration, Instant};

use dictation::text::{Entry, Place, Rules, Spelling, Style, write};

fn at(heard: &str, before: &str, after: &str) -> String {
    write(heard, Place { before, after }, &Rules::default())
}

fn plain(heard: &str) -> String {
    at(heard, "", "")
}

fn symbols(heard: &str) -> String {
    let rules = Rules {
        style: Style::Symbols,
        ..Rules::default()
    };
    write(heard, Place::default(), &rules)
}

fn spelled(heard: &str, spelling: Spelling) -> String {
    let rules = Rules {
        spelling,
        ..Rules::default()
    };
    write(heard, Place::default(), &rules)
}

fn named(heard: &str, words: &[(&str, &str)]) -> String {
    let words: Vec<_> = words
        .iter()
        .map(|(heard, written)| Entry {
            heard: (*heard).into(),
            written: (*written).into(),
        })
        .collect();
    let rules = Rules {
        words: &words,
        ..Rules::default()
    };
    write(heard, Place::default(), &rules)
}

fn each<const N: usize>(rows: [(&str, &str); N], write: impl Fn(&str) -> String) {
    for (heard, written) in rows {
        assert_eq!(write(heard), written, "{heard:?}");
    }
}

#[test]
fn fillers_go_and_real_words_stay() {
    each(
        [
            (
                "UM, uh er ah hmm like so yeah some humming",
                "Er ah like so yeah some humming.",
            ),
            ("um, uh.", ""),
            ("one, um, two", "One, two."),
            ("Um, so it broke.", "So it broke."),
            ("It works. Um, next one.", "It works. Next one."),
            ("Wait, um. Try again.", "Wait. Try again."),
            ("the ER is full", "The ER is full."),
            ("er ist hier", "Er ist hier."),
            ("ah yes", "Ah yes."),
        ],
        plain,
    );
}

#[test]
fn a_repeat_goes_only_with_a_filler_in_between() {
    each(
        [
            ("she had had enough", "She had had enough."),
            ("bye bye", "Bye bye."),
            ("we uh we", "We."),
            ("we WE uh we can can, can we", "We WE can can, can we."),
            ("we uh we we", "We we."),
        ],
        plain,
    );
}

#[test]
fn a_correction_takes_back_the_clause_before_it() {
    each(
        [
            ("keep this scratch, that", ""),
            ("keep this, remove that scratch that", "Keep this."),
            (
                "keep this. wrong clause. Strike that. use this",
                "Keep this. Use this.",
            ),
            (
                "keep this\nwrong clause scratch that. use this",
                "Keep this\nUse this.",
            ),
            (
                "Fix the footer, the left one, scratch that, the right one.",
                "Fix the footer, the right one.",
            ),
            ("wrong clause no scratch that", ""),
            // A pause can leave the "no" on its own.
            (
                "Stop at five? No scratch that. Stop at three.",
                "Stop at three.",
            ),
            (
                "Fix the header. Oh, wait, scratch that. Fix the footer.",
                "Fix the footer.",
            ),
        ],
        plain,
    );
}

#[test]
fn the_same_words_inside_a_sentence_are_not_a_correction() {
    each(
        [
            ("we should strike that deal", "We should strike that deal."),
            ("scratch that itch", "Scratch that itch."),
            (
                "I think we should strike that.",
                "I think we should strike that.",
            ),
            (
                "Tell the cat not to scratch that.",
                "Tell the cat not to scratch that.",
            ),
        ],
        plain,
    );
}

#[test]
fn spoken_marks_are_written() {
    each(
        [
            (
                "hello   comma, world question mark?  yes exclamation point",
                "Hello, world? Yes!",
            ),
            (
                "one : two semicolon three full stop\nnext , item.",
                "One: two; three.\nNext, item.",
            ),
            ("Is it ready, question mark.", "Is it ready?"),
            ("Hello. Comma world", "Hello, world."),
            ("it works period next one", "It works. Next one."),
            (
                "version 2.5 costs 1,000 dollars",
                "Version 2.5 costs 1,000 dollars.",
            ),
            (
                "First item, new line, second item.",
                "First item\nSecond item.",
            ),
            (
                "That's all. New paragraph. Next, the footer.",
                "That's all.\n\nNext, the footer.",
            ),
            ("one newline newline two", "One\n\nTwo."),
            ("things to do colon new line", "Things to do:\n"),
            ("one comma two comma three", "One, two, three."),
            (
                "no comma do that comma then stop",
                "No, do that, then stop.",
            ),
        ],
        plain,
    );
}

#[test]
fn names_of_marks_stay_words_when_they_are_talked_about() {
    each(
        [
            ("the period is over", "The period is over."),
            ("use a comma here", "Use a comma here."),
            ("a full stop at the lights", "A full stop at the lights."),
            (
                "an exclamation mark is loud",
                "An exclamation mark is loud.",
            ),
            ("remove the trailing comma", "Remove the trailing comma."),
            ("add a missing semicolon", "Add a missing semicolon."),
            ("add a new line after it", "Add a new line after it."),
            ("strip each new line", "Strip each new line."),
            (
                "read comma separated values",
                "Read comma separated values.",
            ),
            ("extend the trial period", "Extend the trial period."),
            ("for a long period of time", "For a long period of time."),
            ("split it by colon", "Split it by colon."),
        ],
        plain,
    );
}

#[test]
fn sentences_start_with_a_capital_and_end_with_a_stop() {
    each(
        [
            ("élan", "Élan."),
            ("“élan”", "“Élan”."),
            ("(lunch)", "(Lunch)."),
            ("2nd place", "2nd place."),
            ("401k plan", "401k plan."),
            ("already punctuated!", "Already punctuated!"),
            ("run it. then stop", "Run it. Then stop."),
        ],
        plain,
    );
}

#[test]
fn a_capital_is_not_forced_on_code_or_after_an_abbreviation() {
    each(
        [
            ("main.rs is broken", "main.rs is broken."),
            ("it broke. iPhone users too", "It broke. iPhone users too."),
            ("snake_case is fine", "snake_case is fine."),
            (
                "use a tool, e.g. the linter",
                "Use a tool, e.g. the linter.",
            ),
            ("tests vs. docs", "Tests vs. docs."),
        ],
        plain,
    );
}

#[test]
fn addresses_and_paths_stay_whole() {
    each(
        [
            ("https://example.com:8080", "https://example.com:8080."),
            (r"D:\Projects\app", r"D:\Projects\app."),
            (
                "run ./check.sh, then ../all",
                "Run ./check.sh, then ../all.",
            ),
            ("ignore .env files. wait...", "Ignore .env files. Wait..."),
        ],
        plain,
    );
}

#[test]
fn a_space_fits_the_words_to_the_text_around_them() {
    for (before, heard, after, written) in [
        ("", "Fix it.", "", "Fix it."),
        ("Done.", "Next one.", "", " Next one."),
        ("Done. ", "Next one.", "", "Next one."),
        ("Done.\n", "Next one.", "", "Next one."),
        ("see (", "the footer", ")", "the footer"),
        ("open src/", "main", "", "main"),
        ("re-", "run", "", "run"),
        ("wait -", "then run", "", " then run"),
        ("Hello", ", and then", "", ", and then"),
        ("He said \"done.\"", "Next.", "", " Next."),
        ("He said \"", "go on", "\"", "go on"),
        ("fix", "the", "footer", " the "),
        ("fix ", "the", " footer", "the"),
        ("", "Read this first.", "Then run it.", "Read this first. "),
        ("one", "new line", "two", "\n"),
    ] {
        assert_eq!(at(heard, before, after), written, "{before:?} {heard:?}");
    }
}

#[test]
fn a_sentence_that_goes_on_gets_no_capital() {
    for (before, heard, written) in [
        ("Please fix", "The footer.", " the footer."),
        ("Well,", "Maybe tomorrow.", " maybe tomorrow."),
        ("about 5", "Minutes.", " minutes."),
        ("still waiting)", "thanks", " thanks"),
        ("and then", "I'm going.", " I'm going."),
        ("so", "I’ll go.", " I’ll go."),
        ("we use", "NASA data.", " NASA data."),
        ("the top", "5 Things.", " 5 Things."),
        ("we met on", "Tuesday.", " Tuesday."),
        // Where a sentence starts, the capital belongs.
        ("Done.\"", "thanks", " Thanks."),
        ("Done.”", "thanks", " Thanks."),
        ("(Done.)", "thanks", " Thanks."),
        ("What!", "really", " Really."),
        ("Shopping:", "Apples.", " Apples."),
        ("Shopping\n- ", "apples", "Apples."),
        ("1.", "apples", " Apples."),
    ] {
        assert_eq!(at(heard, before, ""), written, "{before:?} {heard:?}");
    }
}

#[test]
fn a_name_keeps_its_capital_where_a_sentence_goes_on() {
    let words = [Entry {
        heard: "sea breeze".into(),
        written: "Seabreeze".into(),
    }];
    let rules = Rules {
        words: &words,
        ..Rules::default()
    };
    let before = "We flew to";
    assert_eq!(
        write("Sea breeze today.", Place { before, after: "" }, &rules),
        " Seabreeze today."
    );
    // The draft or the same dictation already writes it that way mid-sentence.
    let before = "I like Hobart. We flew to";
    assert_eq!(at("Hobart today.", before, ""), " Hobart today.");
    assert_eq!(
        at("Hobart. I like Hobart.", "We flew to", ""),
        " Hobart. I like Hobart."
    );
}

#[test]
fn words_put_into_a_sentence_leave_its_end_alone() {
    for (before, heard, after, written) in [
        ("Fix ", "The broken.", " footer.", "the broken"),
        ("Fix the footer", "On phones.", ", then stop.", " on phones"),
        ("Fix the footer", "On phones.", ".", " on phones"),
        // A mark that was asked for stays.
        ("Fix it", "now full stop", " then", " now."),
        // The next sentence is its own.
        ("Fix it. ", "Run it.", " Then stop.", "Run it."),
        ("Fix it. ", "Run it.", "\nthen stop", "Run it."),
    ] {
        assert_eq!(at(heard, before, after), written, "{before:?} {heard:?}");
    }
}

#[test]
fn the_dictionary_writes_names_your_way() {
    let words = [
        ("tie dell", "Tidal"),
        ("axio", "Axio"),
        ("send", "short"),
        ("send tidal", "wrong"),
        ("send tie dell", "Hi Tidal,\n  thanks!"),
        ("café", "Chez Nous"),
    ];
    each(
        [
            ("ask Tie Dell about it", "Ask Tidal about it."),
            ("SEND Tie Dell", "Hi Tidal,\n  thanks!"),
            ("AXIO and axiomatic", "Axio and axiomatic."),
            (
                "is this (axio's) or axio-based?",
                "Is this (Axio's) or Axio-based?",
            ),
            ("open axio.toml", "Open axio.toml."),
            ("cafe\u{301}", "Chez Nous."),
            ("cafeteria", "Cafeteria."),
        ],
        |heard| named(heard, &words),
    );
    assert_eq!(
        named("the npm script", &[("npm", "npm")]),
        "The npm script."
    );
    assert_eq!(named("NPM is slow", &[("npm", "npm")]), "npm is slow.");
    assert_eq!(named("nothing", &[("", "x"), ("  ", "y")]), "Nothing.");
}

#[test]
fn spelling_follows_the_choice() {
    use Spelling::*;
    let heard = "I realize the center color is gray";
    assert_eq!(
        spelled(heard, Australian),
        "I realise the centre colour is grey."
    );
    assert_eq!(
        spelled(heard, British),
        "I realise the centre colour is grey."
    );
    assert_eq!(
        spelled("the colour of the centre", American),
        "The color of the center."
    );
    assert_eq!(spelled("a TV program", Australian), "A TV program.");
    assert_eq!(spelled("a TV program", British), "A TV programme.");
    assert_eq!(
        spelled("Color, flavor; color-coded honor's!", Australian),
        "Colour, flavour; colour-coded honour's!"
    );
}

#[test]
fn spelling_leaves_code_names_and_swearing_alone() {
    let text = "Use fooColor, font_color, file.color, ./color/x, COLOR, --color, #color, $color, @color and color2.";
    assert_eq!(spelled(text, Spelling::Australian), text);
    assert_eq!(
        named("my color theme", &[("color theme", "Color Theme")]),
        "My Color Theme."
    );
    for spelling in [Spelling::Australian, Spelling::British, Spelling::American] {
        for text in [
            "Fuck this shit.",
            "What an arsehole.",
            "What an asshole.",
            "Piss off, you perv.",
            "Among the prized work, she learned the prev page.",
        ] {
            assert_eq!(spelled(text, spelling), text, "{spelling:?}");
        }
    }
}

#[test]
fn symbols_write_only_what_was_said() {
    each(
        [
            ("Cargo test dash dash all.", "cargo test --all"),
            (
                "git commit dash m quote first try quote",
                "git commit -m \"first try\"",
            ),
            ("source slash main dot RS", "source/main.rs"),
            ("run dot slash check dot sh", "run ./check.sh"),
            ("cd dot dot slash dot dot slash docs", "cd ../../docs"),
            (
                "user underscore name equals open bracket close bracket",
                "user_name=[]",
            ),
            (
                "print open paren total close paren semicolon",
                "print(total);",
            ),
            (
                "Items dot map open paren f close paren dot len",
                "items.map(f).len",
            ),
            ("list pipe sort", "list | sort"),
            ("well hyphen known", "well-known"),
            ("the word dot and word open paren", "the dot and open paren"),
            ("Um, cargo build. Scratch that. Cargo check.", "cargo check"),
            ("one new line two", "one\ntwo"),
            ("the color, please", "the color please"),
            ("Restart the server full stop.", "restart the server."),
            ("version 2.5", "version 2.5"),
        ],
        symbols,
    );
    let rules = Rules {
        style: Style::Symbols,
        ..Rules::default()
    };
    let place = Place {
        before: "Fix the bug.",
        after: "",
    };
    assert_eq!(write("git status", place, &rules), " git status");
}

#[test]
fn nothing_said_writes_nothing() {
    for heard in ["", "  ", "um", "scratch that", "wrong scratch that."] {
        assert_eq!(at(heard, "Keep", "this"), "", "{heard:?}");
        assert_eq!(symbols(heard), "", "{heard:?}");
    }
}

#[test]
fn odd_text_never_stops_it() {
    let parts = [
        "um", "scratch", "that", "dot", "word", "quote", "new", "line", "period", "é", "e\u{301}",
        "山", "🦀", "“", "’s", "(", ")", ".", ",", "…", "-", "\n", "\r\n", "\u{feff}", "\0", " ",
        "I", "'",
    ];
    let words = [("山", "yama"), ("dot 🦀", ""), ("(", ")")].map(|(heard, written)| Entry {
        heard: heard.into(),
        written: written.into(),
    });
    let mut seed = 7_u32;
    let mut text = || {
        let mut out = String::new();
        for _ in 0..12 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            out.push_str(parts[(seed >> 16) as usize % parts.len()]);
            if seed >> 30 != 0 {
                out.push(' ');
            }
        }
        out
    };
    for round in 0..4_000 {
        let (heard, before, after) = (text(), text(), text());
        let rules = Rules {
            style: [Style::Sentences, Style::Symbols][round % 2],
            words: &words,
            ..Rules::default()
        };
        let place = Place {
            before: &before,
            after: &after,
        };
        write(&heard, place, &rules);
    }
}

#[cfg(debug_assertions)]
const BUDGET: Duration = Duration::from_millis(100);
#[cfg(not(debug_assertions))]
const BUDGET: Duration = Duration::from_millis(5);

#[test]
fn a_thousand_words_take_no_time() {
    let heard = "um send tidal comma check axio color before lunch today ".repeat(100);
    assert_eq!(heard.split_whitespace().count(), 1_000);
    let words: Vec<_> = (0..200)
        .map(|n| Entry {
            heard: format!("reef number {n}"),
            written: format!("Reef{n}"),
        })
        .chain([Entry {
            heard: "axio".into(),
            written: "Axio".into(),
        }])
        .collect();
    let rules = Rules {
        words: &words,
        ..Rules::default()
    };
    // The spelling list is read once.
    write("color", Place::default(), &rules);
    let start = Instant::now();
    let written = write(&heard, Place::default(), &rules);
    let elapsed = start.elapsed();
    assert!(elapsed < BUDGET, "{elapsed:?}");
    let expected = "send tidal, check Axio colour before lunch today ".repeat(100);
    assert_eq!(written, format!("S{}.", expected[1..].trim_end()));
}

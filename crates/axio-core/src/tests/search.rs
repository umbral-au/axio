use crate::script::{self, Step};
use crate::{Entry, Event, Found, Item, Source, Stop, turn, words};

fn source(url: &str, title: &str) -> Source {
    Source::new(url, title).unwrap()
}

#[test]
fn a_source_is_a_plain_web_address() {
    for (url, kept, host) in [
        ("https://example.com", "https://example.com", "example.com"),
        (
            "HTTPS://WWW.Example.com:8443/A?b=c&d#e",
            "https://www.example.com:8443/A?b=c&d#e",
            "example.com:8443",
        ),
        ("http://a.test?q=1", "http://a.test?q=1", "a.test"),
        (
            "https://example.com/wiki/Köln_(Stadt)|x",
            "https://example.com/wiki/K%C3%B6ln_%28Stadt%29%7Cx",
            "example.com",
        ),
    ] {
        let source = source(url, "");
        assert_eq!(source.url(), kept);
        assert_eq!(source.host(), host);
        assert_eq!(source.link(), format!("[{host}]({kept})"));
    }
    for url in [
        "",
        "example.com",
        "javascript:alert(1)",
        "javascript://example.com/%0aalert(1)",
        "file:///etc/passwd",
        "data:text/html,x",
        "https://",
        "https:///path",
        "https://bank.example@evil.test/",
        "https://user:pass@example.com/",
        "https://exаmple.com/",
        "https://example.com\\@evil.test/",
        "https://example.com:port/",
        "https://example.com:/",
        "https://example.com/a b",
        "https://example.com/a\nb",
        "https://.example.com/",
        "https://[::1]/",
        &format!("https://example.com/{}", "a".repeat(2048)),
        &format!("https://example.com/{}", "ö".repeat(700)),
    ] {
        assert_eq!(Source::new(url, "title"), None, "{url:?}");
    }
}

#[test]
fn a_title_stays_on_one_line_and_cannot_hide_or_reorder_text() {
    let title = |text: &str| source("https://example.com", text).title().to_owned();
    assert_eq!(title("  A\n\ttitle \u{1b}[31m "), "A title [31m");
    assert_eq!(title("safe\u{202e}exe.\u{200b}txt\u{feff}"), "safeexe.txt");
    assert_eq!(title("a\u{ad}b\u{3164}c\u{e0041}d"), "abcd");
    assert_eq!(title(&"é".repeat(300)), format!("{}…", "é".repeat(200)));
}

#[test]
fn a_search_reports_its_words_as_they_come_and_its_outcome_at_the_end() {
    let pages = vec![source("https://example.com/a", "A page")];
    let (turn, _) = turn();
    let mut seen = Vec::new();
    let outcome = turn.run_events(
        "prompt",
        |_, stream| {
            let id = stream.start(Item::search())?;
            stream.delta(id, "rust ")?;
            stream.delta(id, "releases")?;
            stream.found(id, Found::Done, pages.clone())?;
            stream.complete(id)
        },
        |event| {
            if let Event::ItemStarted { item, .. } | Event::ItemCompleted { item, .. } = event {
                seen.push(item.clone());
            }
            Ok(())
        },
    );
    assert_eq!(outcome, Ok(()));
    let search = |query: &str, found, sources| Item::Search {
        query: query.into(),
        found,
        sources,
    };
    assert_eq!(
        seen,
        [
            search("", Found::Running, vec![]),
            search("rust releases", Found::Done, pages.clone()),
        ]
    );
}

#[test]
fn only_an_open_search_can_have_an_outcome() {
    let (turn, _) = turn();
    let outcome = turn.run_events(
        "prompt",
        |_, stream| {
            let id = stream.start(Item::message())?;
            stream.found(id, Found::Done, Vec::new())
        },
        |_| Ok(()),
    );
    assert_eq!(outcome, Err(Stop::Provider));
}

/// A reply that only searched ends the turn like any other answer, and a
/// search the turn stopped is not left running.
#[test]
fn a_search_needs_no_answer_from_axio() {
    let reply = [
        Step::Search {
            query: "rust releases".into(),
            sources: vec![source("https://example.com/a", "A page")],
        },
        Step::Text("Found it.".into()),
    ];
    let (first, _) = turn();
    let ended = first.run_steps(
        "prompt",
        &[],
        4,
        |_, stream| script::play(&reply, stream),
        |_| unreachable!("nothing for Axio to run"),
        |_| Ok(()),
    );
    assert_eq!((ended.outcome, ended.steps), (Ok(()), 1));
    assert_eq!(ended.items.len(), 2);

    let (second, _) = turn();
    let ended = second.run_steps(
        "prompt",
        &[],
        4,
        |_, stream| {
            let id = stream.start(Item::search())?;
            stream.delta(id, "rust")?;
            Err(Stop::Provider)
        },
        |_| unreachable!(),
        |_| Ok(()),
    );
    assert_eq!(ended.outcome, Err(Stop::Provider));
    assert_eq!(
        ended.items,
        [Item::Search {
            query: "rust".into(),
            found: Found::Failed,
            sources: vec![],
        }]
    );
}

/// Later requests carry the answer, not the search, so it takes no room.
/// A summary still says what was looked for.
#[test]
fn a_search_takes_no_context_but_a_summary_names_it() {
    let entry = Entry::Item(Item::Search {
        query: "rust releases".into(),
        found: Found::Done,
        sources: vec![source("https://example.com/a", "A page")],
    });
    assert_eq!(entry.bytes(), 0);
    let asked = crate::summary::request(&[Entry::Prompt("Go".into()), entry], &[], "");
    assert!(asked.contains("[web search]\nrust releases\n"), "{asked}");
}

/// They left the user's machine, so a sign stands for what is missing.
#[test]
fn the_words_of_a_search_hide_nothing() {
    assert_eq!(words(" tide\n\t times\u{1b}[2J "), "tide times [2J");
    assert_eq!(
        words("key\u{200b}\u{e0041}\u{202e}\u{fe01}"),
        "key\u{fffd}\u{fffd}\u{fffd}\u{fffd}"
    );
    assert_eq!(words(&"é".repeat(4000)), "é".repeat(4000));
    assert_eq!(words(&"é".repeat(4001)), format!("{}…", "é".repeat(4000)));
}

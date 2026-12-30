//! Allocation counts for decoding Messages streams.

#[path = "../../axio-core/tests/support/counter.rs"]
mod counter;

use std::hint::black_box;

fn decode(deltas: usize) -> impl FnMut() {
    let fixture = include_str!("fixtures/text.sse");
    let (start, rest) = fixture.split_once("event: content_block_delta").unwrap();
    let (_, end) = rest.split_once("event: content_block_stop").unwrap();
    let mut body = start.to_owned();
    for n in 0..deltas {
        body.push_str("event: content_block_delta\ndata: ");
        body.push_str(&format!(
            r#"{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":"word{n} "}}}}"#
        ));
        body.push_str("\n\n");
    }
    body.push_str("event: content_block_stop");
    body.push_str(end);
    move || {
        let (turn, _cancel) = axio_core::turn();
        let result = turn.run(
            "prompt",
            |_, stream| {
                let reply = axio_anthropic::decode(body.as_bytes().chunks(512), stream)?;
                assert!(reply.usage.is_some());
                Ok(())
            },
            |text| {
                black_box(text);
                Ok(())
            },
        );
        assert_eq!(result, Ok(()));
    }
}

#[test]
fn messages_decode() {
    let short = counter::measure("messages-decode-60", decode(60));
    let long = counter::measure("messages-decode-1000", decode(1_000));
    assert!(short.allocations > 0 && long.allocations >= short.allocations);
}

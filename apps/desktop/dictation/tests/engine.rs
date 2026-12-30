use dictation::{engine, model::ENGLISH};
use std::path::Path;

// An empty room is never quite silent. The same numbers come out each time.
fn room(milliseconds: usize, level: f32) -> Vec<f32> {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    (0..milliseconds * 16)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed as i32) as f32 / i32::MAX as f32 * level
        })
        .collect()
}

#[test]
#[ignore = "needs the speech model, named by DICTATION_MODEL"]
fn a_short_hold_without_speech_gives_no_words() {
    let file = std::env::var_os("DICTATION_MODEL").expect("DICTATION_MODEL");
    let mut engine = engine::open(&ENGLISH, Path::new(&file)).unwrap();
    for level in [0.0006, 0.006] {
        for milliseconds in [200, 400, 800, 1_600] {
            let heard = engine.hear(&room(milliseconds, level), &[]).unwrap();
            assert_eq!(heard.trim(), "", "{milliseconds} ms at {level}");
        }
    }
}

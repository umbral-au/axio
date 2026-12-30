//! Recognition on this device with a [model](crate::model) file.
use crate::{Failure, Hear, model::Model, sound::RATE};
use std::{path::Path, sync::Once, thread};
use transcribe_cpp::{RunOptions, Session, SessionOptions};

// From less than about a second of sound the model makes up a word, such as
// "Okay." for an empty room. With silence after it, it doesn't.
const SILENCE: usize = RATE;

struct Engine(Session);

/// Checks the file and loads it, which can take a second or two.
pub fn open(model: &Model, path: &Path) -> Result<Box<dyn Hear>, Failure> {
    if !supported() {
        return Err(Failure::Processor);
    }
    if !model.check(path).unwrap_or(false) {
        return Err(Failure::Model);
    }
    // By default the engine writes to the app's error output.
    static QUIET: Once = Once::new();
    QUIET.call_once(transcribe_cpp::disable_logging);
    let threads = thread::available_parallelism().map_or(1, |n| n.get() / 2);
    let options = SessionOptions {
        n_threads: threads.clamp(1, 4) as i32,
        ..Default::default()
    };
    let session = transcribe_cpp::Model::load(path)
        .and_then(|loaded| loaded.session_with(&options))
        .map_err(|_| Failure::Engine)?;
    Ok(Box::new(Engine(session)))
}

impl Hear for Engine {
    fn hear(&mut self, samples: &[f32], words: &[String]) -> Result<String, Failure> {
        let options = RunOptions {
            vocabulary: words.to_vec(),
            ..Default::default()
        };
        let mut sound = Vec::with_capacity(samples.len() + SILENCE);
        sound.extend_from_slice(samples);
        sound.resize(samples.len() + SILENCE, 0.);
        self.0
            .run(&sound, &options)
            .map(|heard| heard.text)
            .map_err(|_| Failure::Engine)
    }
}

/// Whether this processor has what the engine is built for. Without the check
/// an older one would end the app.
pub fn supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    return is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("bmi2");
    #[cfg(not(target_arch = "x86_64"))]
    true
}

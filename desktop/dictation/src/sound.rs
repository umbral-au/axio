//! Sound as the recogniser needs it: one channel at 16,000 samples a second.

pub const RATE: usize = 16_000;
/// Below this level even a quiet room would be louder.
const NOTHING: f32 = 0.0001;

const FRAME: usize = RATE / 50;
const PAUSE: usize = 15;
const LONG: usize = 20 * RATE;
const LONGEST: usize = 40 * RATE;

pub fn silent(samples: &[f32]) -> bool {
    samples.iter().all(|s| s.abs() < NOTHING)
}

/// Mixes the channels and changes the rate, whatever size the pieces have.
pub struct Converter {
    channels: usize,
    // Sample `n` of the result lies `n * down / up` samples into the input.
    up: usize,
    down: usize,
    reach: usize,
    // One row of weights for each place between two input samples.
    weights: Vec<f32>,
    // Input that later samples still need, and where the next one lies in it.
    input: Vec<f32>,
    at: usize,
}

impl Converter {
    pub fn new(rate: u32, channels: u16) -> Option<Self> {
        let (rate, channels) = (rate as usize, channels as usize);
        if !(8_000..=384_000).contains(&rate) || channels == 0 {
            return None;
        }
        let shared = divisor(rate, RATE);
        let (up, down) = (RATE / shared, rate / shared);
        // Leave out what the new rate can't carry, or it would come back as noise.
        let cut = (RATE as f64 / rate as f64).min(1.);
        let reach = (16. / cut).ceil() as usize;
        let mut weights = Vec::with_capacity(up * 2 * reach);
        for place in 0..up {
            let row: Vec<f64> = (0..2 * reach)
                .map(|k| {
                    let t = k as f64 + 1. - reach as f64 - place as f64 / up as f64;
                    let window = (std::f64::consts::FRAC_PI_2 * t / reach as f64).cos();
                    sinc(t * cut * 0.92) * window * window
                })
                .collect();
            let sum: f64 = row.iter().sum();
            weights.extend(row.iter().map(|w| (w / sum) as f32));
        }
        Some(Self {
            channels,
            up,
            down,
            reach,
            weights,
            // Silence before the first sample.
            input: vec![0.; reach],
            at: reach * up,
        })
    }

    pub fn push(&mut self, samples: &[f32], out: &mut Vec<f32>) {
        let mixed = samples
            .chunks_exact(self.channels)
            .map(|frame| frame.iter().sum::<f32>() / self.channels as f32);
        if self.up == self.down {
            out.extend(mixed);
            return;
        }
        self.input.extend(mixed);
        self.convert(out);
    }

    /// What the end of the input still owes.
    pub fn finish(mut self, out: &mut Vec<f32>) {
        if self.up != self.down {
            self.input.resize(self.input.len() + self.reach, 0.);
            self.convert(out);
        }
    }

    fn convert(&mut self, out: &mut Vec<f32>) {
        loop {
            let (whole, place) = (self.at / self.up, self.at % self.up);
            let first = whole + 1 - self.reach;
            let Some(near) = self.input.get(first..first + 2 * self.reach) else {
                break;
            };
            let row = &self.weights[place * 2 * self.reach..][..2 * self.reach];
            out.push(near.iter().zip(row).map(|(s, w)| s * w).sum());
            self.at += self.down;
        }
        let used = (self.at / self.up + 1 - self.reach).min(self.input.len());
        self.input.drain(..used);
        self.at -= used * self.up;
    }
}

fn divisor(a: usize, b: usize) -> usize {
    if b == 0 { a } else { divisor(b, a % b) }
}

fn sinc(t: f64) -> f64 {
    let x = std::f64::consts::PI * t;
    if x.abs() < 1e-9 { 1. } else { x.sin() / x }
}

/// Cuts a long recording where the speaker pauses, so that the recogniser can
/// begin while the rest is still being said.
#[derive(Default)]
pub struct Parts {
    samples: Vec<f32>,
    // Loudness of each whole frame so far.
    levels: Vec<f32>,
}

impl Parts {
    pub fn push(&mut self, samples: &[f32]) -> Option<Vec<f32>> {
        self.samples.extend_from_slice(samples);
        let known = self.levels.len();
        for frame in self.samples[known * FRAME..].as_chunks::<FRAME>().0 {
            self.levels
                .push(frame.iter().map(|s| s * s).sum::<f32>() / FRAME as f32);
        }
        if self.samples.len() < LONG || self.levels.len() == known {
            return None;
        }
        // Both parts keep enough words around them to be understood.
        let half = LONG / 2 / FRAME;
        let (start, quiet) = self.levels[half..]
            .windows(PAUSE)
            .map(|w| w.iter().sum::<f32>() / PAUSE as f32)
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        let usual = self.levels.iter().sum::<f32>() / self.levels.len() as f32;
        // A tenth of the usual loudness, which these are squares of.
        if quiet * 100. > usual && self.samples.len() < LONGEST {
            return None;
        }
        let cut = half + start + PAUSE / 2;
        self.levels.drain(..cut);
        let rest = self.samples.split_off(cut * FRAME);
        Some(std::mem::replace(&mut self.samples, rest))
    }

    pub fn rest(self) -> Vec<f32> {
        self.samples
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: usize, hertz: f32, seconds: f32) -> Vec<f32> {
        (0..(rate as f32 * seconds) as usize)
            .map(|n| (n as f32 * hertz * std::f32::consts::TAU / rate as f32).sin() * 0.5)
            .collect()
    }

    fn convert(rate: usize, channels: u16, samples: &[f32], piece: usize) -> Vec<f32> {
        let mut converter = Converter::new(rate as u32, channels).unwrap();
        let mut out = Vec::new();
        for piece in samples.chunks(piece * channels as usize) {
            converter.push(piece, &mut out);
        }
        converter.finish(&mut out);
        out
    }

    fn loudness(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn a_voice_keeps_its_length_pitch_and_level_at_any_rate() {
        for rate in [8_000, 16_000, 22_050, 44_100, 48_000, 96_000, 192_000] {
            let out = convert(rate, 1, &tone(rate, 440., 1.), 512);
            assert!(out.len().abs_diff(RATE) <= 1, "{rate}: {}", out.len());
            let wanted = tone(RATE, 440., 1.);
            let middle = 1_000..15_000;
            for n in middle {
                assert!(
                    (out[n] - wanted[n]).abs() < 0.01,
                    "{rate} at {n}: {} {}",
                    out[n],
                    wanted[n]
                );
            }
        }
    }

    #[test]
    fn a_pitch_too_high_for_the_result_does_not_return_as_another() {
        for rate in [44_100, 48_000, 96_000] {
            let out = convert(rate, 1, &tone(rate, 11_000., 0.5), 480);
            assert!(loudness(&out[1_000..7_000]) < 0.002, "{rate}");
        }
    }

    #[test]
    fn the_size_of_the_pieces_changes_nothing() {
        let samples = tone(44_100, 300., 0.3);
        let whole = convert(44_100, 1, &samples, samples.len());
        for piece in [1, 7, 441, 4_096] {
            assert_eq!(convert(44_100, 1, &samples, piece), whole, "{piece}");
        }
    }

    #[test]
    fn channels_are_mixed() {
        let one = tone(48_000, 440., 0.2);
        let two: Vec<f32> = one.iter().flat_map(|&s| [s, 0.]).collect();
        let (one, two) = (convert(48_000, 1, &one, 480), convert(48_000, 2, &two, 480));
        assert_eq!(one.len(), two.len());
        assert!(one.iter().zip(&two).all(|(a, b)| (a - b * 2.).abs() < 1e-5));
        assert!(Converter::new(48_000, 0).is_none() && Converter::new(0, 1).is_none());
    }

    #[test]
    fn a_long_recording_is_cut_in_its_pause_and_loses_nothing() {
        let mut said = tone(RATE, 200., 14.);
        said.extend(vec![0.001; RATE / 2]);
        said.extend(tone(RATE, 200., 9.));
        let mut parts = Parts::default();
        let mut all = Vec::new();
        for piece in said.chunks(333) {
            if let Some(part) = parts.push(piece) {
                assert!((14 * RATE..14 * RATE + RATE / 2).contains(&part.len()));
                all.extend(part);
            }
        }
        assert!(!all.is_empty());
        all.extend(parts.rest());
        assert_eq!(all, said);
    }

    #[test]
    fn someone_who_never_pauses_is_still_cut_before_it_gets_too_long() {
        let mut said = tone(RATE, 200., 45.);
        // The least loud moment, but no pause.
        for sample in &mut said[30 * RATE..30 * RATE + RATE / 2] {
            *sample *= 0.5;
        }
        let mut parts = Parts::default();
        let cuts: Vec<_> = said.chunks(320).filter_map(|p| parts.push(p)).collect();
        assert_eq!(cuts.len(), 1);
        assert!((30 * RATE..30 * RATE + RATE / 2).contains(&cuts[0].len()));
        assert_eq!(cuts[0].len() + parts.rest().len(), said.len());
    }

    #[test]
    fn a_short_recording_is_never_cut() {
        let mut parts = Parts::default();
        let mut said = tone(RATE, 200., 9.);
        said.extend(vec![0.; 10 * RATE]);
        assert!(said.chunks(480).all(|p| parts.push(p).is_none()));
    }

    #[test]
    fn only_a_microphone_that_sends_nothing_is_silent() {
        assert!(silent(&[]) && silent(&[0.; 100]) && silent(&[0.00005, -0.00005]));
        assert!(!silent(&[0., 0.0004, 0.]));
    }
}

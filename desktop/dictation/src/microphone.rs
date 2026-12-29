//! The microphone that the system uses by default.
use crate::{Failure, Feed, Opened};
use cpal::{
    Data, Error, ErrorKind, FromSample, Sample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::time::Duration;

/// Starts recording. Dropping the result turns the microphone off.
pub fn open(feed: Feed) -> Result<Opened, Failure> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(Failure::NoMicrophone)?;
    let config = device.default_input_config().map_err(failure)?;
    let convert = converter(config.sample_format()).ok_or(Failure::NoMicrophone)?;
    let lost = feed.clone();
    let stream = device
        .build_input_stream_raw(
            config.config(),
            config.sample_format(),
            move |data, _| feed.sound(convert(data)),
            move |error| {
                if ends(error.kind()) {
                    lost.end();
                }
            },
            Some(Duration::from_secs(5)),
        )
        .map_err(failure)?;
    stream.play().map_err(failure)?;
    Ok(Opened::new(config.sample_rate(), config.channels(), stream))
}

fn failure(error: Error) -> Failure {
    match error.kind() {
        ErrorKind::PermissionDenied => Failure::Denied,
        ErrorKind::DeviceBusy => Failure::Busy,
        _ => Failure::NoMicrophone,
    }
}

// The other kinds are reports about a stream that goes on.
fn ends(kind: ErrorKind) -> bool {
    !matches!(
        kind,
        ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
    )
}

fn converter(format: SampleFormat) -> Option<fn(&Data) -> Vec<f32>> {
    Some(match format {
        SampleFormat::F32 => samples::<f32>,
        SampleFormat::F64 => samples::<f64>,
        SampleFormat::I8 => samples::<i8>,
        SampleFormat::I16 => samples::<i16>,
        SampleFormat::I24 => samples::<cpal::I24>,
        SampleFormat::I32 => samples::<i32>,
        SampleFormat::U8 => samples::<u8>,
        SampleFormat::U16 => samples::<u16>,
        SampleFormat::U32 => samples::<u32>,
        _ => return None,
    })
}

fn samples<T: SizedSample>(data: &Data) -> Vec<f32>
where
    f32: FromSample<T>,
{
    let samples = data.as_slice::<T>().unwrap_or_default();
    samples.iter().map(|s| f32::from_sample(*s)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_can_send_any_usual_format() {
        fn heard<T: SizedSample>(mut samples: [T; 3]) -> Vec<f32> {
            // SAFETY: the pointer, length and format describe the array above.
            let data = unsafe { Data::from_parts(samples.as_mut_ptr().cast(), 3, T::FORMAT) };
            converter(T::FORMAT).unwrap()(&data)
        }
        let half = [0., 0.5, -0.5];
        assert_eq!(heard([0_f32, 0.5, -0.5]), half);
        assert_eq!(heard([0_f64, 0.5, -0.5]), half);
        assert_eq!(heard([0_i8, 64, -64]), half);
        assert_eq!(heard([0_i16, 16_384, -16_384]), half);
        assert_eq!(heard([0_i32, 1 << 30, -(1 << 30)]), half);
        assert_eq!(heard([128_u8, 192, 64]), half);
        assert_eq!(heard([32_768_u16, 49_152, 16_384]), half);
    }

    #[test]
    fn a_change_of_device_or_a_gap_does_not_end_the_recording() {
        for kind in [
            ErrorKind::DeviceChanged,
            ErrorKind::Xrun,
            ErrorKind::RealtimeDenied,
        ] {
            assert!(!ends(kind));
        }
        assert!(ends(ErrorKind::DeviceNotAvailable) && ends(ErrorKind::StreamInvalidated));
    }

    #[test]
    fn the_reason_a_microphone_stays_off_is_told_apart() {
        for (kind, reason) in [
            (ErrorKind::PermissionDenied, Failure::Denied),
            (ErrorKind::DeviceBusy, Failure::Busy),
            (ErrorKind::HostUnavailable, Failure::NoMicrophone),
        ] {
            assert_eq!(failure(Error::new(kind)), reason);
        }
    }
}

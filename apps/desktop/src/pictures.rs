//! Pictures that wait above a prompt and go with it.
//!
//! What a user pastes, drops or chooses can be anything, whatever it is
//! called. [`prepare`] picks the reader by the first bytes, decodes within
//! fixed limits and writes a new file, so nothing else in the old one, such
//! as where a photo was taken, goes to a provider.
mod attach;
pub use attach::{Shelf, Source, all_named, copied};

use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbImage,
    codecs::jpeg::JpegEncoder,
    imageops::{self, FilterType},
    metadata::Orientation,
};
use std::{
    io::{Cursor, Read},
    path::Path,
    sync::Arc,
};

/// The most pictures one prompt may have. The engine checks the same limits.
pub use axio_protocol::picture::EACH_PROMPT as MOST;
use axio_protocol::picture::{BYTES, SIDE};

const SOURCE: usize = 50_000_000;
const PIXELS: u64 = 50_000_000;
/// Room for that many pixels with four channels of 16 bits.
const MEMORY: u64 = PIXELS * 8;
/// The preview's box, at twice the size it is shown in.
const PREVIEW: (u32, u32) = (192, 112);

pub const UNREADABLE: &str =
    "Axio can't read this as a picture. Use PNG, JPEG, WebP, GIF, BMP or TIFF.";
const LARGE: &str = "This picture is too large. Use one of up to 50 MB and 50 million pixels.";
const MISSING: &str = "Axio can't open this picture.";

/// A plain PNG or JPEG file within the engine's limits. Its digest names it.
#[derive(Clone)]
pub struct Picture {
    pub bytes: Arc<[u8]>,
    pub digest: String,
    pub width: u32,
    pub height: u32,
    /// Whether it has fewer pixels than the original.
    pub smaller: bool,
    pub preview: Arc<gpui::Image>,
}

impl Picture {
    pub fn size(&self) -> String {
        size(self.width, self.height)
    }
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.digest == other.digest
    }
}

pub fn size(width: u32, height: u32) -> String {
    format!("{width} × {height}")
}

/// Says after a question which pictures went with it, in the same words as
/// the engine's export.
pub fn line(sizes: &[(u32, u32)]) -> String {
    let list: Vec<_> = sizes.iter().map(|&(w, h)| size(w, h)).collect();
    match list.len() {
        0 => String::new(),
        1 => format!("\n\n(With 1 picture: {})", list[0]),
        n => format!("\n\n(With {n} pictures: {})", list.join(", ")),
    }
}

/// Whether a dropped or copied file is meant as a picture. Axio says so if
/// it cannot read that kind.
pub fn named(path: &Path) -> bool {
    const KINDS: [&str; 11] = [
        "png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "heic", "heif", "avif",
    ];
    path.extension()
        .and_then(|kind| kind.to_str())
        .is_some_and(|kind| KINDS.iter().any(|known| kind.eq_ignore_ascii_case(known)))
}

/// What one send carries.
#[derive(Clone, Default, PartialEq)]
pub struct Message {
    pub text: String,
    pub pictures: Vec<Picture>,
}

impl From<&str> for Message {
    fn from(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            ..Default::default()
        }
    }
}

/// The pictures of a draft, in the order the user added them.
#[derive(Default)]
pub struct Tray(Vec<Slot>);

/// A picture keeps its place while it is read, wherever its draft moves.
enum Slot {
    Reading(Arc<()>),
    Ready(Picture),
}

impl Tray {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn reading(&self) -> bool {
        self.0.iter().any(|slot| matches!(slot, Slot::Reading(_)))
    }

    /// Keeps places for `count` more, or none if they do not all fit.
    pub fn reserve(&mut self, count: usize) -> Option<Vec<Arc<()>>> {
        if self.0.len() + count > MOST {
            return None;
        }
        let places: Vec<_> = (0..count).map(|_| Arc::default()).collect();
        self.0.extend(places.iter().cloned().map(Slot::Reading));
        Some(places)
    }

    pub fn holds(&self, place: &Arc<()>) -> Option<usize> {
        self.0
            .iter()
            .position(|slot| matches!(slot, Slot::Reading(own) if Arc::ptr_eq(own, place)))
    }

    /// Fills a place, or gives it up. False if this draft has the picture.
    pub fn settle(&mut self, at: usize, picture: Option<Picture>) -> bool {
        let again = picture.as_ref().is_some_and(|p| self.ready().contains(p));
        match picture.filter(|_| !again) {
            Some(picture) => self.0[at] = Slot::Ready(picture),
            None => drop(self.0.remove(at)),
        }
        !again
    }

    pub fn put(&mut self, pictures: Vec<Picture>) {
        self.0 = pictures.into_iter().map(Slot::Ready).collect();
    }

    pub fn remove(&mut self, digest: &str) {
        self.0
            .retain(|slot| !matches!(slot, Slot::Ready(picture) if picture.digest == digest));
    }

    /// Each place, empty while its picture is read.
    pub fn places(&self) -> impl Iterator<Item = Option<&Picture>> {
        self.0.iter().map(|slot| match slot {
            Slot::Reading(_) => None,
            Slot::Ready(picture) => Some(picture),
        })
    }

    pub fn ready(&self) -> Vec<Picture> {
        self.places().flatten().cloned().collect()
    }
}

pub fn load(path: &Path) -> Result<Picture, &'static str> {
    // Opening something else, such as a pipe, could wait forever.
    if !path.metadata().is_ok_and(|meta| meta.is_file()) {
        return Err(MISSING);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(SOURCE as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| MISSING)?;
    prepare(&bytes)
}

/// Makes the file that goes to the provider. This can take a second.
pub fn prepare(bytes: &[u8]) -> Result<Picture, &'static str> {
    // A panic in a reader would end the app, and with it every open draft.
    std::panic::catch_unwind(|| convert(bytes)).unwrap_or(Err(UNREADABLE))
}

fn convert(bytes: &[u8]) -> Result<Picture, &'static str> {
    if bytes.len() > SOURCE {
        return Err(LARGE);
    }
    let format = image::guess_format(bytes).map_err(|_| UNREADABLE)?;
    let image = on_white(decode(bytes, format)?);
    let original = image.dimensions();
    let longest = original.0.max(original.1);
    let image = if longest > SIDE {
        shrink(&image, f64::from(SIDE) / f64::from(longest))
    } else {
        image
    };
    let (bytes, image) = encode(image, format == ImageFormat::Jpeg)?;
    let (width, height) = image.dimensions();
    let scale = (f64::from(PREVIEW.0) / f64::from(width))
        .min(f64::from(PREVIEW.1) / f64::from(height))
        .min(1.);
    Ok(Picture {
        digest: crate::drafts::fingerprint(&bytes),
        bytes: bytes.into(),
        width,
        height,
        smaller: (width, height) != original,
        preview: Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            png(&shrink(&image, scale))?,
        )),
    })
}

fn decode(bytes: &[u8], format: ImageFormat) -> Result<DynamicImage, &'static str> {
    use ImageFormat::*;
    // GPUI turns on more readers than these.
    if !matches!(format, Png | Jpeg | WebP | Gif | Bmp | Tiff) {
        return Err(UNREADABLE);
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(MEMORY);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(problem)?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 {
        return Err(UNREADABLE);
    }
    if u64::from(width) * u64::from(height) > PIXELS || decoder.total_bytes() > MEMORY {
        return Err(LARGE);
    }
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(problem)?;
    image.apply_orientation(turned);
    Ok(image)
}

fn problem(error: image::ImageError) -> &'static str {
    match error {
        image::ImageError::Limits(_) => LARGE,
        _ => UNREADABLE,
    }
}

/// The preview then shows a transparent picture just as the model gets it.
fn on_white(image: DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.into_rgb8();
    }
    let mut image = image.into_rgba8();
    for pixel in image.pixels_mut() {
        let [.., alpha] = pixel.0;
        for channel in &mut pixel.0[..3] {
            let sum = u32::from(*channel) * u32::from(alpha) + 255 * (255 - u32::from(alpha));
            *channel = ((sum + 127) / 255) as u8;
        }
    }
    DynamicImage::ImageRgba8(image).into_rgb8()
}

fn shrink(image: &RgbImage, scale: f64) -> RgbImage {
    let side = |pixels: u32| ((f64::from(pixels) * scale).round() as u32).max(1);
    let (width, height) = (side(image.width()), side(image.height()));
    imageops::resize(image, width, height, FilterType::CatmullRom)
}

fn png(image: &RgbImage) -> Result<Vec<u8>, &'static str> {
    let mut file = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut file), ImageFormat::Png)
        .map_err(problem)?;
    Ok(file)
}

/// PNG keeps small text sharp. Photos get too large for it.
fn encode(mut image: RgbImage, photo: bool) -> Result<(Vec<u8>, RgbImage), &'static str> {
    if !photo {
        let file = png(&image)?;
        if file.len() <= BYTES {
            return Ok((file, image));
        }
    }
    loop {
        for quality in [90, 75] {
            let mut file = Vec::new();
            JpegEncoder::new_with_quality(&mut file, quality)
                .encode_image(&image)
                .map_err(problem)?;
            if file.len() <= BYTES {
                return Ok((file, image));
            }
        }
        image = shrink(&image, 0.75);
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub use tests::{heavy, sample};

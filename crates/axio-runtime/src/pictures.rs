//! Pictures a user sends with a prompt.
//!
//! The host hands over whole files, already made small enough. Nothing is
//! decoded here: [`read`] walks the parts of a PNG or JPEG file from its
//! first byte to its last, so a cut-off, padded or wrongly labelled file is
//! refused before it is stored or sent. A picture is kept in the session
//! store under its digest, and [`choose`] decides which ones a request
//! carries again.

use std::fmt;

use axio_core::{History, Picture, PictureFormat};
use base64::{Engine, engine::general_purpose::STANDARD};

use crate::digest::{Digest, digest};
use crate::session::{self, Keep, Store};

/// The most pictures one prompt may have.
pub const EACH_PROMPT: usize = 5;
/// The longest side, in pixels.
pub const SIDE: u32 = 1_568;
/// The largest file.
pub const BYTES: usize = 1_500_000;
/// The most pictures in one request.
pub const EACH_REQUEST: usize = 20;
/// Older pictures leave a request this many at a time, so that not every
/// new picture changes its beginning, which the provider may have cached.
const LEAVE: usize = 10;
/// The most bytes of pictures in one request. In base64 they stay well
/// below the request limit.
const REQUEST_BYTES: usize = 9_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    /// Not a whole PNG or JPEG file.
    Unreadable,
    /// More pixels than [`SIDE`] allows.
    Dimensions,
    /// More bytes than [`BYTES`].
    Size,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Problem::Unreadable => "it is not a complete PNG or JPEG file",
            Problem::Dimensions => "it is larger than 1,568 pixels on one side",
            Problem::Size => "it is larger than 1.5 MB",
        })
    }
}

impl std::error::Error for Problem {}

/// Checks a file and describes it. Its name plays no part.
pub fn read(bytes: &[u8]) -> Result<Picture, Problem> {
    if bytes.len() > BYTES {
        return Err(Problem::Size);
    }
    let (format, (width, height)) = if bytes.starts_with(PNG) {
        (PictureFormat::Png, png(bytes).ok_or(Problem::Unreadable)?)
    } else {
        (PictureFormat::Jpeg, jpeg(bytes).ok_or(Problem::Unreadable)?)
    };
    if width == 0 || height == 0 {
        return Err(Problem::Unreadable);
    }
    if width > SIDE || height > SIDE {
        return Err(Problem::Dimensions);
    }
    Ok(Picture {
        key: digest(bytes).to_string(),
        format,
        width,
        height,
        bytes: Some(bytes.into()),
    })
}

/// The file of a picture in base64, or `None` while it is left out.
pub fn encoded(picture: &Picture) -> Option<String> {
    picture.bytes.as_deref().map(|bytes| STANDARD.encode(bytes))
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

fn png(bytes: &[u8]) -> Option<(u32, u32)> {
    let word = |at: usize| Some(u32::from_be_bytes(*bytes.get(at..)?.first_chunk()?));
    let mut at = PNG.len();
    let (mut size, mut data) = (None, false);
    loop {
        let length = usize::try_from(word(at)?).ok()?;
        let kind = bytes.get(at + 4..at + 8)?;
        let body = at + 8;
        // Every part ends with a checksum of four bytes.
        let next = body.checked_add(length)?.checked_add(4)?;
        if next > bytes.len() {
            return None;
        }
        match kind {
            b"IHDR" if size.is_none() && at == PNG.len() && length == 13 => {
                size = Some((word(body)?, word(body + 4)?));
            }
            b"IHDR" => return None,
            b"IDAT" => data = true,
            b"IEND" => return (data && next == bytes.len()).then_some(size?),
            _ => {}
        }
        size?;
        at = next;
    }
}

fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let half = |at: usize| Some(u16::from_be_bytes(*bytes.get(at..)?.first_chunk()?));
    if !bytes.starts_with(b"\xff\xd8\xff") || !bytes.ends_with(b"\xff\xd9") {
        return None;
    }
    let mut at = 2;
    let mut size = None;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        let length = usize::from(half(at + 2)?);
        if length < 2 || at + 2 + length > bytes.len() {
            return None;
        }
        match marker {
            // The start of a frame. 0xc4, 0xc8 and 0xcc are something else.
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                size = Some((u32::from(half(at + 7)?), u32::from(half(at + 5)?)));
            }
            // The picture itself follows, up to the end checked above.
            0xda => return size,
            0x00..=0xbf | 0xd0..=0xd9 | 0xff => return None,
            _ => {}
        }
        at += 2 + length;
    }
}

/// What the model is told about a prompt's pictures. The text stays in the
/// conversation when the pictures themselves no longer go along.
pub fn note(pictures: &[Picture]) -> String {
    let list: Vec<String> = pictures
        .iter()
        .map(|p| format!("{} × {}", p.width, p.height))
        .collect();
    format!(
        "\n\n[Axio context update] Pictures with this message: {} ({}). Older pictures are left \
         out of later requests.",
        list.len(),
        list.join(", ")
    )
}

/// Keeps the files of `pictures` in the store. Hold the result until the
/// prompt that names them is recorded.
pub fn keep<'a>(
    store: &'a Store,
    pictures: &[Picture],
) -> Result<Option<Keep<'a>>, session::Error> {
    if pictures.is_empty() {
        return Ok(None);
    }
    let keep = store.keep()?;
    for picture in pictures {
        if let (Some(digest), Some(bytes)) = (Digest::parse(&picture.key), &picture.bytes) {
            keep.put(digest, bytes)?;
        }
    }
    Ok(Some(keep))
}

/// Decides which pictures of a conversation the next request carries: the
/// newest ones within the limits, and none for a model that is not known
/// to read them. A picture whose file is missing or no longer the same is
/// left out. Returns how many those are.
pub fn choose(history: &mut History, readable: bool, store: &Store) -> usize {
    choose_with(history, readable, |key| {
        store.get_blob(Digest::parse(key)?).ok().flatten()
    })
}

/// `load` gives the file for a key.
fn choose_with(
    history: &mut History,
    readable: bool,
    mut load: impl FnMut(&str) -> Option<Vec<u8>>,
) -> usize {
    let all = history.pictures_mut().count();
    let over = all.saturating_sub(EACH_REQUEST);
    let most = all - over.div_ceil(LEAVE) * LEAVE;
    let (mut room, mut missing) = (REQUEST_BYTES, 0);
    for (index, picture) in history.pictures_mut().enumerate() {
        if !readable || index >= most || room == 0 {
            picture.bytes = None;
            continue;
        }
        if picture.bytes.is_none() {
            picture.bytes = load(&picture.key)
                .filter(|bytes| read(bytes).is_ok_and(|p| p.key == picture.key))
                .map(Into::into);
        }
        match &picture.bytes {
            None => missing += 1,
            Some(bytes) if bytes.len() <= room => room -= bytes.len(),
            // Every older one is left out too, so none is skipped.
            Some(_) => {
                picture.bytes = None;
                room = 0;
            }
        }
    }
    missing
}

#[cfg(test)]
mod tests;

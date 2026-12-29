use super::*;
use image::{Rgb, Rgba, RgbaImage};

fn file(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// Stripes, so that a turned or wrongly scaled picture shows.
fn stripes(width: u32, height: u32) -> DynamicImage {
    RgbImage::from_fn(width, height, |x, _| {
        Rgb(if x < width / 2 {
            [200, 30, 30]
        } else {
            [30, 30, 200]
        })
    })
    .into()
}

/// A made-up picture ready to send.
pub fn sample(width: u32) -> Picture {
    prepare(&file(&stripes(width, 4), ImageFormat::Png)).unwrap()
}

/// One that only fits as a JPEG file.
pub fn heavy() -> Picture {
    prepare(&file(&noise(1_568, 1_200), ImageFormat::Png)).unwrap()
}

fn noise(width: u32, height: u32) -> DynamicImage {
    let mut state = 7_u32;
    RgbImage::from_fn(width, height, |_, _| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [a, b, c, _] = state.to_be_bytes();
        Rgb([a, b, c])
    })
    .into()
}

fn opened(picture: &Picture) -> RgbImage {
    let image = image::load_from_memory(&picture.bytes).unwrap().into_rgb8();
    assert_eq!(image.dimensions(), (picture.width, picture.height));
    assert!(picture.bytes.len() <= BYTES && picture.width.max(picture.height) <= SIDE);
    assert_eq!(picture.digest, crate::drafts::fingerprint(&picture.bytes));
    image
}

fn near(found: &Rgb<u8>, wanted: [u8; 3]) -> bool {
    found.0.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) < 12)
}

#[test]
fn every_format_becomes_a_plain_png_or_jpeg() {
    use ImageFormat::*;
    for format in [Png, Jpeg, WebP, Gif, Bmp, Tiff] {
        let picture = prepare(&file(&stripes(64, 32), format)).unwrap();
        let image = opened(&picture);
        assert_eq!(
            (picture.size().as_str(), picture.smaller),
            ("64 × 32", false)
        );
        assert!(near(image.get_pixel(3, 3), [200, 30, 30]), "{format:?}");
        assert!(near(image.get_pixel(60, 30), [30, 30, 200]), "{format:?}");
        let expected = if format == Jpeg { Jpeg } else { Png };
        assert_eq!(image::guess_format(&picture.bytes).unwrap(), expected);
    }
}

#[test]
fn a_large_picture_gets_smaller_and_says_so() {
    let picture = prepare(&file(&stripes(3_000, 40), ImageFormat::Png)).unwrap();
    assert_eq!(
        (picture.size().as_str(), picture.smaller),
        ("1568 × 21", true)
    );
    assert!(near(opened(&picture).get_pixel(9, 9), [200, 30, 30]));
    // A very long one keeps at least one pixel.
    let picture = prepare(&file(&stripes(2, 20_000), ImageFormat::Png)).unwrap();
    assert_eq!(picture.size(), "1 × 1568");
    opened(&picture);
}

#[test]
fn a_picture_too_heavy_for_png_becomes_a_jpeg() {
    let picture = heavy();
    opened(&picture);
    assert_eq!(
        image::guess_format(&picture.bytes).unwrap(),
        ImageFormat::Jpeg
    );
}

#[test]
fn what_is_see_through_becomes_white() {
    let image = RgbaImage::from_fn(8, 8, |x, _| {
        Rgba(if x < 4 { [0, 0, 0, 0] } else { [0, 0, 0, 128] })
    });
    let picture = prepare(&file(&image.into(), ImageFormat::Png)).unwrap();
    let image = opened(&picture);
    assert_eq!(image.get_pixel(1, 1).0, [255; 3]);
    assert_eq!(image.get_pixel(6, 1).0, [127; 3]);
}

/// Puts a block of camera data after the first two bytes of a JPEG file. It
/// says that the camera was held on its side.
fn from_a_camera(jpeg: &[u8]) -> Vec<u8> {
    let mut data = b"Exif\0\0MM\0*\0\0\0\x08\0\x02".to_vec();
    data.extend(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0");
    data.extend(b"\x01\x0f\0\x02\0\0\0\x0b\0\0\0\x26");
    data.extend(b"\0\0\0\0Reef Beach\0");
    let mut out = jpeg[..2].to_vec();
    out.extend(b"\xff\xe1");
    out.extend((data.len() as u16 + 2).to_be_bytes());
    out.extend(data);
    out.extend(&jpeg[2..]);
    out
}

#[test]
fn a_photo_is_turned_upright_and_loses_its_camera_data() {
    let photo = from_a_camera(&file(&stripes(64, 32), ImageFormat::Jpeg));
    assert!(photo.windows(4).any(|part| part == b"Reef"));
    let picture = prepare(&photo).unwrap();
    assert_eq!(
        (picture.size().as_str(), picture.smaller),
        ("32 × 64", false)
    );
    let image = opened(&picture);
    assert!(near(image.get_pixel(16, 3), [200, 30, 30]));
    assert!(near(image.get_pixel(16, 60), [30, 30, 200]));
    for part in [&b"Reef"[..], b"Exif"] {
        assert!(!picture.bytes.windows(4).any(|found| found == part));
    }
}

#[test]
fn a_broken_or_foreign_file_is_refused() {
    let png = file(&stripes(64, 32), ImageFormat::Png);
    let mut damaged = png.clone();
    damaged[40] ^= 0x55;
    for bytes in [
        &b""[..],
        b"\x89PNG\r\n\x1a\n",
        b"\xff\xd8\xff",
        b"GIF89a",
        b"RIFF\x04\0\0\0WEBP",
        b"%PDF-1.7 not a picture",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        &png[..png.len() / 2],
        &damaged,
    ] {
        assert_eq!(prepare(bytes).err(), Some(UNREADABLE), "{bytes:?}");
    }
    // The name plays no part, and other formats stay closed.
    let farbfeld = b"farbfeld\0\0\0\x01\0\0\0\x01\0\0\0\0\0\0\0\0";
    assert_eq!(prepare(farbfeld).err(), Some(UNREADABLE));
}

#[test]
fn a_small_file_that_claims_a_huge_picture_is_refused() {
    let mut png = file(&stripes(8, 8), ImageFormat::Png);
    png[16..24].copy_from_slice(&[0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60]);
    let sum = crc(&png[12..29]);
    png[29..33].copy_from_slice(&sum.to_be_bytes());
    assert_eq!(prepare(&png).err(), Some(LARGE));

    let mut bmp = file(&stripes(8, 8), ImageFormat::Bmp);
    bmp[18..26].copy_from_slice(&[0x60, 0xea, 0, 0, 0x60, 0xea, 0, 0]);
    assert_eq!(prepare(&bmp).err(), Some(LARGE));

    let mut gif = file(&stripes(8, 8), ImageFormat::Gif);
    gif[6..10].copy_from_slice(&[0xff; 4]);
    assert_eq!(prepare(&gif).err(), Some(LARGE));

    assert_eq!(prepare(&vec![0; SOURCE + 1]).err(), Some(LARGE));
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |sum: u32, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ (0xedb8_8320 & (sum & 1).wrapping_neg())
        })
    })
}

/// Every file with one part changed is either refused or becomes a whole
/// picture. None ends the app.
#[test]
fn damage_anywhere_never_gets_through_unchecked() {
    use ImageFormat::*;
    for format in [Png, Jpeg, WebP, Gif, Bmp, Tiff] {
        let good = file(&stripes(24, 12), format);
        let step = (good.len() / 60).max(1);
        for at in (0..good.len()).step_by(step) {
            for value in [0x00, 0x7f, 0xff] {
                let mut bad = good.clone();
                bad[at] = value;
                if let Ok(picture) = prepare(&bad) {
                    opened(&picture);
                }
            }
            if let Ok(picture) = prepare(&good[..at]) {
                opened(&picture);
            }
        }
    }
}

#[test]
fn only_an_ordinary_file_is_opened() {
    let folder = crate::project::fixture();
    let path = folder.join("wave.txt");
    std::fs::write(&path, file(&stripes(8, 4), ImageFormat::Png)).unwrap();
    assert_eq!(load(&path).unwrap().size(), "8 × 4");
    assert_eq!(load(&folder).err(), Some(MISSING));
    assert_eq!(load(&folder.join("gone.png")).err(), Some(MISSING));
}

#[test]
fn a_draft_takes_five_pictures_in_order_and_each_one_once() {
    let mut tray = Tray::default();
    assert!(tray.reserve(6).is_none() && tray.is_empty());
    let places = tray.reserve(3).unwrap();
    let mut settle = |place: usize, picture| {
        let at = tray.holds(&places[place]).unwrap();
        tray.settle(at, picture)
    };
    // The second is ready before the first, and the third cannot be read.
    assert!(settle(1, Some(sample(6))));
    assert!(settle(0, Some(sample(4))));
    assert!(settle(2, None));
    let widths = |tray: &Tray| tray.ready().iter().map(|p| p.width).collect::<Vec<_>>();
    assert_eq!((widths(&tray), tray.reading()), (vec![4, 6], false));

    let places = tray.reserve(2).unwrap();
    let at = tray.holds(&places[0]).unwrap();
    assert!(!tray.settle(at, Some(sample(6))));
    assert_eq!((tray.len(), widths(&tray)), (3, vec![4, 6]));
    tray.remove(&sample(4).digest);
    assert_eq!((widths(&tray), tray.reading()), (vec![6], true));
    assert!(tray.reserve(4).is_none() && tray.reserve(3).is_some());
    // Its draft was sent or cleared meanwhile.
    assert!(Tray::default().holds(&places[1]).is_none());
}

#[test]
fn a_question_says_which_pictures_went_with_it() {
    assert_eq!(line(&[]), "");
    assert_eq!(line(&[(640, 9)]), "\n\n(With 1 picture: 640 × 9)");
    assert_eq!(
        line(&[(640, 9), (8, 4)]),
        "\n\n(With 2 pictures: 640 × 9, 8 × 4)"
    );
}

//! What webcams send as MJPEG.

use crate::{pool::Pool, system::mjpeg::decode};
use incular_platform::PhysicalSize;
use incular_video::FramePlanes as _;

const SIZE: PhysicalSize = PhysicalSize::new(32, 16);

fn jpeg() -> Vec<u8> {
    let picture = image::RgbImage::from_fn(32, 16, |x, _| {
        image::Rgb(if x < 16 { [255, 0, 0] } else { [0, 0, 255] })
    });
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100)
        .encode_image(&picture)
        .unwrap();
    jpeg
}

/// Takes the Huffman tables out.
fn without_tables(jpeg: &[u8]) -> Vec<u8> {
    let mut kept = jpeg[..2].to_vec();
    let mut rest = &jpeg[2..];
    while rest[1] != 0xda {
        let length = 2 + usize::from(u16::from_be_bytes([rest[2], rest[3]]));
        if rest[1] != 0xc4 {
            kept.extend_from_slice(&rest[..length]);
        }
        rest = &rest[length..];
    }
    kept.extend_from_slice(rest);
    kept
}

#[track_caller]
fn shows_red_and_blue(jpeg: &[u8], pool: &Pool) {
    let (size, picture) = decode(jpeg, pool).unwrap();
    assert_eq!(size, SIZE);
    let plane = picture.plane(0);
    assert_eq!(plane.stride, 32 * 4);
    let pixel = |x: usize| &plane.data[(8 * 32 + x) * 4..][..4];
    assert!(pixel(4)[0] > 230 && pixel(4)[2] < 25, "{:?}", pixel(4));
    assert!(pixel(28)[0] < 25 && pixel(28)[2] > 230, "{:?}", pixel(28));
    assert_eq!(pixel(4)[3], 255);
}

#[test]
fn pictures_decode_with_or_without_their_tables() {
    let pool = Pool::default();
    let jpeg = jpeg();
    shows_red_and_blue(&jpeg, &pool);
    let short = without_tables(&jpeg);
    assert!(short.len() < jpeg.len());
    shows_red_and_blue(&short, &pool);
}

#[test]
fn damaged_pictures_are_left_out() {
    let pool = Pool::default();
    for damaged in [
        &[][..],
        &[0xff],
        &[0xff, 0xd8],
        &jpeg()[..100],
        b"no picture",
    ] {
        assert!(decode(damaged, &pool).is_none());
    }
}

#[test]
fn a_dropped_picture_leaves_its_memory_to_the_next() {
    let pool = Pool::default();
    let first = pool.take(100);
    let place = first.bytes.as_ptr();
    drop(first);
    assert_eq!(pool.take(80).bytes.as_ptr(), place);
}

//! The JPEG pictures that most webcams send for anything above VGA.

use crate::pool::{Pool, Pooled};
use incular_platform::PhysicalSize;
use std::borrow::Cow;
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// The picture in RGBA, or `None` if it is damaged.
pub(crate) fn decode(jpeg: &[u8], pool: &Pool) -> Option<(PhysicalSize, Pooled)> {
    let jpeg = with_tables(jpeg);
    let options = DecoderOptions::new_fast().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(&*jpeg), options);
    decoder.decode_headers().ok()?;
    let info = decoder.info()?;
    let size = PhysicalSize::new(info.width.into(), info.height.into());
    let mut picture = pool.take(decoder.output_buffer_size()?);
    decoder.decode_into(&mut picture.bytes).ok()?;
    picture.planes[0] = (0, size.width * 4);
    Some((size, picture))
}

/// Many cameras leave out the Huffman tables, since they are always the same.
/// The decoder knows them, but uses them only for pictures that say they are
/// from an AVI file.
fn with_tables(jpeg: &[u8]) -> Cow<'_, [u8]> {
    const MARK: &[u8] = b"\xff\xd8\xff\xe0\x00\x10AVI1\0\0\0\0\0\0\0\0\0\0";
    if !jpeg.starts_with(&[0xff, 0xd8]) || has_tables(jpeg) {
        return Cow::Borrowed(jpeg);
    }
    Cow::Owned([MARK, &jpeg[2..]].concat())
}

fn has_tables(jpeg: &[u8]) -> bool {
    const TABLES: u8 = 0xc4;
    const SCAN: u8 = 0xda;
    let mut rest = &jpeg[2..];
    while let [0xff, marker, high, low, ..] = *rest {
        match marker {
            TABLES => return true,
            SCAN => return false,
            _ => {}
        }
        let length = usize::from(u16::from_be_bytes([high, low]));
        rest = rest.get(2 + length..).unwrap_or_default();
    }
    // Something the decoder has to say more about.
    true
}

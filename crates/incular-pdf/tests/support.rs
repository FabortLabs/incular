//! Looks into a finished file, without a PDF reader.

use flate2::read::ZlibDecoder;
use incular_pdf::{Document, PageFormat, Pdf};
use incular_rendering::{Canvas, DisplayList};
use incular_widgets::Widget;
use std::io::Read as _;

/// The file as text, with every stream unpacked.
pub fn unpacked(pdf: &Pdf) -> String {
    let mut text = String::new();
    let mut rest = &pdf.bytes()[..];
    while let Some(start) = find(rest, b"stream\n") {
        let (head, stream) = rest.split_at(start + b"stream\n".len());
        text.push_str(&String::from_utf8_lossy(head));
        let end = find(stream, b"endstream").expect("a stream ends");
        let mut content = Vec::new();
        if ZlibDecoder::new(&stream[..end])
            .read_to_end(&mut content)
            .is_ok()
        {
            text.push_str(&String::from_utf8_lossy(&content));
        }
        rest = &stream[end + b"endstream".len()..];
    }
    text.push_str(&String::from_utf8_lossy(rest));
    text
}

fn find(bytes: &[u8], wanted: &[u8]) -> Option<usize> {
    bytes
        .windows(wanted.len())
        .position(|window| window == wanted)
}

/// Whether some part of the file is a picture.
pub fn has_images(pdf: &Pdf) -> bool {
    unpacked(pdf).contains("/Subtype/Image")
}

pub fn widget(widget: impl Into<Widget>) -> Pdf {
    Document::new("Test")
        .page(PageFormat::A5, widget)
        .build()
        .expect("the page is valid")
}

pub fn scene(scene: DisplayList) -> Pdf {
    Document::new("Test")
        .scene(PageFormat::A5, scene)
        .build()
        .expect("the scene is valid")
}

pub fn canvas(draw: impl FnOnce(&mut Canvas)) -> Pdf {
    let mut canvas = Canvas::default();
    draw(&mut canvas);
    scene(canvas.finish())
}

/// Text in Inter, which has ligatures, whatever fonts the machine has.
pub fn use_inter() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../incular-web/fonts/Inter-Regular.ttf"
    );
    incular_text::register_application_font(std::fs::read(path).expect("the font is there"));
}

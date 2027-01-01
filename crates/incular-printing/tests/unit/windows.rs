//! Windows' PDF reader, onto a picture in place of a printer. Its documents do
//! not say that it follows the transform which puts a page on the paper.

use crate::{
    layout::Size,
    system::{Apartment, draw::Printer, open},
};
use std::{fmt::Write as _, slice};
use windows::{
    Data::Pdf::PdfPage,
    Win32::{
        Graphics::{
            Direct2D::{
                Common::{D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT},
                D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ,
                D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_MAP_OPTIONS_READ,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        },
        System::Com::COINIT_MULTITHREADED,
    },
    core::{Interface as _, Result},
};

/// 144 by 72 points, which are 192 by 96 units, with a black square in the
/// lower left corner.
fn pdf() -> Vec<u8> {
    const OBJECTS: [&str; 4] = [
        "<</Type/Catalog/Pages 2 0 R>>",
        "<</Type/Pages/Kids[3 0 R]/Count 1>>",
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 144 72]/Contents 4 0 R/Resources<<>>>>",
        "<</Length 14>>\nstream\n0 0 36 36 re f\nendstream",
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut table = String::from("0000000000 65535 f \n");
    for (index, object) in OBJECTS.iter().enumerate() {
        writeln!(table, "{:010} 00000 n ", pdf.len()).unwrap();
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
    }
    let start = pdf.len();
    write!(
        pdf,
        "xref\n0 5\n{table}trailer\n<</Size 5/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n"
    )
    .unwrap();
    pdf.into_bytes()
}

/// The blue, green, red and alpha of each unit of `paper`, row by row.
fn draw(printer: &Printer, page: &PdfPage, paper: Size) -> Result<Vec<u8>> {
    let size = D2D_SIZE_U {
        width: paper.width as u32,
        height: paper.height as u32,
    };
    let bitmap = |options| {
        let properties = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: options,
            ..Default::default()
        };
        // SAFETY: the bitmap starts empty, and `properties` outlives the call.
        unsafe {
            printer
                .context
                .CreateBitmap(size, None, 0, &raw const properties)
        }
    };
    let target = bitmap(D2D1_BITMAP_OPTIONS_TARGET)?;
    printer.draw(page, paper, &target.cast()?)?;
    let copy = bitmap(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?;
    // SAFETY: both bitmaps have the same size and format. The rows are read
    // while mapped, each as long as the bitmap is wide.
    unsafe {
        copy.CopyFromBitmap(None, &target, None)?;
        let map = copy.Map(D2D1_MAP_OPTIONS_READ)?;
        let pixels = (0..size.height as usize)
            .flat_map(|row| {
                let start = map.bits.add(row * map.pitch as usize);
                slice::from_raw_parts(start, size.width as usize * 4)
            })
            .copied()
            .collect();
        copy.Unmap()?;
        Ok(pixels)
    }
}

#[test]
fn a_page_lands_where_the_layout_puts_it() -> Result<()> {
    let _apartment = Apartment::enter(COINIT_MULTITHREADED)?;
    let page = open(&pdf())?.GetPage(0)?;
    let printer = Printer::new()?;
    // Twice as high as the page is wide: it is turned, and moved to the middle.
    let paper = Size {
        width: 200.0,
        height: 400.0,
    };
    let pixels = draw(&printer, &page, paper)?;
    // Opaque and dark: outside the page nothing is drawn.
    let is_black = |x: usize, y: usize| {
        let pixel = &pixels[(y * 200 + x) * 4..][..4];
        pixel[0] < 64 && pixel[3] > 192
    };
    // The page covers 52..148 by 104..296, clockwise: its lower left corner is
    // the upper left one now.
    assert!(is_black(60, 112), "the square is not where it belongs");
    assert!(is_black(90, 140));
    assert!(!is_black(110, 112));
    assert!(!is_black(60, 160));
    assert!(!is_black(60, 280));
    Ok(())
}

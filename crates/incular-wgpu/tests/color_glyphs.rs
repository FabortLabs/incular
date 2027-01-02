//! Colour glyphs keep their own colors: layered outlines, gradients and
//! bitmaps, drawn from fonts small enough to check single pixels.
#![cfg(not(target_arch = "wasm32"))]

use incular_assets::{FontHandle, FontId};
use incular_core::{Color, Offset, Rect, Size};
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, GlyphPosition, GlyphRun, PaintCommand};
use incular_wgpu::{FrameOutcome, WgpuRenderer};
use std::sync::Arc;

const SIDE: u32 = 128;
/// A `CPAL` entry that means the color of the text.
const FOREGROUND: u16 = 0xFFFF;

const WHOLE: u16 = 1;
const LEFT: u16 = 2;
const RIGHT: u16 = 3;
/// A glyph without a colour version.
const PLAIN: u16 = 4;
const GRADIENT: u16 = 5;

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(SIDE, SIDE));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for colour glyphs: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

/// Big-endian table data.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn u16s(mut self, values: &[u16]) -> Self {
        self.0.extend(values.iter().flat_map(|v| v.to_be_bytes()));
        self
    }
    fn u32s(mut self, values: &[u32]) -> Self {
        self.0.extend(values.iter().flat_map(|v| v.to_be_bytes()));
        self
    }
    fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend(bytes);
        self
    }
}

/// A font of 1000 units per em whose glyphs are the boxes named above.
fn font(id: u64, color_tables: Vec<(&[u8; 4], Vec<u8>)>) -> FontHandle {
    let boxes: [Option<[u16; 4]>; 6] = [
        None,
        Some([0, 0, 1000, 1000]),
        Some([0, 0, 500, 1000]),
        Some([500, 0, 1000, 1000]),
        Some([0, 0, 1000, 1000]),
        Some([0, 0, 1000, 1000]),
    ];
    font_with_boxes(id, boxes, color_tables)
}

fn font_with_boxes(
    id: u64,
    boxes: [Option<[u16; 4]>; 6],
    color_tables: Vec<(&[u8; 4], Vec<u8>)>,
) -> FontHandle {
    let mut glyf = Vec::new();
    let mut loca = vec![0_u32];
    for outline in boxes {
        if let Some([left, bottom, right, top]) = outline {
            let (width, height) = (right - left, top - bottom);
            glyf.extend(
                Bytes::default()
                    .u16s(&[1, left, bottom, right, top, 3, 0])
                    .raw(&[1; 4])
                    .u16s(&[left, 0, width, 0])
                    .u16s(&[bottom, height, 0, height.wrapping_neg()])
                    .0,
            );
        }
        loca.push(glyf.len() as u32);
    }
    let count = boxes.len() as u16;
    let mut tables = vec![
        (
            b"head",
            Bytes::default()
                .u16s(&[1, 0, 0, 0, 0, 0, 0x5F0F, 0x3CF5, 0, 1000])
                .u32s(&[0; 4])
                .u16s(&[0, 0, 1000, 1000, 0, 8, 2, 1, 0])
                .0,
        ),
        (
            b"maxp",
            Bytes::default().u16s(&[1, 0, count, 4, 1]).u16s(&[0; 11]).0,
        ),
        (
            b"hhea",
            Bytes::default()
                .u16s(&[1, 0, 1000, 0, 0, 1000])
                .u16s(&[0; 11])
                .u16s(&[count])
                .0,
        ),
        (
            b"hmtx",
            Bytes::default()
                // The left bearing is where each box starts.
                .u16s(
                    &boxes
                        .map(|outline| [1000, outline.map_or(0, |[left, ..]| left)])
                        .concat(),
                )
                .0,
        ),
        (
            b"cmap",
            Bytes::default()
                .u16s(&[0, 1, 3, 10])
                .u32s(&[12])
                .u16s(&[12, 0])
                // The letters from A on are the glyphs from `WHOLE` on.
                .u32s(&[28, 0, 1, 0x41, 0x40 + u32::from(GRADIENT), 1])
                .0,
        ),
        // No names, but font collections skip a font without the table.
        (b"name", Bytes::default().u16s(&[0, 0, 6]).0),
        (b"loca", Bytes::default().u32s(&loca).0),
        (b"glyf", glyf),
    ];
    tables.extend(color_tables);
    tables.sort_by_key(|(tag, _)| **tag);
    let mut directory = Bytes::default()
        .u32s(&[0x0001_0000])
        .u16s(&[tables.len() as u16, 0, 0, 0]);
    let mut body = Vec::new();
    let start = 12 + 16 * tables.len();
    for (tag, mut data) in tables {
        let length = data.len() as u32;
        data.resize(data.len().next_multiple_of(4), 0);
        directory = directory
            .raw(tag)
            .u32s(&[0, (start + body.len()) as u32, length]);
        body.extend(data);
    }
    FontHandle::new(FontId(id), directory.raw(&body).0)
}

/// `WHOLE` is a red left half and a right half in the color of the text;
/// `GRADIENT` runs from red to blue.
pub(crate) fn layered_font() -> FontHandle {
    let (base_glyphs, layers) = (34, 40);
    let glyph_list = layers + 8;
    let paint = 4 + 6;
    let gradient = paint + 6;
    let colr = Bytes::default()
        .u16s(&[1, 1])
        .u32s(&[base_glyphs, layers])
        .u16s(&[2])
        .u32s(&[glyph_list, 0, 0, 0, 0])
        .u16s(&[WHOLE, 0, 2])
        .u16s(&[LEFT, 0, RIGHT, FOREGROUND])
        // The version 1 glyph list, whose offsets start here.
        .u32s(&[1])
        .u16s(&[GRADIENT])
        .u32s(&[paint])
        // PaintGlyph, then PaintLinearGradient, then its color line.
        .raw(&[10, 0, 0, 6])
        .u16s(&[WHOLE])
        .raw(&[4, 0, 0, 16])
        .u16s(&[0, 0, 1000, 0, 0, 1000])
        .raw(&[0])
        .u16s(&[2, 0, 0, 0x4000, 0x4000, 1, 0x4000]);
    assert_eq!(gradient, 16);
    let cpal = Bytes::default()
        .u16s(&[0, 2, 1, 2])
        .u32s(&[14])
        .u16s(&[0])
        // Blue, green, red, alpha.
        .raw(&[0, 0, 200, 255, 200, 0, 0, 255]);
    font(1, vec![(b"COLR", colr.0), (b"CPAL", cpal.0)])
}

/// `WHOLE` is a bitmap for four pixels per em: red and green above blue and
/// nothing.
fn bitmap_font() -> FontHandle {
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4, 8, 6,
        0, 0, 0, 169, 241, 158, 126, 0, 0, 0, 35, 73, 68, 65, 84, 120, 218, 99, 60, 193, 192, 240,
        159, 129, 129, 129, 193, 226, 4, 3, 3, 3, 3, 3, 3, 19, 3, 38, 56, 241, 31, 130, 113, 168,
        0, 0, 20, 135, 6, 91, 41, 216, 65, 65, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let offsets = 4 + 4 * 7;
    let end = offsets + 8 + PNG.len() as u32;
    let strike = Bytes::default()
        .u16s(&[4, 72])
        .u32s(&[offsets, offsets, end, end, end, end, end])
        .u16s(&[0, 0])
        .raw(b"png ")
        .raw(PNG);
    let sbix = Bytes::default().u16s(&[1, 1]).u32s(&[1, 12]).raw(&strike.0);
    font(2, vec![(b"sbix", sbix.0)])
}

fn run(font: &FontHandle, size: f32, origin: Offset, glyphs: &[u16]) -> Arc<GlyphRun> {
    Arc::new(GlyphRun {
        font: font.clone(),
        font_size: size,
        origin,
        glyphs: glyphs
            .iter()
            .enumerate()
            .map(|(index, &id)| GlyphPosition {
                id,
                cluster: index as u32,
                offset: Offset::new(index as f32 * size, 0.),
                advance: size,
            })
            .collect(),
    })
}

struct Picture(Vec<u8>);

impl Picture {
    fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let index = ((y * SIDE + x) * 4) as usize;
        self.0[index..index + 3].try_into().unwrap()
    }

    #[track_caller]
    fn assert_near(&self, x: u32, y: u32, expected: [u8; 3]) {
        let actual = self.at(x, y);
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(actual, expected)| actual.abs_diff(expected) <= 2),
            "pixel {x},{y} is {actual:?}, not {expected:?}"
        );
    }
}

/// Draws `commands` on white.
fn draw(gpu: &mut WgpuRenderer, commands: Vec<PaintCommand>) -> Picture {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(Offset::ZERO, Size::new(SIDE as f32, SIDE as f32)),
        color: Color::WHITE,
    });
    for command in commands {
        list.push(command);
    }
    gpu.request_capture();
    assert!(matches!(
        gpu.render(&list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    Picture(gpu.take_capture().unwrap().unwrap().rgba8)
}

fn text(run: Arc<GlyphRun>, color: Color) -> Vec<PaintCommand> {
    vec![PaintCommand::GlyphRun { run, color }]
}

#[test]
fn a_font_knows_whether_it_has_color_glyphs() {
    assert!(layered_font().has_color_glyphs());
    assert!(bitmap_font().has_color_glyphs());
    assert!(!font(3, Vec::new()).has_color_glyphs());
    assert!(!FontHandle::new(FontId(4), b"not a font".to_vec()).has_color_glyphs());
    assert!(!FontHandle::new(FontId(5), Vec::new()).has_color_glyphs());
}

#[test]
fn layers_keep_their_palette_and_only_ask_for_the_text_color() {
    let Some(mut gpu) = renderer() else { return };
    let font = layered_font();
    let glyphs = run(&font, 40., Offset::new(10., 60.), &[WHOLE, PLAIN]);
    for color in [Color::rgba(0, 120, 0, 255), Color::rgba(10, 20, 220, 255)] {
        let own = [color.red, color.green, color.blue];
        let picture = draw(&mut gpu, text(glyphs.clone(), color));
        picture.assert_near(12, 40, [200, 0, 0]);
        picture.assert_near(28, 40, [200, 0, 0]);
        picture.assert_near(32, 40, own);
        picture.assert_near(48, 40, own);
        // The glyph next to it has no colour version.
        picture.assert_near(70, 40, own);
        for (x, y) in [(8, 40), (92, 40), (30, 18), (30, 62)] {
            picture.assert_near(x, y, [255; 3]);
        }
    }
    // The opacity of the text fades every layer.
    let picture = draw(&mut gpu, text(glyphs, Color::rgba(0, 0, 0, 128)));
    picture.assert_near(20, 40, [227, 127, 127]);
    picture.assert_near(40, 40, [127; 3]);
}

#[test]
fn a_gradient_glyph_blends_along_its_color_line() {
    let Some(mut gpu) = renderer() else { return };
    let glyphs = run(&layered_font(), 100., Offset::new(10., 110.), &[GRADIENT]);
    let picture = draw(&mut gpu, text(glyphs, Color::BLACK));
    for x in [10_u32, 35, 60, 85, 109] {
        let blue = ((x as f32 - 9.5) * 2.).round() as u8;
        picture.assert_near(x, 60, [200 - blue, 0, blue]);
    }
}

#[test]
fn a_bitmap_glyph_stands_on_the_baseline() {
    let Some(mut gpu) = renderer() else { return };
    let glyphs = run(&bitmap_font(), 80., Offset::new(20., 100.), &[WHOLE]);
    let picture = draw(&mut gpu, text(glyphs, Color::BLACK));
    picture.assert_near(35, 35, [200, 0, 0]);
    picture.assert_near(85, 35, [0, 200, 0]);
    picture.assert_near(35, 85, [0, 0, 200]);
    picture.assert_near(85, 85, [255; 3]);
    picture.assert_near(35, 115, [255; 3]);
}

#[test]
fn a_color_glyph_keeps_its_subpixel_position() {
    let Some(mut gpu) = renderer() else { return };
    let glyphs = run(&layered_font(), 40., Offset::new(10.5, 60.), &[WHOLE]);
    let picture = draw(&mut gpu, text(glyphs, Color::BLACK));
    // Half of the first pixel is red.
    picture.assert_near(10, 40, [227, 127, 127]);
    picture.assert_near(11, 40, [200, 0, 0]);
}

#[test]
fn an_unchanged_color_glyph_uploads_once() {
    let Some(mut gpu) = renderer() else { return };
    let glyphs = run(&layered_font(), 40., Offset::new(10., 60.), &[WHOLE]);
    let first = draw(&mut gpu, text(glyphs.clone(), Color::BLACK));
    let uploaded = gpu.counters().texture_upload_bytes;
    assert!(uploaded > 0);
    // Moved by whole pixels, it is the same bitmap elsewhere.
    let moved = draw(
        &mut gpu,
        text(
            run(&layered_font(), 40., Offset::new(30., 80.), &[WHOLE]),
            Color::BLACK,
        ),
    );
    assert_eq!(gpu.counters().texture_upload_bytes, uploaded);
    assert_eq!(first.at(12, 40), moved.at(32, 60));
}

#[test]
fn erasing_with_a_color_glyph_erases_its_shape() {
    let Some(mut gpu) = renderer() else { return };
    let run = run(&layered_font(), 40., Offset::new(10., 60.), &[WHOLE]);
    let picture = draw(&mut gpu, vec![PaintCommand::ClearGlyphRun { run }]);
    assert_eq!(picture.at(20, 40), [0; 3]);
    assert_eq!(picture.at(60, 40), [255; 3]);
}

// A deterministic outline fixture that fills the newest page while an
// earlier page still has ample rows. All masks use the renderer's real
// rasterizer, uploads, R8 texture atlas and generation-checked bindings.
#[test]
fn fragmented_monochrome_atlas_reuse_and_trim_preserve_pixels() {
    let Some(mut gpu) = renderer() else { return };
    let mut fresh = renderer().unwrap();
    fresh.set_glyph_page_budget(1);
    gpu.set_glyph_page_budget(4);
    let face = font_with_boxes(
        710,
        [
            None,
            Some([0, 0, 900, 250]),
            Some([0, 0, 200, 900]),
            Some([0, 0, 800, 130]),
            Some([0, 0, 30, 18]),
            Some([0, 0, 520, 520]),
        ],
        vec![],
    );
    let usage = |renderer: &WgpuRenderer| {
        renderer
            .shared_context()
            .shared_memory_usage()
            .into_iter()
            .find(|e| e.name == "Glyph atlas pages")
            .map_or(0, |e| e.bytes)
    };
    let draw_one = |renderer: &mut WgpuRenderer, id: u16, size: f32| {
        draw(
            renderer,
            text(
                run(&face, size, Offset::new(30.25, 102.5), &[id]),
                Color::rgba(12, 25, 80, 187),
            ),
        )
        .0
    };
    let cases = [
        (1, 1000.),
        (2, 1000.),
        (2, 999.),
        (2, 998.),
        (2, 997.),
        (2, 996.),
        (3, 1000.),
        (4, 1000.),
        (5, 1000.),
    ];
    let mut expected = Vec::new();
    for (id, size) in cases {
        // Recreate the cold reference atlas for this glyph, independent of
        // packing placement. Reuse the device and pipeline for the probe.
        fresh.set_glyph_page_budget(0);
        fresh.set_glyph_page_budget(1);
        let a = draw_one(&mut fresh, id, size);
        let b = draw_one(&mut gpu, id, size);
        assert!(a.as_chunks::<4>().0.iter().any(|p| p[0] < 240));
        assert!(a == b, "glyph {id} size {size} differs on warm atlas");
        if id == 3 {
            let bytes = usage(&gpu);
            eprintln!("fragmented actual atlas bytes after medium={bytes}");
            assert_eq!(bytes, 2 * 1024 * 1024);
        }
        expected.push(a);
    }
    let before = usage(&gpu);
    assert_eq!(before, 3 * 1024 * 1024);
    // All old page generations are retired then rerasterized, including an
    // oversize mask and the first-page glyphs, as the next frame needs them.
    gpu.set_glyph_page_budget(0);
    assert_eq!(usage(&gpu), 0);
    gpu.set_glyph_page_budget(4);
    for ((id, size), a) in cases.into_iter().zip(expected) {
        assert!(
            draw_one(&mut gpu, id, size) == a,
            "glyph {id} size {size} differs after trim"
        );
    }
    assert_eq!(usage(&gpu), before);
    eprintln!(
        "fragmented actual atlas total bytes={before}, after rewarm={}",
        usage(&gpu)
    );
}

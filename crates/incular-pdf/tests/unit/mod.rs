//! What the CPU rasterizer draws, pixel by pixel.

use crate::font::Fonts;
use crate::picture::{Drawing, Slots, draw};
use crate::scope::expand;
use incular_assets::{FontHandle, FontId};
use incular_core::{Color, Offset, Rect, Size, Transform, time::Instant};
use incular_rendering::{
    BlendMode, Canvas, CanvasLayerPaint, DisplayList, DropShadowEffect, GaussianBlur, LayerId,
    LayerTree, Paint, VertexMode, Vertices,
};

const SIZE: u32 = 40;
const RED: Color = Color::rgba(255, 0, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn pixels(list: &DisplayList, paper: Option<Color>) -> impl Fn(u32, u32) -> [u8; 4] {
    let slots = Slots {
        table: list.slot_table(),
        now: Instant::now(),
    };
    let drawing = Drawing {
        commands: expand(list).into(),
        transform: Transform::IDENTITY,
        seen: None,
        reach: None,
        slots,
    };
    let pixmap = draw(&[drawing], (SIZE, SIZE), paper).expect("the size is valid");
    move |x, y| {
        let pixel = pixmap.pixel(x, y).expect("inside the picture");
        [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
    }
}

fn canvas(record: impl FnOnce(&mut Canvas)) -> DisplayList {
    let mut canvas = Canvas::default();
    record(&mut canvas);
    canvas.finish()
}

/// A scene of one layer around `content`.
fn layered(create: impl FnOnce(&mut LayerTree) -> LayerId, content: DisplayList) -> DisplayList {
    let mut tree = LayerTree::new();
    let root = create(&mut tree);
    let bounds = rect(10., 10., 20., 20.);
    let picture = tree.create_picture(content, bounds);
    tree.set_children(root, [picture]);
    tree.set_root(root);
    tree.flatten()
}

fn square() -> DisplayList {
    canvas(|canvas| canvas.rect(rect(10., 10., 20., 20.), RED))
}

#[test]
fn erased_parts_show_the_paper() {
    let list = canvas(|canvas| {
        canvas.rect(rect(0., 0., 40., 40.), BLUE);
        canvas.draw_rect(
            rect(10., 10., 20., 20.),
            &Paint::new().blend_mode(BlendMode::Clear),
        );
    });
    let on_paper = pixels(&list, Some(Color::WHITE));
    assert_eq!(on_paper(20, 20), [255; 4]);
    assert_eq!(on_paper(2, 2), [0, 0, 255, 255]);
    assert_eq!(pixels(&list, None)(20, 20), [0; 4]);
}

#[test]
fn a_blur_spreads_evenly_and_a_shadow_falls_behind() {
    let blur = layered(|tree| tree.create_blur(GaussianBlur::uniform(2.)), square());
    let at = pixels(&blur, None);
    assert_eq!(at(20, 20), [255, 0, 0, 255]);
    assert_eq!(at(9, 20), at(30, 20));
    assert!((100..156).contains(&u32::from(at(10, 20)[3]).midpoint(u32::from(at(9, 20)[3]))));

    let shadow = layered(
        |tree| {
            let offset = Offset::new(6., 0.);
            tree.create_drop_shadow(DropShadowEffect::new(offset, 0., Color::BLACK))
        },
        square(),
    );
    let at = pixels(&shadow, None);
    assert_eq!(at(20, 20), [255, 0, 0, 255]);
    assert_eq!(at(33, 20), [0, 0, 0, 255]);
    assert_eq!(at(5, 20), [0; 4]);
}

#[test]
fn a_backdrop_filter_changes_what_is_below_it() {
    let stage = layered(
        |tree| tree.create_backdrop_filter(GaussianBlur::uniform(3.), BlendMode::SrcOver, true),
        canvas(|_| {}),
    );
    let mut list = canvas(|canvas| {
        canvas.rect(rect(0., 0., 40., 40.), Color::WHITE);
        canvas.rect(rect(0., 0., 20., 40.), RED);
    });
    list.extend_from(&stage);
    let at = pixels(&list, None);
    let [_, green, _, alpha] = at(21, 20);
    assert_eq!(alpha, 255);
    assert!((100..200).contains(&green), "the edge is soft: {green}");
}

#[test]
fn groups_fade_and_clip_as_one() {
    let list = canvas(|canvas| {
        canvas.save_clip(rect(0., 0., 20., 40.));
        canvas.save_layer(
            None,
            CanvasLayerPaint {
                opacity: 0.5,
                ..CanvasLayerPaint::default()
            },
        );
        canvas.rect(rect(0., 0., 40., 40.), BLUE);
        canvas.rect(rect(0., 0., 40., 40.), RED);
        canvas.restore();
        canvas.restore();
    });
    let at = pixels(&list, None);
    let [red, _, blue, alpha] = at(10, 10);
    assert_eq!(blue, 0, "red hides blue before the group fades");
    assert!(red.abs_diff(128) <= 1 && alpha.abs_diff(128) <= 1);
    assert_eq!(at(30, 10), [0; 4]);
}

#[test]
fn a_mesh_mixes_the_colors_of_its_corners() {
    let corners = [
        Offset::new(0., 0.),
        Offset::new(40., 0.),
        Offset::new(0., 40.),
    ];
    let mesh = Vertices::new(VertexMode::Triangles, &corners, None)
        .and_then(|mesh| mesh.with_colors(&[RED, BLUE, RED]))
        .expect("the mesh is valid");
    let list = canvas(|canvas| {
        canvas
            .draw_colored_vertices(&mesh, 1.)
            .expect("the mesh has colors");
    });
    let at = pixels(&list, None);
    let [red, _, blue, alpha] = at(19, 2);
    assert_eq!(alpha, 255);
    assert!(red.abs_diff(128) < 12 && blue.abs_diff(128) < 12);
    assert_eq!(at(39, 39), [0; 4]);
}

/// Inter with other marks for what its maker allows.
fn inter(marks: u16) -> FontHandle {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../incular-assets/fonts/Inter-Regular.ttf"
    );
    let mut bytes = std::fs::read(path).expect("the font is there");
    let entry = bytes
        .windows(4)
        .position(|tag| tag == b"OS/2")
        .expect("the font has the table");
    let offset = bytes[entry + 8..entry + 12]
        .iter()
        .fold(0, |offset, byte| offset << 8 | usize::from(*byte));
    bytes[offset + 8..offset + 10].copy_from_slice(&marks.to_be_bytes());
    FontHandle::new(FontId(u64::from(marks) + 1), bytes)
}

#[test]
fn a_font_is_embedded_only_if_its_maker_allows_it() {
    let is_embedded = |marks| {
        let font = Fonts::default().get(&inter(marks)).expect("a valid font");
        assert!(font.ascent > 0.5 && font.descent > 0.1);
        font.font.is_some()
    };
    assert!(is_embedded(0) && is_embedded(0x4) && is_embedded(0x8));
    assert!(is_embedded(0x2 | 0x8), "the milder mark counts");
    assert!(!is_embedded(0x2) && !is_embedded(0x200));
}

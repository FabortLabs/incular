#![cfg(all(not(incular_d3d11), any(target_os = "linux", target_os = "windows")))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{BlendMode, DisplayList, LayerTree, PaintCommand, Shadow};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, ColoredBox, Directionality, GlyphIcon, IconData, IconTheme, RepaintBoundary, SizedBox,
    Stack, Widget,
    internal::{Blend, WidgetTree},
};

const BACKGROUND: Color = Color::rgba(33, 165, 153, 255);

#[test]
fn direct_glyph_clear_matches_destination_out_and_glyph_coverage_on_wgpu() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for glyph clear: {error}");
            return;
        }
        Err(error) => panic!("required wgpu renderer unavailable: {error}"),
    };

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Sample {
        Mask,
        Isolated,
        Icon,
        IconWithShadow,
    }

    let sample = |renderer: &mut WgpuRenderer, kind| {
        let mut tree = WidgetTree::new();
        let glyph = GlyphIcon::new(IconData::new(0x48))
            .size(48.)
            .color(Color::WHITE);
        let child = match kind {
            Sample::Mask => Widget::from(Center::new(glyph)),
            Sample::Isolated => Stack::new([
                Widget::from(ColoredBox::new(BACKGROUND, SizedBox::expand())),
                Widget::from(Blend::new(BlendMode::DstOut, Center::new(glyph))),
            ])
            .into(),
            Sample::Icon | Sample::IconWithShadow => {
                let mut glyph = glyph.blend_mode(BlendMode::Clear).unwrap();
                if kind == Sample::IconWithShadow {
                    glyph = glyph.shadows(vec![Shadow::new(Color::BLACK, Offset::new(7., 6.), 5.)]);
                }
                Stack::new([
                    Widget::from(ColoredBox::new(BACKGROUND, SizedBox::expand())),
                    Widget::from(Center::new(IconTheme::new(glyph).opacity(0.5))),
                ])
                .into()
            }
        };
        let boundary = tree
            .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, child)).into())
            .unwrap();
        tree.layout(Constraints::tight(Size::new(80., 80.)))
            .unwrap();
        let commands = tree.paint();
        let record = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&record).unwrap();
        assert_eq!((frame.width, frame.height), (80, 80));
        (frame.rgba8, commands)
    };
    let (cover, normal) = sample(&mut renderer, Sample::Mask);
    let (isolated_clear, _) = sample(&mut renderer, Sample::Isolated);
    let (actual_icon_clear, _) = sample(&mut renderer, Sample::Icon);
    let (shadowed, _) = sample(&mut renderer, Sample::IconWithShadow);
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(80., 80.));
    let mut direct = DisplayList::new();
    direct.push(PaintCommand::Rect {
        rect: bounds,
        color: BACKGROUND,
    });
    for command in normal.expanded().commands() {
        if let PaintCommand::GlyphRun { run, .. } = command {
            direct.push(PaintCommand::ClearGlyphRun { run: run.clone() });
        } else {
            direct.push(command.clone());
        }
    }
    let mut layers = LayerTree::new();
    let root = layers.create_transform(Transform::IDENTITY);
    let picture = layers.create_picture(direct, bounds);
    layers.set_root(root);
    layers.set_children(root, vec![picture]);
    let record = layers
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&record).unwrap();
    assert_eq!((frame.width, frame.height), (80, 80));
    let clear = frame.rgba8;
    assert_eq!(clear, isolated_clear);
    assert_eq!(clear, actual_icon_clear);
    let mask: Vec<_> = cover.as_chunks::<4>().0.iter().map(|px| px[3]).collect();
    assert!(mask.iter().filter(|&&a| a == 255).count() > 50);
    assert!(mask.iter().filter(|&&a| a > 0 && a < 255).count() > 10);
    assert!(mask.iter().filter(|&&a| a == 0).count() > 1000);
    let mut shadow_pixels = 0;
    for (index, ((&coverage, pixel), shadow)) in mask
        .iter()
        .zip(clear.as_chunks::<4>().0.iter())
        .zip(shadowed.as_chunks::<4>().0.iter())
        .enumerate()
    {
        assert!(
            shadow[3].abs_diff(255 - coverage) <= 1,
            "shadowed pixel {index}: {shadow:?}, coverage {coverage}"
        );
        if coverage == 0 && shadow[1] < BACKGROUND.green {
            shadow_pixels += 1;
        }
        assert!(
            pixel[3].abs_diff(255 - coverage) <= 1,
            "pixel {index}: {pixel:?}, coverage {coverage}"
        );
        if coverage == 0 {
            assert_eq!(
                *pixel,
                [BACKGROUND.red, BACKGROUND.green, BACKGROUND.blue, 255],
                "pixel {index}"
            );
        }
    }
    assert!(
        shadow_pixels > 50,
        "expected a blurred shadow outside the cleared glyph"
    );
}

//! What a `Canvas` records for a shape whose paint has a blend mode.
use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{
    BlendMode, Canvas, CanvasLayerPaint, ColorFilter, DisplayList, FillRule, GradientStops,
    LinearGradient, Paint, PaintCommand, Path, PathCoverageBlend, PointMode, RRect,
};

/// Modes a path draws with by itself.
const DIRECT: [(BlendMode, PathCoverageBlend); 13] = [
    (BlendMode::Src, PathCoverageBlend::Source),
    (BlendMode::DstOver, PathCoverageBlend::DestinationOver),
    (BlendMode::SrcIn, PathCoverageBlend::SourceIn),
    (BlendMode::DstIn, PathCoverageBlend::DestinationIn),
    (BlendMode::SrcOut, PathCoverageBlend::SourceOut),
    (BlendMode::DstOut, PathCoverageBlend::DestinationOut),
    (BlendMode::SrcAtop, PathCoverageBlend::SourceAtop),
    (BlendMode::DstAtop, PathCoverageBlend::DestinationAtop),
    (BlendMode::Xor, PathCoverageBlend::Xor),
    (BlendMode::Plus, PathCoverageBlend::Plus),
    (BlendMode::Screen, PathCoverageBlend::Screen),
    (BlendMode::Modulate, PathCoverageBlend::Modulate),
    (BlendMode::Clear, PathCoverageBlend::Clear),
];

/// Modes that compute with the destination color.
const LAYERED: [BlendMode; 14] = [
    BlendMode::Multiply,
    BlendMode::Overlay,
    BlendMode::Darken,
    BlendMode::Lighten,
    BlendMode::ColorDodge,
    BlendMode::ColorBurn,
    BlendMode::HardLight,
    BlendMode::SoftLight,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::Hue,
    BlendMode::Saturation,
    BlendMode::Color,
    BlendMode::Luminosity,
];

type Draw = fn(&mut Canvas, &Paint);

fn rect() -> Rect {
    Rect::from_origin_size(Offset::new(2., 3.), Size::new(12., 8.))
}

/// Every draw that takes a [`Paint`] and draws one shape.
const SHAPES: [(&str, Draw); 9] = [
    ("rect", |canvas, paint| canvas.draw_rect(rect(), paint)),
    ("rrect", |canvas, paint| {
        canvas.draw_rrect(RRect::uniform(rect(), 2.), paint);
    }),
    ("drrect", |canvas, paint| {
        let hole = Rect::from_origin_size(Offset::new(5., 5.), Size::new(4., 3.));
        canvas.draw_drrect(RRect::uniform(rect(), 2.), RRect::uniform(hole, 1.), paint);
    }),
    ("oval", |canvas, paint| canvas.draw_oval(rect(), paint)),
    ("circle", |canvas, paint| {
        canvas.draw_circle(Offset::new(9., 9.), 4., paint);
    }),
    ("arc", |canvas, paint| {
        canvas.draw_arc(rect(), 0., 2., true, paint);
    }),
    ("path", |canvas, paint| {
        let mut path = Path::builder();
        path.add_oval(rect());
        canvas.draw_path(Arc::new(path.build()), paint, FillRule::NonZero);
    }),
    ("line", |canvas, paint| {
        canvas.draw_line(Offset::ZERO, Offset::new(9., 4.), paint);
    }),
    ("point", |canvas, paint| {
        canvas.draw_points(PointMode::Points, &[Offset::new(4., 4.)], paint);
    }),
];

fn record(draw: Draw, paint: &Paint) -> DisplayList {
    let mut canvas = Canvas::default();
    draw(&mut canvas, paint);
    canvas.try_finish().expect("a shape leaves no save open")
}

#[test]
fn a_shape_with_a_direct_mode_records_one_blended_path() {
    for (mode, expected) in DIRECT {
        for (name, draw) in SHAPES {
            let list = record(draw, &Paint::new().blend_mode(mode));
            assert!(
                matches!(
                    list.commands(),
                    [PaintCommand::FilteredPath { blend, .. }] if *blend == expected
                ),
                "{mode:?} {name}: {:?}",
                list.commands()
            );
        }
    }
}

#[test]
fn a_shape_with_an_artistic_mode_records_a_layer_of_its_own() {
    for mode in LAYERED {
        let layer = CanvasLayerPaint {
            blend_mode: mode,
            ..CanvasLayerPaint::default()
        };
        for (name, draw) in SHAPES {
            for anti_alias in [true, false] {
                let list = record(draw, &Paint::new().blend_mode(mode).anti_alias(anti_alias));
                let [
                    PaintCommand::PushCanvasLayer {
                        bounds: None,
                        paint,
                    },
                    shape,
                    PaintCommand::PopEffect,
                ] = list.commands()
                else {
                    panic!("{mode:?} {name}: {:?}", list.commands());
                };
                assert_eq!(**paint, layer);
                assert!(
                    match shape {
                        PaintCommand::FillPath { .. } | PaintCommand::StrokePath { .. } =>
                            anti_alias,
                        PaintCommand::HardEdgePath { .. } => !anti_alias,
                        _ => false,
                    },
                    "{mode:?} {name} is source-over inside its layer: {shape:?}"
                );
                assert!(list.may_read_destination());
            }
        }
    }
}

#[test]
fn a_layered_gradient_keeps_its_color_filter_on_the_path() {
    let gradient = LinearGradient::new(
        Offset::ZERO,
        Offset::new(12., 0.),
        GradientStops::even(&[Color::BLACK, Color::WHITE]),
    );
    let paint = Paint::new()
        .shader(gradient)
        .color_filter(Some(ColorFilter::invert(1.)))
        .blend_mode(BlendMode::Multiply);
    let list = record(|canvas, paint| canvas.draw_rect(rect(), paint), &paint);
    assert!(matches!(
        list.commands(),
        [
            PaintCommand::PushCanvasLayer { paint, .. },
            PaintCommand::FilteredPath {
                filter,
                blend: PathCoverageBlend::SourceOver,
                ..
            },
            PaintCommand::PopEffect,
        ] if paint.color_filter.is_none() && **filter == ColorFilter::invert(1.)
    ));
}

/// Points that overlap blend with each other, as in Flutter.
#[test]
fn each_point_is_blended_on_its_own() {
    let points = [
        Offset::new(4., 4.),
        Offset::new(6., 4.),
        Offset::new(8., 4.),
    ];
    let mut canvas = Canvas::default();
    let paint = Paint::new().blend_mode(BlendMode::Multiply);
    canvas.draw_points(PointMode::Points, &points, &paint);
    let list = canvas.finish();
    let layers: Vec<_> = list
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushCanvasLayer { paint, .. } => Some(paint),
            _ => None,
        })
        .collect();
    assert_eq!(layers.len(), points.len());
    assert!(layers.iter().all(|paint| Arc::ptr_eq(paint, layers[0])));
}

#[test]
fn source_over_and_destination_record_as_before() {
    let list = record(SHAPES[0].1, &Paint::new());
    assert!(matches!(list.commands(), [PaintCommand::CanvasRect { .. }]));
    for (name, draw) in SHAPES {
        let list = record(draw, &Paint::new());
        assert_eq!(list.len(), 1, "{name}");
        assert!(!list.may_read_destination());
        let nothing = record(draw, &Paint::new().blend_mode(BlendMode::Dst));
        assert!(nothing.is_empty(), "{name}");
    }
}

#[test]
fn a_source_over_layer_does_not_read_the_destination() {
    let mut canvas = Canvas::default();
    canvas.save_opacity_layer(None, 0.5);
    canvas.draw_rect(rect(), &Paint::new());
    canvas.restore();
    assert!(!canvas.finish().may_read_destination());
}

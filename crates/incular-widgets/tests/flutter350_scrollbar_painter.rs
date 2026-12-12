use std::{cell::Cell, rc::Rc};

use incular_animation::{AlwaysStoppedAnimation, DoubleAnimation};
use incular_config::{AxisDirection, EdgeInsets, TextDirection};
use incular_core::{Color, Size, ValueNotifier};
use incular_rendering::{CornerRadii, DisplayList, PaintCommand};
use incular_scroll::ScrollMetrics;
use incular_widgets::{
    CircleBorder, Radius, RawScrollbarOrientation as Orientation, ScrollbarPaintError,
    ScrollbarPainter, ScrollbarPainterStyle,
};

fn metrics(max: f32) -> ScrollMetrics {
    ScrollMetrics {
        max_scroll_extent: max,
        viewport_dimension: 80.,
        ..Default::default()
    }
}

fn visible() -> DoubleAnimation {
    DoubleAnimation::new(AlwaysStoppedAnimation(1.))
}

#[test]
fn standalone_painter_checks_direction_and_axis_before_emitting_commands() {
    let size = Size::new(60., 80.);
    let mut list = DisplayList::default();
    let mut missing = ScrollbarPainter::new(Color::BLACK, visible());
    assert!(missing.paint(&mut list, size).is_ok());
    missing.update(metrics(0.), AxisDirection::Down);
    assert!(missing.paint(&mut list, size).is_ok());
    missing.update(metrics(f32::INFINITY), AxisDirection::Down);
    assert!(missing.paint(&mut list, size).is_ok());
    missing.update(metrics(100_000.), AxisDirection::Down);
    let error = missing.paint(&mut list, size).unwrap_err();
    assert_eq!(error, ScrollbarPaintError::MissingTextDirection);
    assert_eq!(
        error.to_string(),
        "A TextDirection must be provided before a Scrollbar can be painted."
    );

    let mut wrong =
        ScrollbarPainter::new(Color::BLACK, visible()).with_style(ScrollbarPainterStyle {
            text_direction: Some(TextDirection::Ltr),
            orientation: Orientation::Left,
            ..Default::default()
        });
    wrong.update(metrics(100.), AxisDirection::Right);
    let error = wrong.paint(&mut list, size).unwrap_err();
    assert_eq!(
        error.to_string(),
        "The given ScrollbarOrientation: ScrollbarOrientation.left is incompatible with the current AxisDirection: AxisDirection.right."
    );
    assert!(list.commands().is_empty());

    wrong.update(metrics(100.), AxisDirection::Down);
    wrong.paint(&mut list, size).unwrap();
    let [PaintCommand::Rect { rect, color }] = list.commands() else {
        panic!("expected only a thumb")
    };
    assert_eq!(
        (rect.origin.x, rect.origin.y, rect.size.width),
        (0., 0., 6.)
    );
    assert_eq!(*color, Color::BLACK);
}

#[test]
fn should_repaint_tracks_effective_inputs_and_animation_identity_but_not_metrics() {
    let fade = visible();
    let base = ScrollbarPainterStyle {
        text_direction: Some(TextDirection::Ltr),
        orientation: Orientation::Top,
        ..Default::default()
    };
    let make = |style| ScrollbarPainter::new(Color::BLACK, fade.clone()).with_style(style);
    let one = make(base);
    assert!(!one.should_repaint(&make(base)));
    for next in [
        ScrollbarPainterStyle {
            track_color: Color::WHITE,
            ..base
        },
        ScrollbarPainterStyle {
            track_border_color: Color::WHITE,
            ..base
        },
        ScrollbarPainterStyle {
            text_direction: Some(TextDirection::Rtl),
            ..base
        },
        ScrollbarPainterStyle {
            thickness: 7.,
            ..base
        },
        ScrollbarPainterStyle {
            padding: EdgeInsets::all(1.).into(),
            ..base
        },
        ScrollbarPainterStyle {
            main_axis_margin: 1.,
            ..base
        },
        ScrollbarPainterStyle {
            cross_axis_margin: 1.,
            ..base
        },
        ScrollbarPainterStyle {
            radius: Some(Radius::circular(1.)),
            ..base
        },
        ScrollbarPainterStyle {
            track_radius: Some(Radius::circular(1.)),
            ..base
        },
        ScrollbarPainterStyle {
            min_length: 19.,
            ..base
        },
        ScrollbarPainterStyle {
            min_overscroll_length: Some(1.),
            ..base
        },
        ScrollbarPainterStyle {
            orientation: Orientation::Bottom,
            ..base
        },
        ScrollbarPainterStyle {
            ignore_pointer: true,
            ..base
        },
    ] {
        assert!(one.should_repaint(&make(next)), "{next:?}");
    }
    assert!(one.should_repaint(&make(base).with_shape(CircleBorder::default())));
    assert!(
        one.should_repaint(&ScrollbarPainter::new(Color::WHITE, fade.clone()).with_style(base))
    );
    assert!(one.should_repaint(&ScrollbarPainter::new(Color::BLACK, visible()).with_style(base)));
    assert!(!one.should_repaint(&make(ScrollbarPainterStyle {
        min_overscroll_length: Some(18.),
        ..base
    })));
    let mut changed_metrics = make(base);
    changed_metrics.update(metrics(100.), AxisDirection::Left);
    assert!(!one.should_repaint(&changed_metrics));
}

#[test]
fn standalone_painter_emits_independent_track_thumb_and_exact_fade_without_extra_edges() {
    let opacity = ValueNotifier::new(1.);
    let mut painter = ScrollbarPainter::new(
        Color::rgba(0, 0, 255, 102),
        DoubleAnimation::from_value_listenable(opacity.clone()),
    )
    .with_style(ScrollbarPainterStyle {
        track_color: Color::rgba(255, 0, 0, 80),
        text_direction: Some(TextDirection::Ltr),
        radius: Some(Radius::circular(3.)),
        track_radius: Some(Radius::circular(2.)),
        ..Default::default()
    });
    let notifications = Rc::new(Cell::new(0));
    let observed = notifications.clone();
    let _listener = painter.add_listener(move || observed.set(observed.get() + 1));
    painter.update(metrics(0.), AxisDirection::Down);
    assert_eq!(notifications.get(), 0);
    painter.update(metrics(100.), AxisDirection::Down);
    painter.update(metrics(100.), AxisDirection::Down);
    assert_eq!(notifications.get(), 1);

    opacity.set_value(0.5);
    assert_eq!(notifications.get(), 2);
    let mut list = DisplayList::default();
    let size = Size::new(60., 80.);
    painter.paint(&mut list, size).unwrap();
    let [
        PaintCommand::RRect {
            rrect: track,
            brush: track_brush,
        },
        PaintCommand::RRect {
            rrect: thumb,
            brush: thumb_brush,
        },
    ] = list.commands()
    else {
        panic!("expected a rounded track and thumb with no extraneous border");
    };
    assert_eq!(track.radii, CornerRadii::uniform(2.));
    assert_eq!(thumb.radii, CornerRadii::uniform(3.));
    assert_eq!((track.rect.origin.x, track.rect.size.height), (54., 80.));
    assert_eq!(*track_brush, Color::rgba(255, 0, 0, 40).into());
    assert_eq!(*thumb_brush, Color::rgba(0, 0, 255, 51).into());
    opacity.set_value(0.);
    assert_eq!(notifications.get(), 3);
    list.clear();
    painter.paint(&mut list, size).unwrap();
    assert!(list.commands().is_empty());
    drop(painter);
    opacity.set_value(1.);
    assert_eq!(notifications.get(), 3);
}

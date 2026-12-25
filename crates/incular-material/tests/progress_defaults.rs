//! Flutter's Material 3 (year2023) progress indicators: a 36 px circular
//! indicator with a 4 px stroke, and a 4 px linear bar with square corners.

use std::time::{Duration, Instant};

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_material::{CircularProgressIndicator, LinearProgressIndicator};
use incular_rendering::{DisplayList, PaintCommand};
use incular_widgets::{Directionality, Widget, internal::WidgetTree};

fn paint(widget: Widget) -> DisplayList {
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, widget).into())
        .expect("mount");
    tree.layout(Constraints::loose(Size::new(400., 400.)))
        .expect("layout");
    tree.paint()
}

#[test]
fn circular_indicator() {
    let painted = paint(CircularProgressIndicator::new().value(0.5).into());
    let (bounds, width) = painted
        .expanded()
        .commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::StrokePath { path, stroke, .. } => Some((path.bounds()?, stroke.width)),
            _ => None,
        })
        .expect("track stroke");
    assert_eq!(width, 4.);
    // `strokeAlignCenter`: the stroke centers on the edge of the 36 px box.
    // Half the circle is 18 wide and 36 high.
    assert!((bounds.size.width - 18.).abs() < 0.1, "{bounds:?}");
    assert!((bounds.size.height - 36.).abs() < 0.1, "{bounds:?}");
    let strokes = painted
        .expanded()
        .commands()
        .iter()
        .filter(|command| matches!(command, PaintCommand::StrokePath { .. }))
        .count();
    assert_eq!(strokes, 1, "there is no track by default");
}

/// The horizontal extents of the bars a linear indicator paints.
fn lines(painted: &DisplayList) -> Vec<(f32, f32)> {
    painted
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::RRect { rrect, .. } => Some(rrect.rect),
            PaintCommand::Rect { rect, .. } => Some(*rect),
            _ => None,
        })
        .map(|rect| (rect.origin.x, rect.origin.x + rect.size.width))
        .collect()
}

#[test]
fn a_linear_indicator_fills_the_width_it_may_have() {
    let half = LinearProgressIndicator::new().value(0.5);
    assert_eq!(lines(&paint(half.clone().into())), [(0., 400.), (0., 200.)]);
    assert_eq!(
        lines(&paint(half.width(100.).into())),
        [(0., 100.), (0., 50.)]
    );
}

#[test]
fn an_indeterminate_linear_indicator_moves_by_repainting_only() {
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            LinearProgressIndicator::new().width(100.),
        )
        .into(),
    )
    .expect("mount");
    let constraints = Constraints::loose(Size::new(400., 400.));
    tree.layout(constraints).expect("layout");
    let start = Instant::now();
    assert!(tree.update_compositor(start).expect("start").1);
    assert_eq!(
        lines(&tree.paint()),
        [(0., 100.)],
        "only the track at first"
    );

    let before = tree.diagnostics();
    // Halfway through, the first line has nearly left and none has followed.
    tree.update_compositor(start + Duration::from_millis(900))
        .expect("tick");
    tree.layout(constraints).expect("layout");
    let halfway = lines(&tree.paint());
    assert_eq!(halfway.len(), 2, "{halfway:?}");
    let (left, right) = halfway[1];
    assert!(left > 50. && left < 100. && right == 100., "{halfway:?}");
    // Two lines are on their way when the second one has caught up.
    tree.update_compositor(start + Duration::from_millis(1050))
        .expect("tick");
    assert_eq!(lines(&tree.paint()).len(), 3);
    let after = tree.diagnostics();
    assert_eq!(after.rebuilds, before.rebuilds);
    assert_eq!(after.layouts, before.layouts);
}

#[test]
fn linear_indicator() {
    let painted = paint(LinearProgressIndicator::new().value(0.5).into());
    let heights: Vec<f32> = painted
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::RRect { rrect, .. } => {
                assert_eq!(rrect.radii.top_left, 0.);
                Some(rrect.rect.size.height)
            }
            PaintCommand::Rect { rect, .. } => Some(rect.size.height),
            _ => None,
        })
        .collect();
    assert!(!heights.is_empty());
    assert!(heights.iter().all(|height| *height == 4.), "{heights:?}");
}

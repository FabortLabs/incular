//! Controller startup and bounds in a live two-dimensional viewport.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Axis, Constraints, TargetPlatform, TextDirection};
use incular_core::{Size, time::Instant};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, ChildVicinity, Directionality, ScrollController, SizedBox, Text,
    TwoDimensionalChildDelegate, TwoDimensionalScrollView, TwoDimensionalScrollable, Widget,
};

#[test]
fn supplied_axis_controllers_keep_their_initial_pixels_and_settle_at_independent_bounds() {
    for platform in [
        TargetPlatform::Android,
        TargetPlatform::Fuchsia,
        TargetPlatform::Ios,
        TargetPlatform::Linux,
        TargetPlatform::MacOs,
        TargetPlatform::Windows,
    ] {
        check_positions(platform);
    }
}

fn check_positions(platform: TargetPlatform) {
    let horizontal = ScrollController::new().with_initial_scroll_offset(50.);
    let vertical = ScrollController::new().with_initial_scroll_offset(100.);
    let resolved = Rc::new(Cell::new(false));
    let labeled_cell = |index: ChildVicinity| {
        Widget::from(
            SizedBox::new()
                .width(200.)
                .height(200.)
                .child(Text::new(format!("C{}:R{}", index.x_index, index.y_index))),
        )
    };
    let delegate = TwoDimensionalChildDelegate::new(100, 100, {
        let horizontal = horizontal.clone();
        let vertical = vertical.clone();
        let resolved = resolved.clone();
        move |index| {
            let cell = labeled_cell(index);
            if index != ChildVicinity::new(0, 0) {
                return Some(cell);
            }
            let horizontal = horizontal.clone();
            let vertical = vertical.clone();
            let resolved = resolved.clone();
            Some(
                Builder::new(move |context| {
                    let scope = TwoDimensionalScrollable::of(context);
                    assert_eq!(scope.controller(Axis::Horizontal), horizontal);
                    assert_eq!(scope.controller(Axis::Vertical), vertical);
                    resolved.set(true);
                    cell.clone()
                })
                .into(),
            )
        }
    });
    let view = TwoDimensionalScrollView::with_controllers(
        delegate,
        horizontal.clone(),
        vertical.clone(),
        200.,
        200.,
    );
    let root = Directionality::new(TextDirection::Ltr, view);
    let root = Widget::environment_scope(platform, root.into());
    let mut runtime = Runtime::new(root).unwrap();
    let start = Instant::now();
    let mut frame = |at| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                start + Duration::from_millis(at),
            )
            .unwrap();
    };
    frame(0);
    assert!(resolved.get(), "{platform:?}");
    let positions = || (horizontal.offset(), vertical.offset());
    assert_eq!(positions(), (50., 100.), "{platform:?}");
    assert_eq!(
        (horizontal.max_offset(), vertical.max_offset()),
        (19200., 19400.)
    );

    assert!(horizontal.jump_to(horizontal.max_offset()));
    assert!(vertical.jump_to(vertical.max_offset()));
    frame(16);
    assert_eq!(positions(), (19200., 19400.), "{platform:?}");

    assert!(horizontal.jump_to(horizontal.max_offset() + 100.));
    assert!(vertical.jump_to(vertical.max_offset() + 100.));
    frame(32);
    assert_eq!(positions(), (19300., 19500.), "{platform:?}");
    frame(1032);
    assert_eq!(positions(), (19200., 19400.), "{platform:?}");
}

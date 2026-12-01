//! Mounted comparisons against widgets/orientation_builder_test.dart.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Column, DeviceOrientationBuilder, MediaQuery, MediaQueryData, Orientation,
    OrientationBuilder, SizedBox, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const PORTRAIT: Size = Size {
    width: 600.,
    height: 800.,
};
const SLIM: Size = Size {
    width: 100.,
    height: 200.,
};
const WIDE: Size = Size {
    width: 200.,
    height: 100.,
};

fn media(viewport: Size, child: impl Into<Widget>) -> Widget {
    MediaQuery::new(
        MediaQueryData {
            viewport,
            ..MediaQueryData::default()
        },
        child,
    )
    .into()
}

fn slot(size: Size, child: impl Into<Widget>) -> Widget {
    Center::new(
        SizedBox::new()
            .width(size.width)
            .height(size.height)
            .child(child),
    )
    .into()
}

fn frame(runtime: &mut Runtime) {
    runtime.run_frame(Constraints::tight(VIEW)).unwrap();
}

fn recorder(device: bool, log: Rc<RefCell<Vec<Orientation>>>) -> Widget {
    if device {
        DeviceOrientationBuilder::new(move |_, orientation| {
            log.borrow_mut().push(orientation);
            SizedBox::shrink()
        })
        .into()
    } else {
        OrientationBuilder::new(move |_, orientation| {
            log.borrow_mut().push(orientation);
            SizedBox::shrink()
        })
        .into()
    }
}

/// :10, :41, :129, :161. Identical geometry must yield opposite orientations.
#[test]
fn layout_and_media_orientations_follow_their_own_sources() {
    for (viewport, size, expected_layout, expected_device) in [
        (VIEW, SLIM, Orientation::Portrait, Orientation::Landscape),
        (
            PORTRAIT,
            WIDE,
            Orientation::Landscape,
            Orientation::Portrait,
        ),
    ] {
        for (device, expected) in [(false, expected_layout), (true, expected_device)] {
            let reads = Rc::new(RefCell::new(Vec::new()));
            let mut runtime =
                Runtime::new(media(viewport, slot(size, recorder(device, reads.clone())))).unwrap();
            frame(&mut runtime);
            assert_eq!(*reads.borrow(), [expected]);
        }
    }
}

/// :69. Resize a retained measured box without changing MediaQuery.
#[test]
fn constraints_rotation_updates_the_mounted_layout_builder() {
    let reads = Rc::new(RefCell::new(Vec::new()));
    let revision = Rc::new(Cell::new(0));
    let layout = Rc::new(Cell::new(SLIM));
    let child = recorder(false, reads.clone());
    let scene = Widget::stateful_builder(revision.clone(), {
        let layout = layout.clone();
        move |_| media(VIEW, slot(layout.get(), child.clone()))
    });
    let mut runtime = Runtime::new(scene).unwrap();
    frame(&mut runtime);
    layout.set(WIDE);
    revision.set(1);
    frame(&mut runtime);
    assert_eq!(
        *reads.borrow(),
        [Orientation::Portrait, Orientation::Landscape]
    );
}

/// :99, :111. Runtime fixture provides the media scope that Flutter's test
/// view inserts implicitly. Both actual render bounds are zero.
#[test]
fn both_builders_can_lay_out_at_zero_area() {
    for device in [false, true] {
        let reads = Rc::new(RefCell::new(Vec::new()));
        let builder = recorder(device, reads.clone()).with_key("orientation-builder");
        let mut runtime = Runtime::new(media(VIEW, slot(Size::ZERO, builder))).unwrap();
        frame(&mut runtime);
        let node = runtime
            .tree()
            .element_with_key(&"orientation-builder".into())
            .unwrap();
        assert_eq!(
            runtime.tree().element_bounds(node).unwrap().size,
            Size::ZERO
        );
        assert_eq!(
            *reads.borrow(),
            [if device {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            }]
        );
    }
}

/// :193 and a selective-invalidation control. Media changes in the same
/// orientation and text scale changes should not rebuild the existing child.
#[test]
fn a_retained_device_builder_rebuilds_only_for_media_orientation_changes() {
    let reads = Rc::new(RefCell::new(Vec::new()));
    let revision = Rc::new(Cell::new(0));
    let geometry = Rc::new(Cell::new((PORTRAIT, 1.)));
    let child = recorder(true, reads.clone());
    let scene = Widget::stateful_builder(revision.clone(), {
        let geometry = geometry.clone();
        move |_| {
            let (viewport, text_scale) = geometry.get();
            MediaQuery::new(
                MediaQueryData {
                    viewport,
                    text_scale,
                    ..MediaQueryData::default()
                },
                child.clone(),
            )
            .into()
        }
    });
    let mut runtime = Runtime::new(scene).unwrap();
    frame(&mut runtime);
    for (index, media) in [(Size::new(601., 800.), 1.), (PORTRAIT, 2.), (VIEW, 2.)]
        .into_iter()
        .enumerate()
    {
        geometry.set(media);
        revision.set(index as u64 + 1);
        frame(&mut runtime);
    }
    assert_eq!(
        *reads.borrow(),
        [Orientation::Portrait, Orientation::Landscape]
    );
}

/// :219. Both builders coexist under the same layout and inherited scope.
#[test]
fn siblings_use_layout_and_device_orientation_independently() {
    let layout = Rc::new(RefCell::new(Vec::new()));
    let device = Rc::new(RefCell::new(Vec::new()));
    // Flutter gives each flex child an equal 100 × 100 slot. Use 100 here
    // (a tie defaults to portrait), not an accidentally wider 100 × 99 slot.
    let rows = Column::new([
        Widget::from(SizedBox::square(100.).child(recorder(false, layout.clone()))),
        Widget::from(SizedBox::square(100.).child(recorder(true, device.clone()))),
    ]);
    let mut runtime = Runtime::new(media(VIEW, slot(SLIM, rows))).unwrap();
    frame(&mut runtime);
    assert_eq!(*layout.borrow(), [Orientation::Portrait]);
    assert_eq!(*device.borrow(), [Orientation::Landscape]);
}

#[test]
fn fully_unbounded_and_square_layouts_prefer_portrait() {
    for unbounded in [false, true] {
        let reads = Rc::new(RefCell::new(Vec::new()));
        let child = OrientationBuilder::new({
            let reads = reads.clone();
            move |_, orientation| {
                reads.borrow_mut().push(orientation);
                SizedBox::square(12.)
            }
        });
        let scene = if unbounded {
            incular_widgets::UnconstrainedBox::new(child).into()
        } else {
            slot(Size::new(100., 100.), child)
        };
        let mut runtime = Runtime::new(scene).unwrap();
        frame(&mut runtime);
        assert_eq!(*reads.borrow(), [Orientation::Portrait]);
    }
}

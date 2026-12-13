//! Mounted counterparts of the pinned widgets/column_test.dart.
use incular_config::{
    Constraints, MainAxisAlignment, MainAxisSize, TextDirection, VerticalDirection,
};
use incular_core::{Rect, Size};
use incular_runtime::Runtime;
use incular_widgets::{Center, Column, Directionality, Expanded, SizedBox, Widget, internal::Key};

const VIEWPORT: Size = Size {
    width: 800.,
    height: 600.,
};
const COLUMN: Key = Key::Value(99);

fn bounds(runtime: &Runtime, key: &Key) -> Rect {
    let tree = runtime.tree();
    tree.element_bounds(tree.element_with_key(key).unwrap())
        .unwrap()
}

fn item(index: usize, height: f32) -> Widget {
    Widget::from(SizedBox::from_size(Size::new(100., height))).with_key(Key::Value(index as u64))
}

fn placement(vertical: VerticalDirection) {
    use MainAxisAlignment::{Center as Middle, End, SpaceAround, SpaceBetween, SpaceEvenly, Start};
    type Case = (
        MainAxisAlignment,
        &'static [f32],
        bool,
        &'static [f32],
        &'static [f32],
    );
    let cases: [Case; 7] = [
        (
            Start,
            &[100., 100., 100.],
            true,
            &[0., 100., 500.],
            &[500., 100., 0.],
        ),
        (
            Start,
            &[100., 100., 100.],
            false,
            &[0., 100., 200.],
            &[500., 400., 300.],
        ),
        (Middle, &[100., 100.], false, &[200., 300.], &[300., 200.]),
        (
            End,
            &[100., 100., 100.],
            false,
            &[300., 400., 500.],
            &[200., 100., 0.],
        ),
        (
            SpaceBetween,
            &[100., 100., 100.],
            false,
            &[0., 250., 500.],
            &[500., 250., 0.],
        ),
        (
            SpaceAround,
            &[100., 100., 100., 100.],
            false,
            &[25., 175., 325., 475.],
            &[475., 325., 175., 25.],
        ),
        (
            SpaceEvenly,
            &[20., 20., 20.],
            false,
            &[135., 290., 445.],
            &[445., 290., 135.],
        ),
    ];
    for (alignment, heights, expanded, down, up) in cases {
        let mut column = Column::new(heights.iter().enumerate().map(|(i, &height)| {
            let child = item(i, height);
            if expanded && i == 1 {
                Expanded::new(child).into()
            } else {
                child
            }
        }));
        if vertical == VerticalDirection::Up {
            column = column.vertical_direction(vertical);
        }
        if alignment != Start {
            column = column.main_axis_alignment(alignment);
        }
        let mut runtime =
            Runtime::new(Center::new(Widget::from(column).with_key(COLUMN)).into()).unwrap();
        runtime.run_frame(Constraints::tight(VIEWPORT)).unwrap();
        let outer = bounds(&runtime, &COLUMN);
        assert_eq!(outer.size, Size::new(100., 600.));
        let offsets = if vertical == VerticalDirection::Down {
            down
        } else {
            up
        };
        for (i, (&height, &offset)) in heights.iter().zip(offsets).enumerate() {
            let child = bounds(&runtime, &Key::Value(i as u64));
            assert_eq!(
                child.size,
                Size::new(100., if expanded && i == 1 { 400. } else { height })
            );
            assert_eq!(
                child.origin.y - outer.origin.y,
                offset,
                "{vertical:?}/{alignment:?} child {i}"
            );
        }
    }
}

#[test]
fn column_children_are_laid_out_downward_by_default() {
    assert_eq!(
        Column::default().vertical_direction,
        VerticalDirection::Down
    );
    placement(VerticalDirection::Down);
}

#[test]
fn upward_column_reverses_child_placement_without_changing_main_axis_sizes() {
    placement(VerticalDirection::Up);
}

#[test]
fn a_mounted_column_switches_from_max_extent_to_shrink_wrap_in_either_direction() {
    for vertical in [VerticalDirection::Down, VerticalDirection::Up] {
        let host = |size| -> Widget {
            Center::new(
                Widget::from(
                    Column::new([item(0, 100.), item(1, 150.)])
                        .vertical_direction(vertical)
                        .main_axis_size(size),
                )
                .with_key(COLUMN),
            )
            .into()
        };
        let mut runtime = Runtime::new(host(MainAxisSize::Max)).unwrap();
        runtime.run_frame(Constraints::tight(VIEWPORT)).unwrap();
        assert_eq!(bounds(&runtime, &COLUMN).size, Size::new(100., 600.));
        let root = runtime.tree().root().unwrap();
        let column = runtime.tree().element_with_key(&COLUMN);
        runtime
            .schedule_update(root, host(MainAxisSize::Min))
            .unwrap();
        runtime.run_frame(Constraints::tight(VIEWPORT)).unwrap();
        assert_eq!(runtime.tree().element_with_key(&COLUMN), column);
        assert_eq!(bounds(&runtime, &COLUMN).size, Size::new(100., 250.));
    }
}

#[test]
fn zero_sized_column_leaves_its_single_child_unbounded_along_the_main_axis() {
    for vertical in [VerticalDirection::Down, VerticalDirection::Up] {
        let column = Column::new([item(0, 100.)])
            .vertical_direction(vertical)
            .main_axis_size(MainAxisSize::Min);
        let mut runtime = Runtime::new(
            Center::new(SizedBox::shrink().child(Widget::from(column).with_key(COLUMN))).into(),
        )
        .unwrap();
        runtime.run_frame(Constraints::tight(VIEWPORT)).unwrap();
        assert_eq!(bounds(&runtime, &COLUMN).size, Size::ZERO);
        assert_eq!(bounds(&runtime, &Key::Value(0)).size, Size::new(0., 100.));
    }
}

#[test]
fn column_spacing_defaults_to_zero_and_updates_shrink_wrap_geometry() {
    assert_eq!(Column::default().spacing, 0.);
    let host = |spacing| -> Widget {
        Center::new(Directionality::new(
            TextDirection::Ltr,
            Widget::from(
                Column::new((0..3).map(|i| item(i, 100.)))
                    .spacing(spacing)
                    .main_axis_size(MainAxisSize::Min),
            )
            .with_key(COLUMN),
        ))
        .into()
    };
    let mut runtime = Runtime::new(host(8.)).unwrap();
    runtime.run_frame(Constraints::tight(VIEWPORT)).unwrap();
    assert_eq!(bounds(&runtime, &COLUMN).size, Size::new(100., 316.));
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, host(18.)).unwrap();
    runtime.run_frame(Constraints::tight(VIEWPORT)).unwrap();
    assert_eq!(bounds(&runtime, &COLUMN).size, Size::new(100., 336.));
    let top = bounds(&runtime, &COLUMN).origin.y;
    for i in 0..3 {
        assert_eq!(
            bounds(&runtime, &Key::Value(i)).origin.y - top,
            i as f32 * 118.
        );
    }
}

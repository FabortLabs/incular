//! Mounted counterparts of the pinned widgets/row_test.dart layout cases.
use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, MainAxisAlignment, MainAxisSize, TextDirection};
use incular_core::{Rect, Size};
use incular_rendering::DisplayList;
use incular_runtime::Runtime;
use incular_widgets::{
    Center, CustomPaint, CustomPainter, Directionality, Expanded, Row, SizedBox, Widget,
    internal::Key,
};

const VIEWPORT: Size = Size {
    width: 800.,
    height: 600.,
};
const ROW: Key = Key::Value(99);

struct OrderPainter(usize, Rc<RefCell<Vec<usize>>>);

impl CustomPainter for OrderPainter {
    fn paint(&self, _: Size) -> DisplayList {
        self.1.borrow_mut().push(self.0);
        DisplayList::default()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

fn bounds(runtime: &Runtime, key: &Key) -> Rect {
    let tree = runtime.tree();
    tree.element_bounds(tree.element_with_key(key).unwrap())
        .unwrap()
}

fn make_row(
    widths: &[f32],
    expanded: bool,
    alignment: MainAxisAlignment,
    main_size: MainAxisSize,
    trace: &Rc<RefCell<Vec<usize>>>,
) -> Row {
    let mut row = Row::new(widths.iter().enumerate().map(|(i, &width)| {
        let child = Widget::from(SizedBox::from_size(Size::new(width, 100.)).child(
            CustomPaint::from_painter(Size::ZERO, OrderPainter(i + 1, trace.clone())),
        ))
        .with_key(Key::Value(i as u64));
        if expanded && i == 1 {
            Expanded::new(child).into()
        } else {
            child
        }
    }));
    if alignment != MainAxisAlignment::Start {
        row = row.main_axis_alignment(alignment);
    }
    if main_size != MainAxisSize::Max {
        row = row.main_axis_size(main_size);
    }
    row
}

use MainAxisAlignment::{Center as Middle, End, SpaceAround, SpaceBetween, SpaceEvenly, Start};

type RowCase = (
    MainAxisAlignment,
    MainAxisSize,
    &'static [f32],
    bool,
    &'static [f32],
    &'static [f32],
);
const CASES: [RowCase; 8] = [
    (
        Start,
        MainAxisSize::Max,
        &[100., 100., 100.],
        true,
        &[0., 100., 700.],
        &[700., 100., 0.],
    ),
    (
        Start,
        MainAxisSize::Max,
        &[100., 100., 100.],
        false,
        &[0., 100., 200.],
        &[700., 600., 500.],
    ),
    (
        Middle,
        MainAxisSize::Max,
        &[100., 100.],
        false,
        &[300., 400.],
        &[400., 300.],
    ),
    (
        End,
        MainAxisSize::Max,
        &[100., 100., 100.],
        false,
        &[500., 600., 700.],
        &[200., 100., 0.],
    ),
    (
        SpaceBetween,
        MainAxisSize::Max,
        &[100., 100., 100.],
        false,
        &[0., 350., 700.],
        &[700., 350., 0.],
    ),
    (
        SpaceAround,
        MainAxisSize::Max,
        &[100., 100., 100., 100.],
        false,
        &[50., 250., 450., 650.],
        &[650., 450., 250., 50.],
    ),
    (
        SpaceEvenly,
        MainAxisSize::Max,
        &[200., 200., 200.],
        false,
        &[50., 300., 550.],
        &[550., 300., 50.],
    ),
    (
        Start,
        MainAxisSize::Min,
        &[100., 150.],
        false,
        &[0., 100.],
        &[150., 0.],
    ),
];

fn painted_layout(direction: TextDirection) {
    for (alignment, main_size, widths, expanded, ltr, rtl) in CASES {
        let trace = Rc::new(RefCell::new(Vec::new()));
        let row =
            make_row(widths, expanded, alignment, main_size, &trace).text_direction(direction);
        let mut runtime =
            Runtime::new(Center::new(Widget::from(row).with_key(ROW)).into()).unwrap();
        assert!(trace.borrow().is_empty());
        runtime.run_frame(Constraints::tight(VIEWPORT)).unwrap();
        let outer = bounds(&runtime, &ROW);
        assert_eq!(
            outer.size,
            Size::new(
                if main_size == MainAxisSize::Min {
                    250.
                } else {
                    800.
                },
                100.
            )
        );
        let offsets = if direction == TextDirection::Ltr {
            ltr
        } else {
            rtl
        };
        for (i, (&width, &offset)) in widths.iter().zip(offsets).enumerate() {
            let child = bounds(&runtime, &Key::Value(i as u64));
            assert_eq!(
                child.size,
                Size::new(if expanded && i == 1 { 600. } else { width }, 100.)
            );
            assert_eq!(
                child.origin.x - outer.origin.x,
                offset,
                "{direction:?}/{alignment:?} child {i}"
            );
        }
        assert_eq!(
            *trace.borrow(),
            (1..=widths.len()).collect::<Vec<_>>(),
            "{direction:?}/{alignment:?}"
        );
    }
}

#[test]
fn row_sizes_offsets_and_child_order_in_ltr() {
    painted_layout(TextDirection::Ltr);
}

#[test]
fn row_sizes_offsets_and_child_order_in_rtl() {
    painted_layout(TextDirection::Rtl);
}

#[cfg(debug_assertions)]
#[test]
fn direction_required_rows_fail_before_paint_without_ambient_direction() {
    use incular_widgets::internal::TreeError;
    for (alignment, main_size, widths, expanded, _, _) in CASES {
        let trace = Rc::new(RefCell::new(Vec::new()));
        let row = make_row(widths, expanded, alignment, main_size, &trace);
        let result = Runtime::new(Center::new(row).into())
            .and_then(|mut runtime| runtime.run_frame(Constraints::tight(VIEWPORT)).map(|_| ()));
        assert!(
            matches!(result, Err(TreeError::MissingDirectionality { widget: "Flex", reason }) if reason.contains("text direction")),
            "missing direction accepted: {alignment:?}, {main_size:?}, expanded={expanded}"
        );
        assert!(trace.borrow().is_empty());
    }
}

#[test]
fn zero_sized_row_with_one_centered_child_constrains_only_its_cross_axis() {
    for direction in [None, Some(TextDirection::Ltr), Some(TextDirection::Rtl)] {
        let child = Widget::from(SizedBox::square(100.)).with_key(Key::Value(1));
        let mut row = Row::new([child])
            .main_axis_size(MainAxisSize::Min)
            .main_axis_alignment(MainAxisAlignment::Center);
        row.text_direction = direction;
        let mut runtime = Runtime::new(
            Center::new(SizedBox::shrink().child(Widget::from(row).with_key(ROW))).into(),
        )
        .unwrap();
        runtime.run_frame(Constraints::tight(VIEWPORT)).unwrap();
        assert_eq!(bounds(&runtime, &ROW).size, Size::ZERO);
        assert_eq!(bounds(&runtime, &Key::Value(1)).size, Size::new(100., 0.));
    }
}

#[test]
fn row_spacing_defaults_to_zero_and_updates_shrink_wrap_geometry() {
    assert_eq!(Row::default().spacing, 0.);
    let build = |spacing| -> Widget {
        Center::new(Directionality::new(
            TextDirection::Ltr,
            Widget::from(
                Row::new(
                    (0..3).map(|i| Widget::from(SizedBox::square(100.)).with_key(Key::Value(i))),
                )
                .spacing(spacing)
                .main_axis_size(MainAxisSize::Min),
            )
            .with_key(ROW),
        ))
        .into()
    };
    let mut runtime = Runtime::new(build(8.)).unwrap();
    runtime.run_frame(Constraints::tight(VIEWPORT)).unwrap();
    assert_eq!(bounds(&runtime, &ROW).size, Size::new(316., 100.));
    let id = runtime.tree().element_with_key(&ROW).unwrap();
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, build(18.)).unwrap();
    runtime.run_frame(Constraints::tight(VIEWPORT)).unwrap();
    assert_eq!(runtime.tree().element_with_key(&ROW), Some(id));
    assert_eq!(bounds(&runtime, &ROW).size, Size::new(336., 100.));
    let row_x = bounds(&runtime, &ROW).origin.x;
    for i in 0..3 {
        assert_eq!(
            bounds(&runtime, &Key::Value(i)).origin.x - row_x,
            i as f32 * 118.
        );
    }
}

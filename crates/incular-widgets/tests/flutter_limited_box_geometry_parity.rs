//! Flutter 3.50.0 LimitedBox geometry under finite and infinite per-axis bounds.

use incular_config::Constraints;
use incular_core::{Offset, Rect, Size};
use incular_widgets::{
    LimitedBox, OverflowBox, SizedBox, Widget,
    internal::{Key, WidgetTree},
};

const CHILD: u64 = 1;
const LIMITED: u64 = 2;
const INFINITE: f32 = f32::INFINITY;

fn inspect(
    min_width: f32,
    max_width: f32,
    min_height: f32,
    max_height: f32,
    child: SizedBox,
) -> (Rect, Rect) {
    let limited = LimitedBox::new(Widget::from(child).with_key(CHILD))
        .max_width(100.)
        .max_height(200.);
    let overflow = OverflowBox::new(Widget::from(limited).with_key(LIMITED))
        .min_width(min_width)
        .max_width(max_width)
        .min_height(min_height)
        .max_height(max_height);
    let mut tree = WidgetTree::new();
    tree.mount(overflow.into()).expect("mount");
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .expect("layout");
    let bounds = |key| {
        let element = tree.element_with_key(&Key::from(key)).expect("fixture key");
        tree.element_bounds(element).expect("fixture bounds")
    };
    (bounds(LIMITED), bounds(CHILD))
}

fn fixed_child() -> SizedBox {
    SizedBox::new().width(300.).height(400.)
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

// rendering/limited_box_test.dart:13, "LimitedBox: parent max size is unconstrained".
// Compares geometry, not Dart render-tree debug formatting.
#[test]
fn limited_box_caps_both_axes_when_both_parent_maxima_are_unbounded() {
    let expected = rect(350., 200., 100., 200.);
    assert_eq!(
        inspect(0., INFINITE, 0., INFINITE, fixed_child()),
        (expected, expected)
    );
}

// rendering/limited_box_test.dart:59, "LimitedBox: parent maxWidth is unconstrained".
#[test]
fn limited_box_caps_only_width_when_parent_already_sets_height() {
    let (_, child) = inspect(0., INFINITE, 500., 500., fixed_child());
    assert_eq!(child.size, Size::new(100., 500.));
}

// rendering/limited_box_test.dart:75, "LimitedBox: parent maxHeight is unconstrained".
#[test]
fn limited_box_caps_only_height_when_parent_already_sets_width() {
    let (_, child) = inspect(500., 500., 0., INFINITE, fixed_child());
    assert_eq!(child.size, Size::new(500., 200.));
}

fn empty_box_under(parent: impl Fn(Widget) -> OverflowBox) -> WidgetTree {
    let child = LimitedBox::builder()
        .max_width(100.)
        .max_height(200.)
        .build();
    let mut tree = WidgetTree::new();
    tree.mount(parent(Widget::from(child).with_key(LIMITED)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree
}

fn check_empty(tree: &WidgetTree, expected: Rect) {
    let limited = tree.element_with_key(&Key::from(LIMITED)).unwrap();
    assert_eq!(tree.children(limited).unwrap(), &[]);
    assert_eq!(tree.element_bounds(limited), Some(expected));
}

// rendering/limited_box_test.dart:92. Dart diagnostic formatting is separate.
#[test]
fn childless_limited_box_keeps_parent_minimum_under_an_unbounded_axis() {
    let tree = empty_box_under(|child| {
        OverflowBox::new(child)
            .min_width(10.)
            .max_width(500.)
            .min_height(0.)
            .max_height(INFINITE)
    });
    check_empty(&tree, rect(395., 300., 10., 0.));
}

// rendering/limited_box_test.dart:129. Also recheck a retained child insertion/removal.
#[test]
fn childless_limited_box_uses_inherited_tight_height() {
    let parent = |child| OverflowBox::new(child).min_width(10.);
    let mut tree = empty_box_under(parent);
    let root = tree.root().unwrap();
    let limited = tree.element_with_key(&Key::from(LIMITED)).unwrap();
    check_empty(&tree, rect(395., 0., 10., 600.));
    let make = |with_child| {
        let mut box_ = LimitedBox::empty().max_width(100.).max_height(200.);
        if with_child {
            box_ = box_.child(fixed_child());
        }
        parent(Widget::from(box_).with_key(LIMITED)).into()
    };
    let constraints = Constraints::tight(Size::new(800., 600.));
    tree.update(root, make(true)).unwrap();
    tree.layout(constraints).unwrap();
    assert_eq!(tree.children(limited).unwrap().len(), 1);
    assert_eq!(
        tree.element_bounds(limited),
        Some(rect(250., 0., 300., 600.))
    );
    tree.update(root, make(false)).unwrap();
    tree.layout(constraints).unwrap();
    assert_eq!(tree.element_with_key(&Key::from(LIMITED)), Some(limited));
    check_empty(&tree, rect(395., 0., 10., 600.));
}

// Flutter limits the incoming maximum without constructing inverted constraints.
#[test]
fn limited_box_caps_cannot_undercut_the_parent_minimum() {
    let expected = rect(325., 175., 150., 250.);
    assert_eq!(
        inspect(150., INFINITE, 250., INFINITE, fixed_child()),
        (expected, expected)
    );

    let tree = empty_box_under(|child| {
        OverflowBox::new(child)
            .min_width(150.)
            .max_width(INFINITE)
            .min_height(250.)
            .max_height(INFINITE)
    });
    check_empty(&tree, expected);
}

fn diagnostic_value(node: &incular_core::DiagnosticsNode, property: &str) -> String {
    use incular_core::DiagnosticsSerializationOptions;
    node.properties()
        .iter()
        .map(|prop| prop.to_json(DiagnosticsSerializationOptions::default(), &()))
        .find(|prop| prop["name"] == property)
        .unwrap_or_else(|| panic!("missing property: {property}"))["description"]
        .as_str()
        .expect("diagnostic property has a textual value")
        .to_owned()
}

#[test]
fn diagnostics_distinguish_applied_bounds_from_caps_and_inherited_axes() {
    let view = Constraints::tight(Size::new(800., 600.));
    let cases = [
        (
            [Some(0.), Some(INFINITE), Some(0.), Some(INFINITE)],
            true,
            Constraints::new(0., INFINITE, 0., INFINITE),
            rect(350., 200., 100., 200.),
        ),
        (
            [Some(10.), Some(500.), Some(0.), Some(INFINITE)],
            false,
            Constraints::new(10., 500., 0., INFINITE),
            rect(395., 300., 10., 0.),
        ),
        (
            [Some(10.), None, None, None],
            false,
            Constraints::new(10., 800., 600., 600.),
            rect(395., 0., 10., 600.),
        ),
    ];
    for (bounds, has_child, actual, expected) in cases {
        let mut limited = LimitedBox::empty().max_width(100.).max_height(200.);
        if has_child {
            limited = limited.child(Widget::from(fixed_child()).with_key(CHILD));
        }
        let mut overflow = OverflowBox::new(Widget::from(limited).with_key(LIMITED));
        if let Some(v) = bounds[0] {
            overflow = overflow.min_width(v);
        }
        if let Some(v) = bounds[1] {
            overflow = overflow.max_width(v);
        }
        if let Some(v) = bounds[2] {
            overflow = overflow.min_height(v);
        }
        if let Some(v) = bounds[3] {
            overflow = overflow.max_height(v);
        }
        let mut tree = WidgetTree::new();
        let root = tree.mount(overflow.into()).unwrap();
        tree.layout(view).unwrap();
        let parent = tree.element_diagnostics(root).unwrap();
        assert!(
            diagnostic_value(&parent, "renderObject").starts_with("RenderConstrainedOverflowBox#")
        );
        assert_eq!(
            diagnostic_value(&parent, "constraints"),
            format!("{view:?}")
        );
        assert_eq!(
            diagnostic_value(&parent, "size"),
            format!("{:?}", Size::new(800., 600.))
        );
        assert_eq!(diagnostic_value(&parent, "alignment"), "Alignment.center");
        assert_eq!(diagnostic_value(&parent, "fit"), "max");
        for (name, bound) in ["minWidth", "maxWidth", "minHeight", "maxHeight"]
            .into_iter()
            .zip(bounds)
        {
            let expected = match bound {
                None => format!("use parent {name} constraint"),
                Some(value) if value.is_infinite() => "Infinity".to_owned(),
                Some(value) => format!("{value:.1}"),
            };
            assert_eq!(diagnostic_value(&parent, name), expected, "{name}");
        }
        let [limited] = parent.children() else {
            panic!("one LimitedBox render child")
        };
        assert!(diagnostic_value(limited, "renderObject").starts_with("RenderLimitedBox#"));
        assert_eq!(
            diagnostic_value(limited, "constraints"),
            format!("{actual:?}")
        );
        assert_eq!(diagnostic_value(limited, "maxWidth"), "100.0");
        assert_eq!(diagnostic_value(limited, "maxHeight"), "200.0");
        assert_eq!(
            diagnostic_value(limited, "size"),
            format!("{:?}", expected.size)
        );
        assert_eq!(
            diagnostic_value(limited, "offset"),
            format!("{:?}", expected.origin)
        );
        assert_eq!(limited.children().len(), usize::from(has_child));
        if let [child] = limited.children() {
            assert_eq!(
                diagnostic_value(child, "constraints"),
                format!("{:?}", Constraints::new(0., 100., 0., 200.))
            );
            assert_eq!(
                diagnostic_value(child, "additionalConstraints"),
                Constraints::tight(Size::new(300., 400.)).to_string()
            );
            assert_eq!(
                diagnostic_value(child, "size"),
                format!("{:?}", expected.size)
            );
        }
    }
}

#[test]
fn overflow_diagnostic_snapshot_reports_live_overrides_and_fit() {
    use incular_widgets::{Alignment, OverflowBoxFit};

    let view = Constraints::tight(Size::new(800., 600.));
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            OverflowBox::new(SizedBox::square(1.))
                .min_width(1.)
                .max_width(2.)
                .min_height(3.)
                .max_height(4.)
                .into(),
        )
        .unwrap();
    tree.layout(view).unwrap();
    let before = tree.element_diagnostics(root).unwrap();
    for (name, value) in [
        ("alignment", "Alignment.center"),
        ("fit", "max"),
        ("minWidth", "1.0"),
        ("maxWidth", "2.0"),
        ("minHeight", "3.0"),
        ("maxHeight", "4.0"),
    ] {
        assert_eq!(diagnostic_value(&before, name), value);
    }
    tree.update(
        root,
        OverflowBox::new(SizedBox::square(10.))
            .min_width(12.)
            .alignment(Alignment::BOTTOM_RIGHT)
            .fit(OverflowBoxFit::DeferToChild)
            .into(),
    )
    .unwrap();
    tree.layout(view).unwrap();
    let after = tree.element_diagnostics(root).unwrap();
    assert_eq!(diagnostic_value(&before, "maxWidth"), "2.0");
    assert_eq!(
        diagnostic_value(&after, "maxWidth"),
        "use parent maxWidth constraint"
    );
    assert_eq!(diagnostic_value(&after, "minWidth"), "12.0");
    assert_eq!(diagnostic_value(&after, "fit"), "deferToChild");
    assert_eq!(
        diagnostic_value(&after, "alignment"),
        "Alignment.bottomRight"
    );
}

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::{Key, WidgetTree};
use incular_widgets::{
    AspectRatio, IntrinsicHeight, IntrinsicWidth, MaxIntrinsicSize, SizedBox, Widget,
};

const CHILD: Key = Key::Value(801);

fn custom_box() -> MaxIntrinsicSize {
    let child = SizedBox::builder().width(55.).height(110.).build();
    MaxIntrinsicSize::new(Size::new(100., 200.), Widget::from(child).with_key(CHILD))
        .with_minimum(Size::new(10., 20.))
}

fn verify(parent: Widget, layout: Size, widths: [f32; 2], heights: [f32; 2]) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(parent).unwrap();
    let id = tree.render_id(root).unwrap();
    tree.layout(Constraints::new(5., 500., 8., 800.)).unwrap();
    assert_eq!(tree.root_layout_size(), Some(layout));
    let child = tree.element_with_key(&CHILD).unwrap();
    assert_eq!(tree.element_bounds(child).unwrap().size, layout);

    for cross in [0., 10., 80., f32::INFINITY] {
        assert_eq!(tree.min_intrinsic_width(id, cross), Some(widths[0]));
        assert_eq!(tree.max_intrinsic_width(id, cross), Some(widths[1]));
        assert_eq!(tree.min_intrinsic_height(id, cross), Some(heights[0]));
        assert_eq!(tree.max_intrinsic_height(id, cross), Some(heights[1]));
    }
    assert_eq!(tree.root_layout_size(), Some(layout));
}

#[test]
fn width_shrink_wraps_to_the_maximum_and_queries_the_height_range() {
    verify(
        IntrinsicWidth::new(custom_box()).into(),
        Size::new(100., 110.),
        [100.; 2],
        [20., 200.],
    );
}

#[test]
fn width_step_rounds_the_width_but_not_height_queries() {
    verify(
        IntrinsicWidth::new(custom_box()).step_width(47.).into(),
        Size::new(141., 110.),
        [141.; 2],
        [20., 200.],
    );
}

#[test]
fn height_step_rounds_height_measurements_independently() {
    verify(
        IntrinsicWidth::new(custom_box()).step_height(47.).into(),
        Size::new(100., 235.),
        [100.; 2],
        [47., 235.],
    );
}

#[test]
fn both_steps_round_independent_axes() {
    let proxy = IntrinsicWidth::new(custom_box())
        .step_width(37.)
        .step_height(47.);
    verify(proxy.into(), Size::new(111., 235.), [111.; 2], [47., 235.]);
}

#[test]
fn height_shrink_wraps_to_the_maximum_and_queries_the_width_range() {
    verify(
        IntrinsicHeight::new(custom_box()).into(),
        Size::new(55., 200.),
        [10., 100.],
        [200.; 2],
    );
}

#[test]
fn unbounded_query_uses_the_measured_perpendicular_extent() {
    let child = || AspectRatio::new(2., SizedBox::builder().width(100.).height(40.).build());
    let mut tree = WidgetTree::new();
    let proxy = IntrinsicWidth::new(child())
        .step_width(47.)
        .step_height(10.);
    let root = tree.mount(proxy.into()).unwrap();
    let id = tree.render_id(root).unwrap();
    assert_eq!(tree.min_intrinsic_height(id, f32::INFINITY), Some(80.));
    assert_eq!(tree.max_intrinsic_height(id, f32::INFINITY), Some(80.));
    assert_eq!(tree.max_intrinsic_height(id, 120.), Some(60.));

    let mut tree = WidgetTree::new();
    let root = tree.mount(IntrinsicHeight::new(child()).into()).unwrap();
    let id = tree.render_id(root).unwrap();
    assert_eq!(tree.min_intrinsic_width(id, f32::INFINITY), Some(80.));
    assert_eq!(tree.max_intrinsic_width(id, f32::INFINITY), Some(80.));
    assert_eq!(tree.max_intrinsic_width(id, 30.), Some(60.));
}

#[test]
fn dry_proxy_size_resolves_child_constraints_without_changing_live_bounds() {
    for (proxy, expected, capped) in [
        (
            Widget::from(
                IntrinsicWidth::new(custom_box())
                    .step_width(47.)
                    .step_height(47.),
            ),
            Size::new(141., 235.),
            Size::new(96., 143.),
        ),
        (
            Widget::from(IntrinsicHeight::new(custom_box())),
            Size::new(55., 200.),
            Size::new(55., 143.),
        ),
    ] {
        let mut tree = WidgetTree::new();
        let root = tree.mount(proxy).unwrap();
        let render = tree.render_id(root).unwrap();
        let roomy = Constraints::at_most(500., 800.);
        let cap = Constraints::at_most(96., 143.);
        let tight = Constraints::tight(Size::new(41., 72.));
        assert_eq!(tree.dry_layout_size(render, roomy), Some(expected));
        tree.layout(roomy).unwrap();
        let child = tree.element_with_key(&CHILD).unwrap();
        let original = tree.element_bounds(child).unwrap();
        assert_eq!(original.size, expected);
        assert_eq!(tree.dry_layout_size(render, cap), Some(capped));
        assert_eq!(tree.dry_layout_size(render, tight), Some(tight.smallest()));
        assert_eq!(tree.root_layout_size(), Some(expected));
        assert_eq!(tree.element_bounds(child), Some(original));
        tree.layout(cap).unwrap();
        assert_eq!(tree.element_bounds(child).unwrap().size, capped);
    }
}

#[test]
fn childless_intrinsic_proxies_return_the_incoming_minimum_in_dry_layout() {
    for proxy in [
        Widget::from(IntrinsicWidth::empty()),
        IntrinsicHeight::empty().into(),
    ] {
        let mut tree = WidgetTree::new();
        let root = tree.mount(proxy).unwrap();
        let bounds = Constraints::new(9., 50., 12., 60.);
        assert_eq!(
            tree.dry_layout_size(tree.render_id(root).unwrap(), bounds),
            Some(Size::new(9., 12.)),
        );
    }
}

#[test]
fn intrinsic_proxy_dry_baselines_use_the_resolved_bounds_without_moving_text() {
    use incular_config::{Alignment, TextDirection};
    use incular_text::{TextEngine, TextStyle};
    use incular_widgets::{Align, Text};

    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        return;
    };
    let data = std::fs::read(font).unwrap();
    for by_width in [false, true] {
        let face = "Pinned Flutter Test Intrinsic Baseline";
        let mut engine = TextEngine::with_system_fonts(false);
        assert!(engine.register_font_bytes_as(face, data.clone()));
        let child = Align::new(
            Alignment::BOTTOM_LEFT,
            Text::new("a")
                .text_direction(TextDirection::Ltr)
                .style(TextStyle::new().font_family(face).font_size(32.)),
        );

        let (proxy, room, cap) = if by_width {
            (
                Widget::from(IntrinsicWidth::new(child).step_height(64.)),
                Constraints::at_most(100., 80.),
                Constraints::at_most(100., 50.),
            )
        } else {
            (
                Widget::from(IntrinsicHeight::new(child)),
                Constraints::new(0., 100., 64., 64.),
                Constraints::new(0., 100., 50., 50.),
            )
        };
        let mut tree = WidgetTree::with_text_engine(engine);
        let root = tree.mount(proxy).unwrap();
        let render = tree.render_id(root).unwrap();
        tree.layout(room).unwrap();
        let original = tree.root_layout_size().unwrap();
        assert_eq!(tree.baseline(render), Some(56.));
        assert_eq!(
            tree.dry_layout_size(render, cap),
            Some(Size::new(if by_width { 32. } else { 100. }, 50.)),
        );
        assert_eq!(tree.dry_alphabetic_baseline(render, cap), Some(42.));
        assert_eq!(tree.baseline(render), Some(56.));
        assert_eq!(tree.root_layout_size(), Some(original));
        tree.layout(cap).unwrap();
        assert_eq!(tree.baseline(render), Some(42.));
    }
}

#[test]
fn dry_padding_and_align_apply_factors_and_deflate_before_measuring() {
    use incular_config::{Alignment, EdgeInsets};
    use incular_widgets::{Align, Padding};

    let aligned = Align::new(
        Alignment::BOTTOM_RIGHT,
        SizedBox::new().width(20.).height(9.),
    )
    .width_factor(1.5)
    .height_factor(2.);
    let padded = Padding::new(EdgeInsets::from_ltrb(3., 5., 7., 11.), aligned);
    let mut tree = WidgetTree::new();
    let root = tree.mount(padded.into()).unwrap();
    let id = tree.render_id(root).unwrap();
    for (constraints, expected) in [
        (Constraints::at_most(100., 100.), Size::new(40., 34.)),
        (Constraints::at_most(31., 27.), Size::new(31., 27.)),
        (Constraints::tight(Size::new(25., 31.)), Size::new(25., 31.)),
        (Constraints::tight(Size::new(4., 8.)), Size::new(4., 8.)),
    ] {
        let previous = tree.root_layout_size();
        assert_eq!(tree.dry_layout_size(id, constraints), Some(expected));
        assert_eq!(tree.root_layout_size(), previous);
        tree.layout(constraints).unwrap();
        assert_eq!(tree.root_layout_size(), Some(expected));
    }
}

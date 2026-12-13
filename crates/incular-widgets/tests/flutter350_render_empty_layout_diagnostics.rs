use incular_config::{Axis, Clip, Constraints, TextDirection};
use incular_core::Size;
use incular_layout::{WrapAlignment, WrapCrossAlignment};
use incular_widgets::{
    Row, Widget, Wrap,
    internal::{RenderKind, TreeError, WidgetTree},
};

#[test]
fn an_unlaid_wrap_exposes_its_real_defaults_and_needs_layout_and_paint() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Wrap::new(std::iter::empty::<Widget>())
                .text_direction(TextDirection::Ltr)
                .into(),
        )
        .unwrap();
    let render = tree.render_id(root).unwrap();
    let Some(RenderKind::Wrap {
        wrap,
        clip_behavior,
    }) = tree.render_object_kind(render)
    else {
        panic!("expected a real mounted Wrap render object");
    };
    assert_eq!(wrap.direction, Axis::Horizontal);
    assert_eq!((wrap.spacing, wrap.run_spacing), (0., 0.));
    assert_eq!(
        (wrap.alignment, wrap.run_alignment),
        (WrapAlignment::Start, WrapAlignment::Start)
    );
    assert_eq!(wrap.cross_axis_alignment, WrapCrossAlignment::Start);
    assert_eq!(*clip_behavior, Clip::None);
    assert_eq!(tree.render_needs_layout(render), Some(true));
    assert_eq!(tree.render_needs_paint(render), Some(true));
    tree.layout(Constraints::at_most(800., 600.)).unwrap();
    assert_eq!(tree.root_layout_size(), Some(Size::ZERO));
    assert!(tree.try_paint().unwrap().is_empty());
}

#[test]
fn an_empty_flex_has_no_spurious_overflow_before_or_after_layout() {
    let mut missing_direction = WidgetTree::new();
    assert!(matches!(
        missing_direction.mount(Row::new(std::iter::empty::<Widget>()).into()),
        Err(TreeError::MissingDirectionality { widget: "Flex", .. })
    ));
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            Row::new(std::iter::empty::<Widget>())
                .text_direction(TextDirection::Ltr)
                .into(),
        )
        .unwrap();
    let render = tree.render_id(root).unwrap();
    assert!(matches!(
        tree.render_object_kind(render),
        Some(RenderKind::Flex { .. })
    ));
    assert!(tree.try_paint().unwrap().is_empty());
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    assert_eq!(tree.root_layout_size(), Some(Size::new(800., 600.)));
    assert!(tree.try_paint().unwrap().is_empty());
    assert_eq!(tree.render_needs_layout(render), Some(false));
    assert_eq!(tree.render_needs_paint(render), Some(false));
}

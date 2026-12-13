use incular_config::Constraints;
use incular_core::Size;
use incular_rendering::DisplayList;
use incular_widgets::{
    Alignment, Center, CustomPaint, Directionality, OverflowBox, Text, TextDirection, Widget,
    internal::{Key, WidgetTree},
};
use std::time::Instant;

fn measure(max_height: Option<f32>) -> (f32, f32) {
    let paragraph_key = Key::from("paragraph");
    let measured_key = Key::from("baseline source");
    let paragraph = Widget::from(Text::new("Hello World")).with_key(paragraph_key.clone());
    let child = match max_height {
        Some(height) => Widget::from(
            OverflowBox::new(paragraph)
                .alignment(Alignment::TOP_LEFT)
                .max_height(height),
        )
        .with_key(measured_key.clone()),
        None => paragraph,
    };
    let root = Directionality::new(
        TextDirection::Ltr,
        Center::new(CustomPaint::new(Size::ZERO, DisplayList::default()).child(child)),
    );
    let mut tree = WidgetTree::new();
    tree.mount(root.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();

    let render = |key| tree.render_id(tree.element_with_key(key).unwrap()).unwrap();
    let paragraph = render(&paragraph_key);
    let from = if max_height.is_some() {
        render(&measured_key)
    } else {
        paragraph
    };
    (
        tree.baseline(from).unwrap(),
        tree.render_size(paragraph).unwrap().height,
    )
}

#[test]
fn reducing_the_child_height_does_not_clamp_its_text_baseline() {
    let (normal_baseline, normal_height) = measure(None);
    let (overflow_baseline, child_height) = measure(Some(normal_height / 2.));
    assert!(normal_baseline < normal_height);
    assert_eq!(child_height, normal_height / 2.);
    assert_eq!(overflow_baseline, normal_baseline);
    assert!(overflow_baseline > child_height);
}

#[test]
fn overflow_dry_and_real_sizes_use_the_reference_inputs_for_each_fit() {
    use incular_widgets::{OverflowBoxFit, SizedBox};

    let bounds = Constraints::at_most(200., 140.);
    for (fit, dry, live) in [
        (
            OverflowBoxFit::Max,
            Size::new(200., 140.),
            Size::new(200., 140.),
        ),
        (
            OverflowBoxFit::DeferToChild,
            Size::new(100., 70.),
            Size::new(50., 40.),
        ),
    ] {
        let mut tree = WidgetTree::new();
        let leaf = SizedBox::new().width(100.).height(70.);
        let root = tree
            .mount(
                OverflowBox::new(leaf)
                    .max_width(50.)
                    .max_height(40.)
                    .fit(fit)
                    .into(),
            )
            .unwrap();
        let id = tree.render_id(root).unwrap();
        assert_eq!(tree.dry_layout_size(id, bounds), Some(dry));
        assert_eq!(tree.element_layout_size(root), None);
        tree.layout(bounds).unwrap();
        assert_eq!(tree.element_layout_size(root), Some(live));
        assert_eq!(tree.dry_layout_size(id, bounds), Some(dry));
        assert_eq!(tree.element_layout_size(root), Some(live));
    }
}

#[test]
fn fixed_overflow_dry_size_does_not_measure_a_layout_builder_and_fractions_can_be_empty() {
    use incular_widgets::{FractionallySizedBox, LayoutBuilder, SizedBox, SizedOverflowBox};
    use std::{cell::Cell, rc::Rc};

    let calls = Rc::new(Cell::new(0));
    let child = LayoutBuilder::new({
        let calls = calls.clone();
        move |_, _| {
            calls.set(calls.get() + 1);
            SizedBox::new().width(42.).height(18.).into()
        }
    });
    let bounds = Constraints::new(5., 200., 8., 140.);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(SizedOverflowBox::new(Size::new(13., 19.), child).into())
        .unwrap();
    let id = tree.render_id(root).unwrap();
    assert_eq!(tree.dry_layout_size(id, bounds), Some(Size::new(13., 19.)));
    assert_eq!(calls.get(), 0);
    tree.layout(bounds).unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(tree.element_layout_size(root), Some(Size::new(13., 19.)));

    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            FractionallySizedBox::empty()
                .width_factor(0.5)
                .height_factor(0.25)
                .into(),
        )
        .unwrap();
    let id = tree.render_id(root).unwrap();
    assert_eq!(tree.dry_layout_size(id, bounds), Some(Size::new(100., 35.)));
    assert_eq!(tree.element_layout_size(root), None);
    tree.layout(bounds).unwrap();
    assert_eq!(tree.element_layout_size(root), Some(Size::new(100., 35.)));
}

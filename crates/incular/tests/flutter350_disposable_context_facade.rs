//! Use the exported context handle through the app facade and a mounted tree.
use incular::config::Constraints;
use incular::prelude::{
    Color, Directionality, DisposableBuildContext, DisposableBuildContextError, Size,
    TextDirection, Widget,
};
use incular::widgets::internal::{Key, WidgetTree};

#[test]
fn facade_handle_reads_only_its_retained_context_until_disposed() {
    let child = Widget::box_(Size::new(4., 4.), Color::BLACK).with_key("context sample");
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Rtl, child).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(20., 20.)))
        .unwrap();
    let child = tree.element_with_key(&Key::from("context sample")).unwrap();
    let mut context: DisposableBuildContext = tree
        .with_element_context(child, |ctx| ctx.disposable_context().unwrap())
        .unwrap();
    assert_eq!(
        context.with_context(&tree, |ctx| ctx.text_direction()),
        Ok(Some(Some(TextDirection::Rtl))),
    );
    assert_eq!(
        context.with_context(&WidgetTree::new(), |_| ()),
        Err(DisposableBuildContextError::WrongTree),
    );
    context.dispose();
    assert_eq!(context.with_context(&tree, |_| ()), Ok(None));
}

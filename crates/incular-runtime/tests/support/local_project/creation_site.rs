pub(super) fn parent(child: incular_widgets::Widget) -> (incular_widgets::Widget, &'static str) {
    let parent =
        incular_widgets::Widget::from(incular_widgets::Builder::new(move |_| child.clone()))
            .with_key("tracked-parent")
            .track_inspector_source();
    (parent, file!())
}

pub(super) fn parent(child: incular_widgets::Widget) -> (incular_widgets::Widget, &'static str) {
    let parent =
        incular_widgets::Widget::from(incular_widgets::Builder::new(move |_| child.clone()))
            .with_key("tracked-parent")
            .track_inspector_source();
    (parent, file!())
}

pub(super) fn stack(child: incular_widgets::Widget) -> (incular_widgets::Widget, &'static str) {
    let stack = incular_widgets::Widget::from(incular_widgets::Stack::new([child]))
        .with_key("tracked-local-stack")
        .track_inspector_source();
    (stack, file!())
}

pub(super) fn local_text(label: &'static str) -> incular_widgets::Widget {
    incular_widgets::Widget::from(incular_widgets::Text::new(label)).track_inspector_source()
}

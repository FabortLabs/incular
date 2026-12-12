pub(super) fn paragraph() -> (incular_widgets::Widget, &'static str) {
    let text = incular_text::RichText::new(incular_text::TextSpan::new("foreign paragraph"));
    let widget = incular_widgets::Widget::from(incular_widgets::RichParagraph::new(text))
        .with_key("foreign-paragraph")
        .track_inspector_source();
    (widget, file!())
}

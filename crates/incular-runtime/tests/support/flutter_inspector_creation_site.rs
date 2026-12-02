// Included by absolute source path so a tracked Rust call site can be
// compared to both native absolute paths and pinned file URI spellings.
pub(super) fn tracked_label() -> (incular_widgets::Widget, &'static str) {
    let label = incular_widgets::Widget::from(incular_widgets::Text::new("tracked"))
        .with_key("tracked")
        .track_inspector_source();
    (label, file!())
}

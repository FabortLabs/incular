use incular_ios::pointer_shape::PointerShape;
use incular_mobile::MouseCursor;

#[test]
fn an_ipad_shows_beams_over_text_and_can_hide_the_pointer() {
    for (cursor, shape) in [
        (MouseCursor::Text, PointerShape::TextBeam),
        (MouseCursor::VerticalText, PointerShape::VerticalTextBeam),
        (MouseCursor::Hidden, PointerShape::Hidden),
    ] {
        assert_eq!(PointerShape::from(cursor), shape);
    }
}

#[test]
fn cursors_an_ipad_lacks_leave_the_pointer_of_the_system() {
    for cursor in [
        MouseCursor::Defer,
        MouseCursor::Uncontrolled,
        MouseCursor::Basic,
        MouseCursor::Click,
        MouseCursor::Grab,
        MouseCursor::ResizeColumn,
        MouseCursor::ZoomIn,
    ] {
        assert_eq!(PointerShape::from(cursor), PointerShape::System);
    }
}

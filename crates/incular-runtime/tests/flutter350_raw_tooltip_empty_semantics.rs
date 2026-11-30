//! An explicitly empty RawTooltip annotation is not the same as no annotation.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{Center, RawTooltip, SizedBox, Text, Widget, WidgetsApp};

#[test]
fn only_an_explicit_empty_semantics_label_disables_the_visual_tooltip() {
    for explicitly_empty in [true, false] {
        let triggers = Rc::new(Cell::new(0));
        let count = triggers.clone();
        let anchor = Widget::from(SizedBox::square(100.)).with_key("anchor");
        let tooltip = RawTooltip::with_animated_builder(anchor, |_| {
            Widget::from(Text::new("raw popup")).with_key("popup")
        })
        .on_triggered(move || count.set(count.get() + 1));
        let tooltip = if explicitly_empty {
            tooltip.semantics_tooltip("")
        } else {
            tooltip.clear_semantics_tooltip()
        };
        let mut runtime = Runtime::new(WidgetsApp::new(Center::new(tooltip)).into()).unwrap();
        let start = Instant::now();
        let view = Constraints::tight(Size::new(800., 600.));
        runtime.run_frame_at(view, start).unwrap();
        assert!(runtime.tree().element_with_key(&"anchor".into()).is_some());
        assert!(runtime.tree().element_with_key(&"popup".into()).is_none());

        runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                buttons: PRIMARY_POINTER_BUTTON,
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::EMPTY,
                phase: PointerPhase::Down,
                position: Offset::new(400., 300.),
            },
            start + Duration::from_millis(10),
        );
        for millis in [510, 710] {
            runtime
                .run_frame_at(view, start + Duration::from_millis(millis))
                .unwrap();
        }
        assert!(runtime.tree().element_with_key(&"anchor".into()).is_some());
        assert_eq!(
            runtime.tree().element_with_key(&"popup".into()).is_some(),
            !explicitly_empty
        );
        assert_eq!(
            runtime.tree().transient_surfaces().is_empty(),
            explicitly_empty
        );
        assert_eq!(triggers.get(), u32::from(!explicitly_empty));
    }
}

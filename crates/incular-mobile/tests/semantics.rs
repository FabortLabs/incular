//! What a screen reader asks of the engine.

use incular_accessibility::{MobileAccessibilityProjection, SemanticAction, SemanticActionRequest};
use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_mobile::MobileEngine;
use incular_platform::{PhysicalSize, SemanticsEvent};
use incular_runtime::{Application, RuntimeWake};
use incular_widgets::{Builder, Feedback, GestureDetector, Semantics, SizedBox};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

struct Asleep;

impl RuntimeWake for Asleep {
    fn wake(&self) {}
}

fn frame(engine: &mut MobileEngine) {
    let id = engine.window_id().unwrap();
    let size = Size::new(200., 60.);
    engine
        .application_mut()
        .run_window_frame_at(id, Constraints::tight(size), Instant::now())
        .unwrap();
}

#[test]
fn a_reader_finds_and_presses_what_is_under_a_finger() {
    let taps = Rc::new(Cell::new(0));
    let counted = taps.clone();
    let application = Application::new(move |_| {
        let counted = counted.clone();
        GestureDetector::new(Semantics::new(SizedBox::new()).label("Save"))
            .on_tap(move || counted.set(counted.get() + 1))
            .into()
    })
    .unwrap();
    let mut engine = MobileEngine::new(application, Arc::new(Asleep));
    engine.surface_changed(PhysicalSize::new(400, 120), 2.);
    let mut projection = MobileAccessibilityProjection::new();
    frame(&mut engine);
    assert!(engine.sync_semantics(&mut projection).is_none());

    engine.set_semantics_enabled(true);
    frame(&mut engine);
    let update = engine.sync_semantics(&mut projection).unwrap();
    assert!(
        update
            .nodes
            .iter()
            .any(|node| node.semantic.label.as_deref() == Some("Save"))
    );
    assert!(engine.sync_semantics(&mut projection).is_none());

    let presses = SemanticAction::Activate.kind();
    let node = engine
        .semantic_node_at(300., 100., |node| node.supports_action(presses))
        .expect("the place counts physical pixels");
    assert!(engine.semantic_node_at(500., 100., |_| true).is_none());
    assert!(engine.perform_semantic_action(SemanticActionRequest {
        node,
        action: SemanticAction::Activate,
    }));
    assert_eq!(taps.get(), 1);
}

#[test]
fn feedback_is_told_to_the_reader() {
    let feedback = Rc::new(RefCell::new(None));
    let handed_out = feedback.clone();
    let application = Application::new(move |_| {
        let handed_out = handed_out.clone();
        GestureDetector::new(Builder::new(move |context| {
            handed_out.replace(Some(Feedback::of(context)));
            Semantics::new(SizedBox::new()).label("Row").into()
        }))
        .on_long_press(|| {})
        .into()
    })
    .unwrap();
    let mut engine = MobileEngine::new(application, Arc::new(Asleep));
    engine.set_semantics_enabled(true);
    engine.surface_changed(PhysicalSize::new(200, 60), 1.);
    frame(&mut engine);
    feedback.borrow().as_ref().unwrap().for_long_press();
    let events = engine.take_semantics_events();
    assert!(
        matches!(events.as_slice(), [(Some(_), SemanticsEvent::LongPress)]),
        "{events:?}"
    );
    assert!(engine.take_semantics_events().is_empty());
}

use std::{backtrace::Backtrace, cell::RefCell, rc::Rc};

use incular_image::{
    ImageChunkEvent, ImageError, ImageHandle, ImageListener, ImageStream, ImageStreamCompleter,
    ImageStreamListener,
};

type Seen = Rc<RefCell<Vec<(ImageError, Option<Rc<str>>)>>>;

struct Failure {
    source: ImageStream,
    completer: ImageStreamCompleter,
    seen: Seen,
    reported: Seen,
    stack: Rc<str>,
    basic: ImageStreamListener,
}

impl Failure {
    fn new() -> Self {
        let (source, completer) = ImageStream::loading();
        let reported = Seen::default();
        completer.set_unhandled_error_reporter({
            let reported = reported.clone();
            move |error, stack| reported.borrow_mut().push((error, stack))
        });
        let basic = ImageStreamListener::new(Rc::new(|_, _| panic!("no successful frame")));
        Self {
            source,
            completer,
            seen: Seen::default(),
            reported,
            stack: Backtrace::force_capture().to_string().into(),
            basic,
        }
    }

    fn matching_listener(&self) -> ImageStreamListener {
        let seen = self.seen.clone();
        self.basic.clone().on_error(Rc::new(move |error, stack| {
            seen.borrow_mut().push((error, stack));
        }))
    }

    fn resolve(&self) -> ImageStream {
        let (resolution, handoff) = ImageStream::loading();
        assert!(handoff.follow(&self.source));
        resolution
    }

    fn fail(&self, calls: usize, reports: usize) {
        let error = ImageError::Io("cannot resolve host".into());
        assert!(
            self.completer
                .fail_with_stack(error.clone(), self.stack.clone())
        );
        assert!(!self.completer.fail_with_stack(error.clone(), "too late"));
        let original = (error, Some(self.stack.clone()));
        assert_eq!(*self.seen.borrow(), vec![original.clone(); calls]);
        assert_eq!(*self.reported.borrow(), vec![original; reports]);
    }
}

#[test]
fn listener_on_source_before_resolution_handles_the_original_error() {
    let harness = Failure::new();
    let _listener = harness.source.listen(harness.matching_listener());
    let _resolution = harness.resolve();
    harness.fail(1, 0);
}

#[test]
fn completed_failure_is_reported_once_and_replayed_to_a_later_listener() {
    let harness = Failure::new();
    let resolution = harness.resolve();
    harness.fail(0, 1);
    let _listener = resolution.listen(harness.matching_listener());
    let expected = [(
        ImageError::Io("cannot resolve host".into()),
        Some(harness.stack.clone()),
    )];
    assert_eq!(*harness.seen.borrow(), expected);
    assert_eq!(*harness.reported.borrow(), expected);
}

/// Both a transformed stream that was waiting and one made after the failure
/// pass the original stack on.
#[test]
fn a_transformed_stream_keeps_the_stack_of_its_source() {
    let harness = Failure::new();
    let waiting = harness.source.clone().map_image(Ok);
    let _waiting = waiting.listen(harness.matching_listener());
    harness.fail(1, 0);
    let late = harness.source.clone().map_image(Ok);
    let _late = late.listen(harness.matching_listener());
    let seen = harness.seen.borrow();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0], seen[1]);
}

#[test]
fn same_image_callback_without_error_handler_leaves_the_other_handler_active() {
    let harness = Failure::new();
    let _with_error = harness.source.listen(harness.matching_listener());
    let _without_error = harness.source.listen(harness.basic.clone());
    let _resolution = harness.resolve();
    harness.fail(1, 0);
}

#[test]
fn duplicate_error_handlers_are_called_for_both_registrations() {
    let harness = Failure::new();
    let descriptor = harness.matching_listener();
    let _first = harness.source.listen(descriptor.clone());
    let _second = harness.source.listen(descriptor);
    let _resolution = harness.resolve();
    harness.fail(2, 0);
}

#[test]
fn removing_only_the_image_callback_does_not_match_the_error_tuple() {
    let harness = Failure::new();
    let _listener = harness.source.listen(harness.matching_listener());
    assert!(!harness.source.remove_listener(&harness.basic));
    let _resolution = harness.resolve();
    harness.fail(1, 0);
}

#[test]
fn removing_an_identical_tuple_cancels_the_earliest_registration_only() {
    let harness = Failure::new();
    let descriptor = harness.matching_listener();
    let first = harness.source.listen(descriptor.clone());
    let _second = harness.source.listen(descriptor.clone());
    assert!(harness.source.remove_listener(&descriptor));
    // Dropping the removed token cannot cancel the second registration.
    drop(first);
    let _resolution = harness.resolve();
    harness.fail(1, 0);
    assert!(harness.source.remove_listener(&descriptor));
    assert!(!harness.source.remove_listener(&descriptor));
}

#[test]
fn explicit_removal_detaches_progress_as_well_as_error_even_while_holding_token() {
    let harness = Failure::new();
    let progress = Rc::new(RefCell::new(Vec::new()));
    let descriptor = harness.matching_listener().on_chunk(Rc::new({
        let progress = progress.clone();
        move |event| progress.borrow_mut().push(event)
    }));
    let _token = harness.source.listen(descriptor.clone());
    let event = ImageChunkEvent::new(1, Some(2));
    assert!(harness.completer.report_chunk(event));
    assert!(harness.source.remove_listener(&descriptor));
    assert!(!harness.source.has_chunk_listeners());
    assert!(
        harness
            .completer
            .report_chunk(ImageChunkEvent::new(2, Some(2)))
    );
    assert_eq!(*progress.borrow(), [event]);
    harness.fail(0, 1);
}

#[test]
fn synchronous_frame_can_remove_its_own_registration_without_a_live_token() {
    let ready = ImageStream::ready(ImageHandle::from_rgba8(1, 1, vec![0xff; 4]).unwrap());
    let descriptor = Rc::new(RefCell::new(None));
    let handler: ImageListener = Rc::new({
        let descriptor = Rc::downgrade(&descriptor);
        let ready = ready.clone();
        move |image, synchronous| {
            assert!(synchronous);
            assert_eq!(image.image().decoded().pixels().as_ref(), &[0xff; 4]);
            let descriptor = descriptor.upgrade().unwrap();
            let descriptor = descriptor.borrow();
            assert!(ready.remove_listener(descriptor.as_ref().unwrap()));
        }
    });
    let value = ImageStreamListener::new(handler);
    *descriptor.borrow_mut() = Some(value.clone());
    let _token = ready.listen(value.clone());
    assert!(!ready.remove_listener(&value));
}

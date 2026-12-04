//! Mounted image loading builders, frame scheduling, and subscription changes.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::{Constraints, EdgeInsets, TextDirection};
use incular_core::Size;
use incular_image::{ImageError, ImageHandle};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::internal::Key;
use incular_widgets::{
    Center, Directionality, GlobalKey, Image, ImageChunkEvent, ImageConfiguration, ImageProvider,
    ImageStream, ImageStreamCompleter, Padding, Text, Widget,
};

type Progress = Rc<RefCell<Vec<Option<ImageChunkEvent>>>>;

#[derive(Clone, Debug)]
struct Feed {
    stream: ImageStream,
    resolves: Rc<Cell<usize>>,
}

impl PartialEq for Feed {
    fn eq(&self, other: &Self) -> bool {
        self.stream == other.stream
    }
}

impl Eq for Feed {}

impl ImageProvider for Feed {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        unreachable!("fixture uses the actual retained stream")
    }

    fn resolve(&self, _: &ImageConfiguration) -> ImageStream {
        self.resolves.set(self.resolves.get() + 1);
        self.stream.clone()
    }
}

fn feed() -> (Feed, ImageStreamCompleter) {
    let (stream, completer) = ImageStream::loading();
    (
        Feed {
            stream,
            resolves: Rc::default(),
        },
        completer,
    )
}

fn frame(runtime: &mut Runtime) -> DisplayList {
    runtime
        .run_frame(Constraints::tight(Size::new(240., 160.)))
        .unwrap()
        .0
}

fn has_image(list: &DisplayList) -> bool {
    list.expanded()
        .commands()
        .iter()
        .any(|cmd| matches!(cmd, PaintCommand::Image { .. }))
}

fn chunk(bytes: u64) -> ImageChunkEvent {
    ImageChunkEvent::new(bytes, Some(100))
}

fn complete(completer: &ImageStreamCompleter) {
    assert!(completer.complete(ImageHandle::from_rgba8(10, 10, vec![255; 400]).unwrap()));
}

fn scene(feed: &Feed, key: GlobalKey, builder: Option<(Progress, GlobalKey)>) -> Widget {
    let image = Image::provider(feed.clone()).exclude_from_semantics(true);
    let image = match builder {
        Some((log, placeholder)) => image.loading_builder(move |_, child, progress| {
            log.borrow_mut().push(progress);
            match progress {
                Some(event) => Widget::from(Directionality::new(
                    TextDirection::Ltr,
                    Text::new(format!(
                        "loading {} / {}",
                        event.cumulative_bytes_loaded,
                        event.expected_total_bytes.unwrap_or_default()
                    )),
                ))
                .with_key(placeholder),
                None => child,
            }
        }),
        None => image,
    };
    Widget::from(image).with_key(key)
}

#[test]
fn each_chunk_schedules_a_frame_and_the_loaded_frame_replaces_progress() {
    let (source, completer) = feed();
    let (image, placeholder) = (GlobalKey::new(), GlobalKey::new());
    let log = Progress::default();
    let mut runtime =
        Runtime::new(scene(&source, image, Some((log.clone(), placeholder)))).unwrap();
    assert!(!has_image(&frame(&mut runtime)));
    assert_eq!(*log.borrow(), [None]);
    assert!(!runtime.frame_requested());
    for bytes in [10, 30] {
        assert!(completer.report_chunk(chunk(bytes)));
        assert!(runtime.frame_requested());
        assert!(!has_image(&frame(&mut runtime)));
        assert!(
            runtime
                .tree()
                .element_with_key(&Key::Global(placeholder))
                .is_some()
        );
    }
    complete(&completer);
    assert!(has_image(&frame(&mut runtime)));
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Global(placeholder))
            .is_none()
    );
    assert_eq!(
        *log.borrow(),
        [None, Some(chunk(10)), Some(chunk(30)), None]
    );
}

#[test]
fn chunks_do_not_schedule_frames_when_no_loading_builder_is_registered() {
    let (stream, publisher) = ImageStream::frame_sequence();
    let source = Feed {
        stream,
        resolves: Rc::default(),
    };
    let mut runtime = Runtime::new(scene(&source, GlobalKey::new(), None)).unwrap();
    assert!(!has_image(&frame(&mut runtime)));
    assert!(!runtime.frame_requested());
    assert!(!source.stream.has_chunk_listeners());

    assert!(publisher.report_chunk(chunk(10)));
    assert!(!runtime.frame_requested());
    assert!(publisher.publish(ImageHandle::from_rgba8(10, 10, vec![255; 400]).unwrap()));
    assert!(runtime.frame_requested());
    assert!(has_image(&frame(&mut runtime)));

    let received = Rc::new(RefCell::new(Vec::new()));
    let _observer = source.stream.listen_chunks({
        let received = received.clone();
        move |event| received.borrow_mut().push(event)
    });
    assert!(publisher.report_chunk(chunk(10)));
    assert_eq!(
        *received.borrow(),
        [chunk(10)],
        "the late event actually reached the stream"
    );
    assert!(!runtime.frame_requested());
    assert!(has_image(&frame(&mut runtime)));
}

#[test]
fn loading_builder_wraps_the_result_of_the_frame_builder() {
    let (source, completer) = feed();
    let (inner, outer) = (GlobalKey::new(), GlobalKey::new());
    let image = Image::provider(source)
        .exclude_from_semantics(true)
        .frame_builder(move |_, child, _, _| {
            Widget::from(Padding::new(EdgeInsets::all(1.), child)).with_key(inner)
        })
        .loading_builder(move |_, child, _| Widget::from(Center::new(child)).with_key(outer));
    let mut runtime = Runtime::new(image.into()).unwrap();
    let assert_structure = |runtime: &Runtime| {
        let tree = runtime.tree();
        let inner = tree.element_with_key(&Key::Global(inner)).unwrap();
        let outer = tree.element_with_key(&Key::Global(outer)).unwrap();
        assert_eq!(tree.parent(inner), Some(outer));
    };
    frame(&mut runtime);
    assert_structure(&runtime);
    completer.report_chunk(chunk(10));
    frame(&mut runtime);
    assert_structure(&runtime);
    complete(&completer);
    assert!(has_image(&frame(&mut runtime)));
    assert_structure(&runtime);
}

fn assert_loading_builder_change(install: bool) {
    let (source, completer) = feed();
    let (image, placeholder) = (GlobalKey::new(), GlobalKey::new());
    let log = Progress::default();
    let builder = |present: bool| present.then(|| (log.clone(), placeholder));
    let mut runtime = Runtime::new(scene(&source, image, builder(!install))).unwrap();
    frame(&mut runtime);
    let mounted = runtime
        .tree()
        .element_with_key(&Key::Global(image))
        .unwrap();

    assert!(completer.report_chunk(chunk(10)));
    assert_eq!(runtime.frame_requested(), !install);
    if !install {
        frame(&mut runtime);
    }
    runtime
        .schedule_update(mounted, scene(&source, image, builder(install)))
        .unwrap();
    frame(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&Key::Global(image)),
        Some(mounted)
    );
    assert_eq!(source.resolves.get(), 1);
    assert_eq!(source.stream.has_chunk_listeners(), install);
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Global(placeholder))
            .is_none()
    );
    if install {
        // Installing the listener does not replay a previously ignored chunk.
        assert_eq!(*log.borrow(), [None]);
    }
    let prior = log.borrow().len();
    assert!(completer.report_chunk(chunk(10)));
    assert_eq!(
        runtime.frame_requested(),
        install,
        "equal chunks are still events"
    );
    if install {
        frame(&mut runtime);
        assert!(
            runtime
                .tree()
                .element_with_key(&Key::Global(placeholder))
                .is_some()
        );
        assert_eq!(log.borrow()[prior], Some(chunk(10)));
    } else {
        assert_eq!(log.borrow().len(), prior);
    }
}

#[test]
fn adding_a_loading_builder_enables_new_progress_on_the_same_stream() {
    assert_loading_builder_change(true);
}

#[test]
fn removing_a_loading_builder_detaches_progress_without_reloading() {
    assert_loading_builder_change(false);
}

#[test]
fn a_later_good_frame_clears_the_error_builder_on_the_same_stream() {
    use incular_widgets::SizedBox;

    let (stream, publisher) = ImageStream::frame_sequence();
    let source = Feed {
        stream,
        resolves: Rc::default(),
    };
    let (failed, framed) = (GlobalKey::new(), GlobalKey::new());
    let errors = Rc::new(RefCell::new(Vec::new()));
    let view = Image::provider(source.clone())
        .exclude_from_semantics(true)
        .frame_builder(move |_, child, _, _| {
            Widget::from(Padding::new(EdgeInsets::all(1.), child)).with_key(framed)
        })
        .error_builder({
            let errors = errors.clone();
            move |_, error| {
                errors.borrow_mut().push(error.clone());
                Widget::from(SizedBox::expand()).with_key(failed)
            }
        });
    let mut runtime = Runtime::new(Center::new(SizedBox::square(50.).child(view)).into()).unwrap();
    let visible =
        |runtime: &Runtime, key| runtime.tree().element_with_key(&Key::Global(key)).is_some();
    let initial = frame(&mut runtime);
    assert!(visible(&runtime, framed));
    assert!(!visible(&runtime, failed) && !has_image(&initial));
    assert!(publisher.report_chunk(chunk(10)));
    assert!(!runtime.frame_requested());
    frame(&mut runtime);
    assert!(visible(&runtime, framed));

    let error = ImageError::Decode("thrown".to_owned());
    assert!(publisher.publish_recoverable_error(error.clone()));
    assert!(runtime.frame_requested());
    let failure = frame(&mut runtime);
    assert!(!has_image(&failure));
    assert!(visible(&runtime, failed));
    assert!(!visible(&runtime, framed));
    assert_eq!(*errors.borrow(), std::slice::from_ref(&error));

    assert!(publisher.publish(ImageHandle::from_rgba8(10, 10, vec![255; 400]).unwrap()));
    assert!(runtime.frame_requested());
    let recovered = frame(&mut runtime);
    assert!(has_image(&recovered));
    assert!(visible(&runtime, framed));
    assert!(!visible(&runtime, failed));
    assert_eq!(
        *errors.borrow(),
        [error],
        "the good frame never calls the error builder"
    );
    assert_eq!(
        source.resolves.get(),
        1,
        "the same provider stream recovered"
    );
}

type FrameLog = Rc<RefCell<Vec<(Option<u32>, bool)>>>;

fn frame_log_view(source: &Feed, log: &FrameLog) -> Widget {
    let log = log.clone();
    Image::provider(source.clone())
        .exclude_from_semantics(true)
        .frame_builder(move |_, child, number, sync| {
            log.borrow_mut().push((number, sync));
            child
        })
        .into()
}

#[test]
fn an_async_frame_builder_starts_without_a_frame_and_counts_coalesced_deliveries() {
    let (stream, publisher) = ImageStream::frame_sequence();
    let source = Feed {
        stream,
        resolves: Rc::default(),
    };
    let log = FrameLog::default();
    let mut runtime = Runtime::new(frame_log_view(&source, &log)).unwrap();
    assert!(!has_image(&frame(&mut runtime)));
    assert_eq!(*log.borrow(), [(None, false)]);

    let decoded = ImageHandle::from_rgba8(10, 10, vec![255; 400]).unwrap();
    assert!(publisher.publish_frame(decoded.clone()));
    assert!(has_image(&frame(&mut runtime)));
    assert_eq!(*log.borrow(), [(None, false), (Some(0), false)]);

    // The display can coalesce changes, but the builder's counter belongs
    // to decoded frame events, not to painting or texture identity.
    assert!(publisher.publish_frame(decoded.clone()));
    assert!(publisher.publish_frame(decoded));
    assert!(has_image(&frame(&mut runtime)));
    assert_eq!(log.borrow().last(), Some(&(Some(2), false)));
}

#[test]
fn a_synchronously_available_frame_keeps_the_flag_across_shared_pixel_frames() {
    let (stream, publisher) = ImageStream::frame_sequence();
    let source = Feed {
        stream,
        resolves: Rc::default(),
    };
    let decoded = ImageHandle::from_rgba8(10, 10, vec![255; 400]).unwrap();
    assert!(publisher.publish_frame(decoded.clone()));
    let log = FrameLog::default();
    let mut runtime = Runtime::new(frame_log_view(&source, &log)).unwrap();
    assert!(has_image(&frame(&mut runtime)));
    assert_eq!(*log.borrow(), [(Some(0), true)]);

    assert!(
        !publisher.publish(decoded.clone()),
        "the deduplicating API is unchanged"
    );
    assert!(!runtime.frame_requested());
    assert!(publisher.publish_frame(decoded));
    assert!(runtime.frame_requested());
    assert!(has_image(&frame(&mut runtime)));
    assert_eq!(*log.borrow(), [(Some(0), true), (Some(1), true)]);
}

#[test]
fn updating_the_frame_builder_keeps_image_state_and_uses_the_new_wrapper() {
    let (source, completer) = feed();
    let (image, center, padding) = (GlobalKey::new(), GlobalKey::new(), GlobalKey::new());
    let initial = Image::provider(source.clone())
        .frame_builder(move |_, child, _, _| Widget::from(Center::new(child)).with_key(center));
    let mut runtime = Runtime::new(Widget::from(initial).with_key(image)).unwrap();
    frame(&mut runtime);
    let mounted = runtime
        .tree()
        .element_with_key(&Key::Global(image))
        .unwrap();
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Global(center))
            .is_some()
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Global(padding))
            .is_none()
    );

    let next = Image::provider(source.clone()).frame_builder(move |_, child, _, _| {
        Widget::from(Padding::new(EdgeInsets::all(1.), child)).with_key(padding)
    });
    runtime
        .schedule_update(mounted, Widget::from(next).with_key(image))
        .unwrap();
    frame(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&Key::Global(image)),
        Some(mounted)
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Global(center))
            .is_none()
    );
    assert!(
        runtime
            .tree()
            .element_with_key(&Key::Global(padding))
            .is_some()
    );
    assert_eq!(source.resolves.get(), 1);
    complete(&completer);
    assert!(has_image(&frame(&mut runtime)));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FailurePhase {
    SourceKey,
    Load,
}

#[derive(Clone, Debug)]
struct FailingProvider {
    phase: FailurePhase,
    calls: Rc<Cell<[u32; 2]>>,
}

impl PartialEq for FailingProvider {
    fn eq(&self, other: &Self) -> bool {
        self.phase == other.phase && Rc::ptr_eq(&self.calls, &other.calls)
    }
}

impl Eq for FailingProvider {}

impl ImageProvider for FailingProvider {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        let [keys, loads] = self.calls.get();
        self.calls.set([keys, loads + 1]);
        Err(ImageError::Provider("threw".to_owned()))
    }

    fn resolve(&self, _: &ImageConfiguration) -> ImageStream {
        let provider = self.clone();
        ImageStream::from_source_key_callback(
            |finish| {
                let [keys, loads] = self.calls.get();
                self.calls.set([keys + 1, loads]);
                finish(match self.phase {
                    FailurePhase::SourceKey => Err(ImageError::Provider("threw".to_owned())),
                    FailurePhase::Load => Ok(7u32),
                });
            },
            move |key| {
                assert_eq!(key, 7);
                ImageStream::from_result(provider.load())
            },
        )
    }
}

#[test]
fn key_and_load_failures_reach_the_mounted_error_builder_without_a_framework_report() {
    use incular_core::FlutterError;

    for (phase, expected_calls) in [
        (FailurePhase::SourceKey, [1, 0]),
        (FailurePhase::Load, [1, 1]),
    ] {
        let calls = Rc::new(Cell::new([0, 0]));
        let observed = Rc::new(RefCell::new(Vec::new()));
        let reported = Rc::new(RefCell::new(Vec::new()));
        let fallback = GlobalKey::new();
        FlutterError::with_error_handler(
            {
                let reported = reported.clone();
                move |details| reported.borrow_mut().push(details.summary().to_string())
            },
            || {
                let widget = Image::provider(FailingProvider {
                    phase,
                    calls: calls.clone(),
                })
                .error_builder({
                    let observed = observed.clone();
                    move |_, error| {
                        observed
                            .borrow_mut()
                            .push((error.clone(), error.to_string()));
                        Widget::from(incular_widgets::SizedBox::expand()).with_key(fallback)
                    }
                });
                let mut runtime = Runtime::new(widget.into()).unwrap();
                for _ in 0..2 {
                    assert!(!has_image(&frame(&mut runtime)));
                }
                let element = runtime
                    .tree()
                    .element_with_key(&Key::Global(fallback))
                    .expect("error builder's widget is mounted");
                assert_eq!(
                    runtime.tree().element_layout_size(element),
                    Some(Size::new(240., 160.))
                );
            },
        );
        assert_eq!(
            *observed.borrow(),
            [(ImageError::Provider("threw".to_owned()), "threw".to_owned())]
        );
        assert!(reported.borrow().is_empty());
        assert_eq!(calls.get(), expected_calls, "{phase:?}");
    }
}

#[cfg(debug_assertions)]
#[test]
fn an_unhandled_load_error_reaches_the_framework_reporter_once() {
    use incular_core::FlutterError;

    let calls = Rc::new(Cell::new([0, 0]));
    let reported = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reported = reported.clone();
            move |details| reported.borrow_mut().push(details.summary().to_string())
        },
        || {
            let widget = Image::provider(FailingProvider {
                phase: FailurePhase::Load,
                calls: calls.clone(),
            });
            let mut runtime = Runtime::new(widget.into()).unwrap();
            for _ in 0..3 {
                assert!(!has_image(&frame(&mut runtime)));
            }
        },
    );
    assert_eq!(*reported.borrow(), ["threw"]);
    assert_eq!(calls.get(), [1, 1]);
}

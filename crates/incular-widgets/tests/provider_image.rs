//! Flutter's `Image(image: provider)` (`widgets/image.dart` `_ImageState`,
//! paint-012): the image follows its provider's stream through loading,
//! ready and failed states, with the frame, loading and error builders and
//! gapless playback.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_image::{ImageError, ImageHandle};
use incular_widgets::internal::{ElementId, Key, WidgetTree};
use incular_widgets::{
    Image, ImageChunkEvent, ImageConfiguration, ImageProvider, ImageStream, ImageStreamCompleter,
    Widget,
};

/// A provider that loads synchronously through the default `resolve`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Immediate(ImageHandle);

impl ImageProvider for Immediate {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        Ok(self.0.clone())
    }
}

/// A provider whose stream the test completes, counting its resolutions.
#[derive(Clone, Debug)]
struct Deferred {
    id: u32,
    stream: ImageStream,
    resolutions: Rc<Cell<u32>>,
}

impl PartialEq for Deferred {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Deferred {}

impl ImageProvider for Deferred {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        Err(ImageError::Io("deferred providers resolve a stream".into()))
    }

    fn resolve(&self, _: &ImageConfiguration) -> ImageStream {
        self.resolutions.set(self.resolutions.get() + 1);
        self.stream.clone()
    }
}

fn deferred(id: u32) -> (Deferred, ImageStreamCompleter) {
    let (stream, completer) = ImageStream::loading();
    let provider = Deferred {
        id,
        stream,
        resolutions: Rc::default(),
    };
    (provider, completer)
}

/// An opaque `width` x `height` image.
fn pixels(width: u32, height: u32) -> ImageHandle {
    let len = usize::try_from(width * height * 4).expect("small image");
    ImageHandle::from_rgba8(width, height, vec![255; len]).expect("image")
}

/// The `(frame, was_synchronously_loaded)` pairs a frame builder saw.
type FrameLog = Rc<RefCell<Vec<(Option<u32>, bool)>>>;

struct Harness {
    tree: WidgetTree,
    root: ElementId,
}

impl Harness {
    fn new(widget: impl Into<Widget>) -> Self {
        let mut tree = WidgetTree::new();
        let root = tree.mount(widget.into()).expect("mount");
        let mut harness = Self { tree, root };
        harness.layout();
        harness
    }

    fn layout(&mut self) {
        self.tree
            .layout(Constraints::loose(Size::new(200., 200.)))
            .expect("layout");
    }

    fn update(&mut self, widget: impl Into<Widget>) {
        self.tree.update(self.root, widget.into()).expect("update");
        self.layout();
    }

    fn size(&self) -> Size {
        self.tree.element_bounds(self.root).expect("bounds").size
    }
}

#[test]
fn a_loading_image_is_an_empty_box_until_its_stream_completes() {
    let (provider, completer) = deferred(1);
    let mut harness = Harness::new(Image::provider(provider).width(30.));
    // Flutter's `RawImage` with no image: the explicit width, the smallest
    // height.
    assert_eq!(harness.size(), Size::new(30., 0.));
    assert!(completer.complete(pixels(30, 12)));
    assert!(harness.tree.has_dirty_dependencies());
    harness.layout();
    assert_eq!(harness.size(), Size::new(30., 12.));
}

#[test]
fn the_loading_builder_sees_each_chunk_and_none_once_loaded() {
    let (provider, completer) = deferred(1);
    let seen: Rc<RefCell<Vec<Option<ImageChunkEvent>>>> = Rc::default();
    let image = Image::provider(provider).loading_builder({
        let seen = seen.clone();
        move |_, child, progress| {
            seen.borrow_mut().push(progress);
            child
        }
    });
    let mut harness = Harness::new(image);
    let chunk = ImageChunkEvent::new(5, Some(20));
    completer.report_chunk(chunk);
    harness.layout();
    completer.complete(pixels(4, 4));
    harness.layout();
    assert_eq!(*seen.borrow(), [None, Some(chunk), None]);
}

#[test]
fn the_frame_builder_reports_the_first_frame_and_synchronous_loads() {
    let frames: FrameLog = Rc::default();
    let record = |frames: &FrameLog| {
        let frames = frames.clone();
        move |_: &incular_widgets::BuildContext<'_>, child: Widget, frame, synchronous| {
            frames.borrow_mut().push((frame, synchronous));
            child
        }
    };

    let (provider, completer) = deferred(1);
    let mut harness = Harness::new(Image::provider(provider).frame_builder(record(&frames)));
    completer.complete(pixels(4, 4));
    harness.layout();
    assert_eq!(*frames.borrow(), [(None, false), (Some(0), false)]);

    // A provider that loads synchronously is ready on the first build.
    frames.borrow_mut().clear();
    let harness =
        Harness::new(Image::provider(Immediate(pixels(3, 2))).frame_builder(record(&frames)));
    assert_eq!(*frames.borrow(), [(Some(0), true)]);
    assert_eq!(harness.size(), Size::new(3., 2.));
}

#[test]
fn a_failure_shows_the_error_builder() {
    let (provider, completer) = deferred(1);
    let errors: Rc<RefCell<Vec<ImageError>>> = Rc::default();
    let image = Image::provider(provider).error_builder({
        let errors = errors.clone();
        move |_, error: &ImageError| {
            errors.borrow_mut().push(error.clone());
            Widget::box_(Size::new(9., 9.), Color::WHITE)
        }
    });
    let mut harness = Harness::new(image);
    completer.fail(ImageError::Decode("bad bytes".into()));
    harness.layout();
    assert_eq!(harness.size(), Size::new(9., 9.));
    assert_eq!(*errors.borrow(), [ImageError::Decode("bad bytes".into())]);
}

#[test]
fn a_failure_without_an_error_builder_uses_the_debug_placeholder_or_empty_release_box() {
    use incular_rendering::PaintCommand;
    let (provider, completer) = deferred(1);
    let mut harness = Harness::new(Image::provider(provider).width(10.).height(6.));
    let reports = Rc::new(RefCell::new(Vec::new()));
    incular_core::FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| reports.borrow_mut().push(details.to_string())
        },
        || {
            completer.fail(ImageError::InvalidDimensions);
            harness.layout();
        },
    );
    if cfg!(debug_assertions) {
        assert_eq!(reports.borrow().len(), 1);
        assert!(reports.borrow()[0].contains("invalid image dimensions"));
        assert!(harness.tree.paint().expanded().commands().iter().any(|command| {
            matches!(command, PaintCommand::StrokePath { brush: incular_rendering::Brush::Solid(color), .. }
                if *color == Color::rgba(141, 2, 31, 207))
        }));
    } else {
        assert!(reports.borrow().is_empty());
        assert_eq!(harness.size(), Size::new(10., 6.));
    }
}

#[test]
fn gapless_playback_keeps_the_old_image_while_a_new_provider_loads() {
    let (first, first_done) = deferred(1);
    first_done.complete(pixels(20, 10));
    let mut harness = Harness::new(Image::provider(first.clone()).gapless_playback(true));
    assert_eq!(harness.size(), Size::new(20., 10.));

    let (second, second_done) = deferred(2);
    harness.update(Image::provider(second).gapless_playback(true));
    assert_eq!(harness.size(), Size::new(20., 10.), "the old image stays");
    second_done.complete(pixels(8, 8));
    harness.layout();
    assert_eq!(harness.size(), Size::new(8., 8.));

    // Without gapless playback a new provider empties the box at once.
    let (third, _third_done) = deferred(3);
    harness.update(Image::provider(third));
    assert_eq!(harness.size(), Size::ZERO);
}

#[test]
fn an_equal_provider_keeps_its_stream() {
    let (provider, completer) = deferred(1);
    let resolutions = provider.resolutions.clone();
    let mut harness = Harness::new(Image::provider(provider.clone()));
    harness.update(Image::provider(provider.clone()));
    harness.update(Image::provider(provider));
    assert_eq!(resolutions.get(), 1);
    completer.complete(pixels(2, 2));
    harness.layout();
    assert_eq!(harness.size(), Size::new(2., 2.));
}

#[test]
fn a_semantic_label_describes_the_image() {
    let (provider, completer) = deferred(1);
    completer.complete(pixels(4, 4));
    let mut harness = Harness::new(Image::provider(provider).semantic_label("A cat"));
    harness.tree.update_semantics();
    let node = harness
        .tree
        .semantics()
        .iter()
        .map(|(_, node)| node)
        .find(|node| node.label.as_deref() == Some("A cat"))
        .expect("labelled image");
    assert_eq!(node.role, incular_semantics::SemanticRole::Image);
    harness.layout();
}

#[test]
fn updating_memory_image_density_reflows_without_replacing_the_source_pixels() {
    use incular_image::MemoryImage;
    use incular_rendering::PaintCommand;

    let encoded: &[u8] = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/decode_cache_8x8.png"
    );
    let provider = MemoryImage::new(encoded);
    let mut harness = Harness::new(Image::provider(provider.clone()));
    assert_eq!(harness.size(), Size::new(8., 8.));
    let painted = |tree: &mut WidgetTree| {
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .find_map(|cmd| match cmd {
                PaintCommand::Image {
                    destination, image, ..
                } => Some((destination.size, image.id())),
                _ => None,
            })
            .expect("provider paints a decoded image")
    };
    let original = painted(&mut harness.tree);
    assert_eq!(original.0, Size::new(8., 8.));

    harness.update(Image::provider(provider.scale(2.)));
    assert_eq!(harness.size(), Size::new(4., 4.));
    assert_eq!(painted(&mut harness.tree), (Size::new(4., 4.), original.1));
}

fn fail_after_image_widget_is_removed(had_builder: bool, remove_builder_first: bool) {
    use incular_widgets::Center;

    let (provider, completer) = deferred(1);
    let reports: Rc<RefCell<Vec<ImageError>>> = Rc::default();
    completer.set_unhandled_error_reporter({
        let reports = reports.clone();
        move |error, _| reports.borrow_mut().push(error)
    });
    let image = Image::provider(provider.clone());
    let mut harness = Harness::new(Center::new(if had_builder {
        image.error_builder(|_, _: &ImageError| -> Widget {
            panic!("the disposed image cannot rebuild")
        })
    } else {
        image
    }));
    assert!(reports.borrow().is_empty());
    assert_eq!(provider.resolutions.get(), 1);
    if remove_builder_first {
        harness.update(Center::new(Image::provider(provider.clone())));
        assert_eq!(
            provider.resolutions.get(),
            1,
            "same source remains resolved"
        );
    }
    harness.update(Center::new(Widget::box_(Size::ZERO, Color::TRANSPARENT)));
    let failure = ImageError::Io("Network failed".into());
    assert!(completer.fail(failure.clone()));
    harness.layout();
    let expected = if had_builder { vec![] } else { vec![failure] };
    assert_eq!(reports.take(), expected);
}

#[test]
fn an_error_builder_suppresses_late_reporting_after_the_widget_is_disposed() {
    fail_after_image_widget_is_removed(true, false);
}

#[test]
fn removing_the_error_builder_does_not_reenable_late_reporting() {
    fail_after_image_widget_is_removed(true, true);
}

#[test]
fn an_image_without_an_error_builder_does_not_suppress_the_provider_report() {
    fail_after_image_widget_is_removed(false, false);
}

fn painted_images(tree: &mut WidgetTree) -> Vec<ImageHandle> {
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            incular_rendering::PaintCommand::Image { image, .. } => Some(image.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn no_image_paint_or_layout_growth_when_a_provider_completes_at_zero_area() {
    use incular_widgets::{Center, GlobalKey, SizedBox};

    let key = GlobalKey::new();
    let (provider, completer) = deferred(1);
    let image = Widget::from(Image::provider(provider)).with_key(key);
    let mut harness = Harness::new(Center::new(SizedBox::shrink().child(image)));
    let element = harness.tree.element_with_key(&Key::Global(key)).unwrap();
    let size = |harness: &Harness| harness.tree.element_bounds(element).unwrap().size;
    assert_eq!(size(&harness), Size::ZERO);
    assert!(painted_images(&mut harness.tree).is_empty());

    assert!(completer.complete(pixels(10, 10)));
    harness.layout();
    assert_eq!(size(&harness), Size::ZERO);
    assert!(painted_images(&mut harness.tree).is_empty());
    incular_image::clear_shared_memory_image_cache();
    harness.layout();
    assert_eq!(size(&harness), Size::ZERO);
    assert!(painted_images(&mut harness.tree).is_empty());
}

fn assert_provider_swap_paint(direct_key: bool, gapless: bool) {
    use incular_widgets::{GlobalKey, SizedBox};

    let key = GlobalKey::new();
    let mount = |provider| {
        let image = Widget::from(
            Image::provider(provider)
                .gapless_playback(gapless)
                .exclude_from_semantics(true),
        );
        if direct_key {
            image.with_key(key)
        } else {
            Widget::from(SizedBox::new().child(image)).with_key(key)
        }
    };

    let (first, first_completion) = deferred(1);
    let (second, second_completion) = deferred(2);
    let mut harness = Harness::new(mount(first));
    let element = harness.tree.element_with_key(&Key::Global(key)).unwrap();
    assert!(painted_images(&mut harness.tree).is_empty());

    let first_image = pixels(10, 10);
    assert!(first_completion.complete(first_image.clone()));
    harness.layout();
    assert_eq!(
        painted_images(&mut harness.tree),
        std::slice::from_ref(&first_image)
    );

    harness.update(mount(second));
    assert_eq!(
        harness.tree.element_with_key(&Key::Global(key)),
        Some(element)
    );
    let pending = painted_images(&mut harness.tree);
    if gapless {
        assert_eq!(pending, [first_image]);
    } else {
        assert!(pending.is_empty(), "must not paint the previous provider");
    }

    let second_image = pixels(14, 8);
    assert!(second_completion.complete(second_image.clone()));
    harness.layout();
    assert_eq!(painted_images(&mut harness.tree), [second_image]);
}

#[test]
fn parent_key_provider_swap_clears_the_previous_frame_by_default() {
    assert_provider_swap_paint(false, false);
}

#[test]
fn parent_key_gapless_provider_swap_keeps_the_previous_frame() {
    assert_provider_swap_paint(false, true);
}

#[test]
fn directly_keyed_provider_swap_clears_the_previous_frame_by_default() {
    assert_provider_swap_paint(true, false);
}

#[test]
fn directly_keyed_gapless_provider_swap_keeps_the_previous_frame() {
    assert_provider_swap_paint(true, true);
}

#[test]
fn a_pending_labelled_image_has_its_explicit_bounds_and_direction_in_semantics() {
    use incular_core::{Offset, Rect};
    use incular_widgets::{Directionality, Row, TextDirection};

    let (provider, completer) = deferred(1);
    let image = Image::provider(provider)
        .width(100.)
        .height(100.)
        .semantic_label("test");
    let mut harness = Harness::new(Directionality::new(TextDirection::Ltr, Row::new([image])));
    let check = |harness: &mut Harness| {
        harness.tree.update_semantics();
        let images: Vec<_> = harness
            .tree
            .semantics()
            .iter()
            .filter(|(_, node)| node.role == incular_semantics::SemanticRole::Image)
            .collect();
        assert_eq!(images.len(), 1);
        let (id, node) = images[0];
        assert_eq!(node.label.as_deref(), Some("test"));
        assert_eq!(
            node.bounds,
            Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.))
        );
        assert_eq!(node.state.text_direction, Some(TextDirection::Ltr));
        id
    };
    let pending = check(&mut harness);
    assert!(completer.complete(pixels(10, 10)));
    harness.layout();
    assert_eq!(
        check(&mut harness),
        pending,
        "the semantic image is retained across decode"
    );
}

#[test]
fn an_excluded_image_paints_without_adding_an_accessibility_node() {
    use incular_widgets::{Directionality, TextDirection};

    let (provider, completer) = deferred(1);
    let image = Image::provider(provider)
        .width(100.)
        .height(100.)
        .semantic_label("must not be exposed")
        .exclude_from_semantics(true);
    let mut harness = Harness::new(Directionality::new(TextDirection::Ltr, image));
    let check = |harness: &mut Harness| {
        harness.tree.update_semantics();
        let semantics = harness.tree.semantics();
        assert!(semantics.iter().all(|(_, node)| {
            node.role != incular_semantics::SemanticRole::Image && node.label.is_none()
        }));
    };
    check(&mut harness);
    assert!(completer.complete(pixels(10, 10)));
    harness.layout();
    assert_eq!(painted_images(&mut harness.tree).len(), 1);
    check(&mut harness);
}

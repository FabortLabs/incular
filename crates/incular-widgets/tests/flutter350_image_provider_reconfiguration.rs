use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::Size;
use incular_image::{ImageHandle, ImageId};
use incular_rendering::PaintCommand;
use incular_widgets::{
    Image, ImageConfiguration, ImageProvider, ImageStream, SizedBox, Stack, Widget,
    internal::WidgetTree,
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Provider(ImageStream);

impl ImageProvider for Provider {
    fn load(&self) -> Result<ImageHandle, incular_image::ImageError> {
        panic!("test mounts the actual stream")
    }

    fn resolve(&self, _: &ImageConfiguration) -> ImageStream {
        self.0.clone()
    }
}

fn bitmap(width: u32, height: u32, color: u8) -> ImageHandle {
    ImageHandle::from_rgba8(
        width,
        height,
        [color, 0, 0, 255].repeat((width * height) as usize),
    )
    .unwrap()
}

fn paints(tree: &mut WidgetTree) -> Vec<(ImageId, Size, u8)> {
    tree.layout(Constraints::loose(Size::new(200., 200.)))
        .unwrap();
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Image {
                image, destination, ..
            } => Some((image.id(), destination.size, image.decoded().pixels()[0])),
            _ => None,
        })
        .collect()
}

#[test]
fn changing_to_a_completed_provider_does_not_show_an_empty_or_old_frame() {
    let (pending, complete) = ImageStream::loading();
    let first = bitmap(10, 10, 10);
    let second = bitmap(100, 100, 55);
    let mut tree = WidgetTree::new();
    let widget = |stream| {
        Image::provider(Provider(stream))
            .exclude_from_semantics(true)
            .into()
    };
    let root = tree.mount(widget(pending)).unwrap();
    assert!(paints(&mut tree).is_empty());
    assert!(complete.complete(first.clone()));
    assert_eq!(paints(&mut tree), [(first.id(), Size::new(10., 10.), 10)]);
    tree.update(root, widget(ImageStream::ready(second.clone())))
        .unwrap();
    assert_eq!(
        paints(&mut tree),
        [(second.id(), Size::new(100., 100.), 55)]
    );
}

#[test]
fn swapping_two_ready_providers_updates_paint_pixels_and_unkeyed_slot_dimensions() {
    let (a, b) = (bitmap(10, 10, 11), bitmap(10, 10, 22));
    let first: Widget = Image::provider(Provider(ImageStream::ready(a.clone())))
        .width(10.)
        .into();
    let second: Widget = Image::provider(Provider(ImageStream::ready(b.clone())))
        .width(20.)
        .into();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Stack::new([first.clone(), second.clone()]).into())
        .unwrap();
    assert_eq!(
        paints(&mut tree),
        [
            (a.id(), Size::new(10., 10.), 11),
            (b.id(), Size::new(10., 10.), 22)
        ]
    );
    let slots = tree.children(root).unwrap().to_vec();
    assert_eq!(
        tree.element_layout_size(slots[0]),
        Some(Size::new(10., 10.))
    );
    assert_eq!(
        tree.element_layout_size(slots[1]),
        Some(Size::new(20., 20.))
    );
    tree.update(root, Stack::new([second, first]).into())
        .unwrap();
    assert_eq!(
        paints(&mut tree),
        [
            (b.id(), Size::new(10., 10.), 22),
            (a.id(), Size::new(10., 10.), 11)
        ]
    );
    assert_eq!(tree.children(root), Some(slots.as_slice()));
    assert_eq!(
        tree.element_layout_size(slots[0]),
        Some(Size::new(20., 20.))
    );
    assert_eq!(
        tree.element_layout_size(slots[1]),
        Some(Size::new(10., 10.))
    );
}

#[test]
fn rekeying_the_nested_frame_child_and_replacing_the_source_does_not_use_stale_pixels() {
    let revision = Rc::new(Cell::new(0_u64));
    let seen = Rc::new(RefCell::new(Vec::new()));
    let view = |source: Provider| {
        let revision = revision.clone();
        let seen = seen.clone();
        Image::provider(source)
            .frame_builder(move |_, child, frame, _| {
                if let Some(frame) = frame {
                    seen.borrow_mut().push(frame);
                }
                let revision = revision.clone();
                Widget::stateful_layout_builder(revision.clone(), move |_, _| {
                    child.clone().with_key(revision.get())
                })
            })
            .into()
    };
    let (first, complete_first) = ImageStream::loading();
    let (second, complete_second) = ImageStream::loading();
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(Provider(first))).unwrap();
    assert!(paints(&mut tree).is_empty());
    let a = bitmap(10, 10, 33);
    assert!(complete_first.complete(a.clone()));
    assert_eq!(paints(&mut tree), [(a.id(), Size::new(10., 10.), 33)]);
    revision.set(1);
    tree.update(root, view(Provider(second))).unwrap();
    let b = bitmap(100, 100, 66);
    assert!(complete_second.complete(b.clone()));
    assert_eq!(paints(&mut tree), [(b.id(), Size::new(100., 100.), 66)]);
    assert_eq!(*seen.borrow(), [0, 0]);
}

#[test]
fn unmount_and_external_stream_release_reclaim_the_actual_decoded_image() {
    use incular_image::live_image_stats;
    let baseline = live_image_stats();
    let source = ImageStream::ready(bitmap(10, 10, 44));
    let mut tree = WidgetTree::new();
    tree.mount(Image::provider(Provider(source.clone())).into())
        .unwrap();
    assert_eq!(paints(&mut tree).len(), 1);
    assert_eq!(live_image_stats().images, baseline.images + 1);
    assert_eq!(source.live_listener_count(), 1);
    tree.mount(SizedBox::new().into()).unwrap();
    assert!(paints(&mut tree).is_empty());
    assert_eq!(source.live_listener_count(), 0);
    assert_eq!(live_image_stats().images, baseline.images + 1);
    drop(source);
    assert_eq!(live_image_stats(), baseline);
}

type FrameCalls = Rc<RefCell<Vec<(Option<u32>, bool)>>>;

fn with_frames(source: ImageStream, observed: &FrameCalls) -> incular_widgets::ProviderImage {
    let observed = observed.clone();
    Image::provider(Provider(source)).frame_builder(move |_, child, frame, synchronous| {
        observed.borrow_mut().push((frame, synchronous));
        child
    })
}

#[test]
fn initial_pending_load_rebuilds_the_frame_builder_exactly_once_on_completion() {
    let (stream, publish) = ImageStream::frame_sequence();
    let frames = FrameCalls::default();
    let mut tree = WidgetTree::new();
    tree.mount(with_frames(stream, &frames).into()).unwrap();
    for _ in 0..2 {
        assert!(paints(&mut tree).is_empty());
        assert_eq!(*frames.borrow(), [(None, false)]);
    }
    let first = bitmap(1, 1, 38);
    assert!(publish.publish_frame(first.clone()));
    for _ in 0..2 {
        assert_eq!(paints(&mut tree), [(first.id(), Size::new(1., 1.), 38)]);
        assert_eq!(*frames.borrow(), [(None, false), (Some(0), false)]);
    }
}

#[test]
fn a_warm_stream_reports_frame_zero_on_mount_and_does_not_rebuild_idle() {
    let (stream, publish) = ImageStream::frame_sequence();
    let frames = FrameCalls::default();
    let first = bitmap(1, 1, 72);
    assert!(publish.publish_frame(first.clone()));
    let mut tree = WidgetTree::new();
    tree.mount(with_frames(stream, &frames).into()).unwrap();
    for _ in 0..2 {
        assert_eq!(paints(&mut tree), [(first.id(), Size::new(1., 1.), 72)]);
        assert_eq!(*frames.borrow(), [(Some(0), true)]);
    }
}

#[test]
fn replacing_a_pending_provider_unsubscribes_its_image_frames() {
    let (old, publish_old) = ImageStream::frame_sequence();
    let (new, publish_new) = ImageStream::frame_sequence();
    let frames = FrameCalls::default();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(with_frames(old.clone(), &frames).into())
        .unwrap();
    assert!(paints(&mut tree).is_empty());
    assert_eq!(old.live_listener_count(), 1);
    tree.update(
        root,
        with_frames(new.clone(), &frames)
            .exclude_from_semantics(true)
            .into(),
    )
    .unwrap();
    assert!(paints(&mut tree).is_empty());
    assert_eq!(old.live_listener_count(), 0);
    assert_eq!(new.live_listener_count(), 1);
    let builds = frames.borrow().len();
    assert!(publish_old.publish_frame(bitmap(10, 10, 11)));
    assert!(!tree.has_dirty_dependencies());
    assert!(paints(&mut tree).is_empty());
    assert_eq!(frames.borrow().len(), builds);
    let replacement = bitmap(10, 10, 22);
    assert!(publish_new.publish_frame(replacement.clone()));
    assert_eq!(
        paints(&mut tree),
        [(replacement.id(), Size::new(10., 10.), 22)]
    );
    assert_eq!(frames.borrow().last(), Some(&(Some(0), false)));
}

#[test]
fn a_replaced_source_cannot_invoke_its_old_error_builder_or_the_active_one() {
    let (old, old_completer) = ImageStream::loading();
    let (new, new_completer) = ImageStream::loading();
    let old_calls = Rc::new(Cell::new(0));
    let new_calls = Rc::new(Cell::new(0));
    let view = |source: ImageStream, seen: &Rc<Cell<u32>>| -> Widget {
        let seen = seen.clone();
        Image::provider(Provider(source))
            .error_builder(move |_, _| {
                seen.set(seen.get() + 1);
                SizedBox::new()
            })
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(view(old.clone(), &old_calls)).unwrap();
    assert!(paints(&mut tree).is_empty());
    assert_eq!(old.live_listener_count(), 1);
    tree.update(root, view(new.clone(), &new_calls)).unwrap();
    assert!(paints(&mut tree).is_empty());
    assert_eq!(old.live_listener_count(), 0);
    assert_eq!(new.live_listener_count(), 1);
    assert!(old_completer.fail(incular_image::ImageError::Io("old".into())));
    assert!(!tree.has_dirty_dependencies());
    assert!(paints(&mut tree).is_empty());
    assert_eq!((old_calls.get(), new_calls.get()), (0, 0));
    assert!(new_completer.fail(incular_image::ImageError::Io("new".into())));
    assert!(paints(&mut tree).is_empty());
    assert_eq!((old_calls.get(), new_calls.get()), (0, 1));
}

fn scoped_image(image: incular_widgets::ProviderImage, ticker: bool, paused: bool) -> Widget {
    use incular_widgets::{MediaQuery, MediaQueryData, TickerMode};
    if ticker {
        TickerMode::new(!paused, image).into()
    } else {
        MediaQuery::new(
            MediaQueryData {
                reduced_motion: paused,
                ..Default::default()
            },
            image,
        )
        .into()
    }
}

fn paint_byte(tree: &mut WidgetTree) -> Option<u8> {
    let painted = paints(tree);
    assert!(painted.len() <= 1);
    painted.first().map(|(_, _, byte)| *byte)
}

#[test]
fn swapping_active_sources_and_toggling_animation_restarts_frame_numbering() {
    for ticker in [true, false] {
        let (a, input_a) = ImageStream::frame_sequence();
        let (b, input_b) = ImageStream::frame_sequence();
        let (seen_a, seen_b) = (FrameCalls::default(), FrameCalls::default());
        let scene = |second, paused| {
            scoped_image(
                if second {
                    with_frames(b.clone(), &seen_b)
                } else {
                    with_frames(a.clone(), &seen_a)
                },
                ticker,
                paused,
            )
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(false, false)).unwrap();
        let check = |tree: &mut WidgetTree, pixel, frame_a, frame_b, builds| {
            assert_eq!(paint_byte(tree), pixel);
            assert_eq!(seen_a.borrow().last().and_then(|entry| entry.0), frame_a);
            assert_eq!(seen_b.borrow().last().and_then(|entry| entry.0), frame_b);
            assert_eq!(seen_a.borrow().len() + seen_b.borrow().len(), builds);
        };
        for _ in 0..2 {
            check(&mut tree, None, None, None, 1);
        }
        assert!(input_a.publish_frame(bitmap(1, 1, 10)));
        for _ in 0..2 {
            check(&mut tree, Some(10), Some(0), None, 2);
        }
        tree.update(root, scene(true, false)).unwrap();
        check(&mut tree, None, Some(0), None, 3);
        assert!(input_a.publish_frame(bitmap(1, 1, 11)));
        check(&mut tree, None, Some(0), None, 3);
        assert!(input_b.publish_frame(bitmap(1, 1, 21)));
        check(&mut tree, Some(21), Some(0), Some(0), 4);
        tree.update(root, scene(true, true)).unwrap();
        check(&mut tree, Some(21), Some(0), Some(0), 5);
        assert!(input_a.publish_frame(bitmap(1, 1, 12)));
        assert!(input_b.publish_frame(bitmap(1, 1, 22)));
        check(&mut tree, Some(21), Some(0), Some(0), 5);
        tree.update(root, scene(false, true)).unwrap();
        check(&mut tree, Some(12), Some(0), Some(0), 6);
        tree.update(root, scene(false, false)).unwrap();
        check(&mut tree, Some(12), Some(1), Some(0), 7);
        assert!(input_a.publish_frame(bitmap(1, 1, 13)));
        check(&mut tree, Some(13), Some(2), Some(0), 8);
        assert!(input_a.publish_frame(bitmap(1, 1, 14)));
        check(&mut tree, Some(14), Some(3), Some(0), 9);
    }
}

#[test]
fn replacing_a_muted_source_shows_its_existing_frame_without_staying_subscribed() {
    for ticker in [true, false] {
        let (a, input_a) = ImageStream::frame_sequence();
        let (b, input_b) = ImageStream::frame_sequence();
        let (seen_a, seen_b) = (FrameCalls::default(), FrameCalls::default());
        let scene = |second| {
            scoped_image(
                if second {
                    with_frames(b.clone(), &seen_b)
                } else {
                    with_frames(a.clone(), &seen_a)
                },
                ticker,
                true,
            )
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(false)).unwrap();
        assert_eq!(paint_byte(&mut tree), None);
        assert_eq!(paint_byte(&mut tree), None);
        assert_eq!(seen_a.borrow().len(), 1);
        assert!(input_a.publish_frame(bitmap(1, 1, 10)));
        assert_eq!(paint_byte(&mut tree), Some(10));
        assert!(input_b.publish_frame(bitmap(1, 1, 20)));
        assert_eq!(paint_byte(&mut tree), Some(10));
        assert!(input_a.publish_frame(bitmap(1, 1, 11)));
        assert!(input_b.publish_frame(bitmap(1, 1, 21)));
        assert_eq!(paint_byte(&mut tree), Some(10));
        assert_eq!(seen_a.borrow().len(), 2);
        assert!(seen_b.borrow().is_empty());

        for (second, color, count) in [(true, 21, 3), (false, 11, 4), (true, 21, 5)] {
            tree.update(root, scene(second)).unwrap();
            assert_eq!(paint_byte(&mut tree), Some(color));
            assert_eq!(seen_a.borrow().len() + seen_b.borrow().len(), count);
            assert_eq!((a.live_listener_count(), b.live_listener_count()), (0, 0));
        }
        assert!(input_a.publish_frame(bitmap(1, 1, 12)));
        assert!(input_b.publish_frame(bitmap(1, 1, 22)));
        assert_eq!(paint_byte(&mut tree), Some(21));
        assert_eq!(seen_a.borrow().len() + seen_b.borrow().len(), 5);
        for (second, color, count) in [(false, 12, 6), (true, 22, 7)] {
            tree.update(root, scene(second)).unwrap();
            assert_eq!(paint_byte(&mut tree), Some(color));
            assert_eq!(seen_a.borrow().len() + seen_b.borrow().len(), count);
            assert_eq!((a.live_listener_count(), b.live_listener_count()), (0, 0));
        }
        assert_eq!(seen_a.borrow().last(), Some(&(Some(0), true)));
        assert_eq!(seen_b.borrow().last(), Some(&(Some(0), true)));
    }
}

#[test]
fn muted_and_active_source_swaps_do_not_retain_released_decoded_resources() {
    use incular_image::live_image_stats;
    for ticker in [true, false] {
        let before = live_image_stats();
        let a = ImageStream::ready(bitmap(1, 1, 10));
        let b = ImageStream::ready(bitmap(1, 1, 20));
        let scene = |second, paused| {
            let stream = if second { b.clone() } else { a.clone() };
            scoped_image(Image::provider(Provider(stream)), ticker, paused)
        };
        let mut tree = WidgetTree::new();
        let root = tree.mount(scene(false, false)).unwrap();
        assert_eq!(paint_byte(&mut tree), Some(10));
        assert_eq!((a.live_listener_count(), b.live_listener_count()), (1, 0));
        for (second, paused, color, count) in [
            (true, false, 20, (0, 1)),
            (true, true, 20, (0, 0)),
            (false, true, 10, (0, 0)),
            (false, false, 10, (1, 0)),
        ] {
            tree.update(root, scene(second, paused)).unwrap();
            assert_eq!(paint_byte(&mut tree), Some(color));
            assert_eq!((a.live_listener_count(), b.live_listener_count()), count);
            assert_eq!(live_image_stats().images, before.images + 2);
        }
        tree.mount(SizedBox::new().into()).unwrap();
        assert_eq!(paint_byte(&mut tree), None);
        assert_eq!((a.live_listener_count(), b.live_listener_count()), (0, 0));
        drop((a, b));
        assert_eq!(live_image_stats(), before);
    }
}

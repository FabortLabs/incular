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

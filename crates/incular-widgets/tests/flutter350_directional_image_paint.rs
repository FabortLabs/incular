use incular_config::{Alignment, AlignmentDirectional, Constraints, TextDirection};
use incular_core::{Offset, Rect, Size, Transform};
use incular_image::{AnyImageProvider, ImageError, ImageHandle, ImageProvider};
use incular_rendering::{DisplayList, PaintCommand};
use incular_widgets::{
    AlignmentGeometry, BoxDecoration, Container, DecorationImage, Directionality, Image,
    ImageRepeat, SizedBox, Widget, internal::WidgetTree,
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Fixture(ImageHandle);
impl ImageProvider for Fixture {
    fn load(&self) -> Result<ImageHandle, ImageError> {
        Ok(self.0.clone())
    }
}

const VIEW: Size = Size {
    width: 100.,
    height: 50.,
};
const PIXELS: Size = Size {
    width: 16.,
    height: 9.,
};

fn rect(x: f32, y: f32, size: Size) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), size)
}

fn fixture() -> Fixture {
    let pixels = (0..16 * 9)
        .flat_map(|n| [30 + n as u8, 60, 110, 255])
        .collect::<Vec<_>>();
    Fixture(ImageHandle::from_rgba8(16, 9, pixels).unwrap())
}

#[derive(Clone, Copy, Debug)]
enum Surface {
    Image,
    Decoration,
}

fn child(
    surface: Surface,
    alignment: AlignmentGeometry,
    repeat: ImageRepeat,
    mirror: bool,
    provider: Fixture,
) -> Widget {
    match surface {
        Surface::Image => SizedBox::new()
            .width(VIEW.width)
            .height(VIEW.height)
            .child(
                Image::provider(provider)
                    .alignment(alignment)
                    .repeat(repeat)
                    .match_text_direction(mirror),
            )
            .into(),
        Surface::Decoration => {
            let mut image =
                DecorationImage::new(AnyImageProvider::new(provider)).alignment_geometry(alignment);
            image.match_text_direction = mirror;
            image.repeat = repeat;
            Container::new()
                .width(VIEW.width)
                .height(VIEW.height)
                .decoration(BoxDecoration::default().image(image))
                .into()
        }
    }
}

#[derive(Debug)]
struct Draws {
    tiles: Vec<(Rect, Rect, Transform)>,
    clips: Vec<Rect>,
}

fn image_draws(list: &DisplayList, source: &ImageHandle) -> Draws {
    let mut seen = Draws {
        tiles: vec![],
        clips: vec![],
    };
    let mut stack = vec![Transform::IDENTITY];
    for command in list.expanded().commands() {
        let current = *stack.last().expect("transform stack");
        match command {
            PaintCommand::PushTransform { transform } => stack.push(current.then(*transform)),
            PaintCommand::PopTransform => {
                assert!(stack.pop().is_some());
            }
            PaintCommand::PushClip { rect } => seen.clips.push(current.transform_rect_bbox(*rect)),
            PaintCommand::PushClipRRect {
                rrect, coverage, ..
            } if rrect.radii == incular_rendering::CornerRadii::ZERO => {
                assert_eq!(*coverage, incular_rendering::ClipCoverage::AntiAlias);
                seen.clips.push(current.transform_rect_bbox(rrect.rect));
            }
            PaintCommand::Image {
                image,
                source: crop,
                destination,
                ..
            } => {
                assert_eq!(image, source);
                seen.tiles.push((*crop, *destination, current));
            }
            _ => {}
        }
    }
    assert_eq!(stack.len(), 1);
    seen
}

fn expect_draws(seen: Draws, x: &[f32], y: f32, flip: bool, repeats: bool) {
    let local_to_world = if flip {
        Transform::translation(Offset::new(100., 0.)).then(Transform::scale_non_uniform(-1., 1.))
    } else {
        Transform::IDENTITY
    };
    assert_eq!(
        seen.tiles,
        x.iter()
            .map(|&x| (rect(0., 0., PIXELS), rect(x, y, PIXELS), local_to_world))
            .collect::<Vec<_>>(),
    );
    if repeats {
        assert!(seen.clips.contains(&rect(0., 0., VIEW)));
    } else {
        assert!(
            !seen.clips.contains(&rect(0., 0., VIEW)),
            "a single image does not need a repeat clip"
        );
    }
}

#[test]
fn logical_top_end_repeats_with_flutter_crop_tile_phase_and_mirror() {
    use TextDirection::{Ltr, Rtl};
    const RIGHT: &[f32] = &[-12., 4., 20., 36., 52., 68., 84.];
    const LEFT: &[f32] = &[0., 16., 32., 48., 64., 80., 96.];
    let provider = fixture();
    for surface in [Surface::Image, Surface::Decoration] {
        for (direction, match_direction, x, flip) in [
            (Rtl, true, RIGHT, true),
            (Ltr, true, RIGHT, false),
            (Rtl, false, LEFT, false),
            (Ltr, false, RIGHT, false),
        ] {
            let image = child(
                surface,
                AlignmentDirectional::TOP_END.into(),
                ImageRepeat::RepeatX,
                match_direction,
                provider.clone(),
            );
            let mut tree = WidgetTree::new();
            tree.mount(Directionality::new(direction, image).into())
                .unwrap();
            tree.layout(Constraints::tight(VIEW)).unwrap();
            expect_draws(image_draws(&tree.paint(), &provider.0), x, 0., flip, true);
        }
    }
}

#[test]
fn physical_center_right_does_not_move_when_the_direction_isnt_matched() {
    use TextDirection::{Ltr, Rtl};
    let provider = fixture();
    for surface in [Surface::Image, Surface::Decoration] {
        for (direction, match_direction, x, flip) in [
            (Rtl, true, 0., true),
            (Rtl, false, 84., false),
            (Ltr, true, 84., false),
            (Ltr, false, 84., false),
        ] {
            let image = child(
                surface,
                Alignment::CENTER_RIGHT.into(),
                ImageRepeat::NoRepeat,
                match_direction,
                provider.clone(),
            );
            let mut tree = WidgetTree::new();
            tree.mount(Directionality::new(direction, image).into())
                .unwrap();
            tree.layout(Constraints::tight(VIEW)).unwrap();
            expect_draws(
                image_draws(&tree.paint(), &provider.0),
                &[x],
                20.5,
                flip,
                false,
            );
        }
    }
}

#[test]
fn retained_image_can_start_and_stop_needing_direction_without_remounting() {
    let provider = fixture();
    let make = |alignment: AlignmentGeometry, match_direction| {
        let image = Widget::from(
            Image::provider(provider.clone())
                .width(100.)
                .height(50.)
                .alignment(alignment)
                .match_text_direction(match_direction),
        )
        .with_key("directional image");
        Directionality::new(TextDirection::Ltr, image).into()
    };
    let physical = Alignment::CENTER_RIGHT.into();
    let mut tree = WidgetTree::new();
    let root = tree.mount(make(physical, false)).unwrap();
    let constraints = Constraints::tight(VIEW);
    tree.layout(constraints).unwrap();
    let element = tree.element_with_key(&"directional image".into()).unwrap();
    expect_draws(
        image_draws(&tree.paint(), &provider.0),
        &[84.],
        20.5,
        false,
        false,
    );
    for (alignment, matched) in [
        (AlignmentDirectional::CENTER_END.into(), true),
        (physical, false),
    ] {
        tree.update(root, make(alignment, matched)).unwrap();
        tree.layout(constraints).unwrap();
        assert_eq!(
            tree.element_with_key(&"directional image".into()),
            Some(element)
        );
        expect_draws(
            image_draws(&tree.paint(), &provider.0),
            &[84.],
            20.5,
            false,
            false,
        );
    }
}

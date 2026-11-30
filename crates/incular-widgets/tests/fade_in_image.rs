//! Flutter's `FadeInImage`: a synchronously available target shows at once;
//! one that arrives later replaces the placeholder with a fade-out, fade-in
//! sequence (300 ms ease-out, then 700 ms ease-in).

use std::time::{Duration, Instant};

use incular_animation::Curve;
use incular_config::Constraints;
use incular_core::Size;
use incular_image::{ImageHandle, ImageId};
use incular_rendering::PaintCommand;
use incular_widgets::internal::{ElementId, RenderKind, WidgetTree};
use incular_widgets::{FadeInImage, FadeInImageTransition, Widget};

fn image(shade: u8) -> ImageHandle {
    ImageHandle::from_rgba8(2, 2, vec![shade; 16]).expect("image")
}

struct Harness {
    tree: WidgetTree,
    root: ElementId,
    base: Instant,
}

impl Harness {
    fn new(widget: Widget) -> Self {
        let mut tree = WidgetTree::new();
        let root = tree.mount(widget).expect("mount");
        let mut harness = Self {
            tree,
            root,
            base: Instant::now(),
        };
        harness.frame(0);
        harness
    }

    fn frame(&mut self, millis: u64) {
        self.tree
            .update_compositor(self.base + Duration::from_millis(millis))
            .expect("frame");
        self.tree
            .layout(Constraints::loose(Size::new(100., 100.)))
            .expect("layout");
    }

    /// (decoded images, opacity wrappers) in paint order.
    fn scan(&self) -> (usize, Vec<f32>) {
        let (mut images, mut opacities) = (0, Vec::new());
        let mut stack = vec![self.root];
        while let Some(id) = stack.pop() {
            match self
                .tree
                .render_id(id)
                .and_then(|render| self.tree.render_object_kind(render))
            {
                Some(RenderKind::Opacity { alpha, .. }) => opacities.push(*alpha),
                Some(RenderKind::Image { image: Some(_), .. }) => images += 1,
                _ => {}
            }
            let mut children = self.tree.children(id).unwrap_or_default().to_vec();
            children.reverse();
            stack.extend(children);
        }
        (images, opacities)
    }
}

#[test]
fn a_target_present_at_first_shows_without_fading() {
    let harness = Harness::new(FadeInImage::new(image(0), Some(image(255))).into());
    assert_eq!(harness.scan(), (1, vec![]));
}

#[test]
fn a_target_that_arrives_later_fades_in() {
    let mut harness = Harness::new(FadeInImage::new(image(0), None).into());
    // Only the placeholder, fully opaque.
    assert_eq!(harness.scan(), (1, vec![1.0]));
    harness
        .tree
        .update(
            harness.root,
            FadeInImage::new(image(0), Some(image(255))).into(),
        )
        .expect("update");
    // The rebuild restarts the animation, which starts on the next frame.
    harness.frame(1_000);
    harness.frame(1_000);
    harness.frame(1_150);
    // 150 ms is half the fade-out: the target (below) is still hidden.
    let (images, opacities) = harness.scan();
    assert_eq!(images, 2);
    assert_eq!(opacities[0], 0.0);
    assert!((opacities[1] - (1. - Curve::EaseOut.apply(0.5))).abs() < 1e-4);
    harness.frame(1_650);
    // 650 ms is half the fade-in: the placeholder is gone from view.
    let (_, opacities) = harness.scan();
    assert!((opacities[0] - Curve::EaseIn.apply(0.5)).abs() < 1e-4);
    assert_eq!(opacities[1], 0.0);
    harness.frame(2_000);
    harness.frame(2_016);
    // Done: only the target remains.
    assert_eq!(harness.scan(), (1, vec![]));
}

/// A provider whose stream the test completes (paint-014).
#[derive(Clone, Debug)]
struct Deferred {
    id: u32,
    stream: incular_image::ImageStream,
}

impl PartialEq for Deferred {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Deferred {}

impl incular_image::ImageProvider for Deferred {
    fn load(&self) -> Result<ImageHandle, incular_image::ImageError> {
        Err(incular_image::ImageError::Io("resolves a stream".into()))
    }

    fn resolve(&self, _: &incular_image::ImageConfiguration) -> incular_image::ImageStream {
        self.stream.clone()
    }
}

fn deferred(id: u32) -> (Deferred, incular_image::ImageStreamCompleter) {
    let (stream, completer) = incular_image::ImageStream::loading();
    (Deferred { id, stream }, completer)
}

fn ready(id: u32, shade: u8) -> Deferred {
    let (provider, completer) = deferred(id);
    completer.complete(image(shade));
    provider
}

/// Flutter `FadeInImage(placeholder:, image:)`: the placeholder shows while
/// the target provider loads, and the target's first frame starts the fade.
#[test]
fn a_provider_target_fades_in_once_its_first_frame_is_ready() {
    let (target, completer) = deferred(2);
    let mut harness = Harness::new(FadeInImage::from_providers(ready(1, 0), target).into());
    // Flutter's frame builder wraps the empty target too: it sits, hidden,
    // above the opaque placeholder.
    assert_eq!(harness.scan(), (1, vec![0.0, 1.0]));
    completer.complete(image(255));
    harness.frame(1_000);
    harness.frame(1_000);
    harness.frame(1_150);
    let (images, opacities) = harness.scan();
    assert_eq!(images, 2);
    assert_eq!(opacities[0], 0.0);
    assert!((opacities[1] - (1. - Curve::EaseOut.apply(0.5))).abs() < 1e-4);
    harness.frame(2_000);
    harness.frame(2_016);
    assert_eq!(harness.scan(), (1, vec![]));
}

#[test]
fn a_synchronously_ready_provider_target_shows_at_once() {
    let harness = Harness::new(FadeInImage::from_providers(ready(1, 0), ready(2, 255)).into());
    assert_eq!(harness.scan(), (1, vec![]));
}

#[test]
fn the_image_error_builder_replaces_the_fade_when_the_target_fails() {
    let (target, completer) = deferred(2);
    let image = FadeInImage::from_providers(ready(1, 0), target)
        .image_error_builder(|_, _| Widget::box_(Size::new(7., 7.), incular_core::Color::WHITE));
    let mut harness = Harness::new(image.into());
    completer.fail(incular_image::ImageError::InvalidDimensions);
    harness.frame(16);
    assert_eq!(harness.scan(), (0, vec![]));
    assert_eq!(
        harness
            .tree
            .element_bounds(harness.root)
            .expect("bounds")
            .size,
        Size::new(7., 7.)
    );
}

#[test]
fn without_an_image_error_builder_a_failed_target_keeps_the_placeholder() {
    let (target, completer) = deferred(2);
    let mut harness = Harness::new(FadeInImage::from_providers(ready(1, 0), target).into());
    completer.fail(incular_image::ImageError::InvalidDimensions);
    harness.frame(16);
    assert_eq!(harness.scan(), (1, vec![0.0, 1.0]));
}

#[test]
fn the_placeholder_error_builder_replaces_a_failed_placeholder() {
    let (placeholder, completer) = deferred(1);
    let (target, _target_done) = deferred(2);
    let image =
        FadeInImage::from_providers(placeholder, target).placeholder_error_builder(|_, _| {
            Widget::box_(Size::new(5., 3.), incular_core::Color::WHITE)
        });
    let mut harness = Harness::new(image.into());
    completer.fail(incular_image::ImageError::InvalidDimensions);
    harness.frame(16);
    assert_eq!(
        harness
            .tree
            .element_bounds(harness.root)
            .expect("bounds")
            .size,
        Size::new(5., 3.)
    );
}

fn opaque_image(red: u8) -> ImageHandle {
    ImageHandle::from_rgba8(2, 2, [red, 0, 0, 255].repeat(4)).unwrap()
}

impl Harness {
    fn painted_images(&mut self) -> Vec<(ImageId, f32)> {
        let list = self.tree.paint();
        let mut opacity = vec![1.];
        let mut images = Vec::new();
        for command in list.commands() {
            match command {
                PaintCommand::PushOpacity { alpha, .. } => {
                    opacity.push(opacity.last().unwrap() * alpha);
                }
                PaintCommand::PopOpacity => {
                    opacity.pop();
                }
                PaintCommand::Image { image, .. } => {
                    images.push((image.id(), *opacity.last().unwrap()));
                }
                _ => {}
            }
        }
        assert_eq!(opacity, [1.]);
        images
    }
}

fn assert_opacity(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?} vs {expected:?}");
    for (&a, &e) in actual.iter().zip(expected) {
        assert!((a - e).abs() < 1e-5, "{actual:?} vs {expected:?}");
    }
}

#[test]
fn target_paints_over_an_opaque_placeholder_for_only_the_fade_in_window() {
    let (placeholder, placeholder_ready) = deferred(21);
    let (target, target_ready) = deferred(22);
    let first = opaque_image(10);
    let second = opaque_image(90);
    let mut h = Harness::new(
        FadeInImage::from_providers(placeholder, target)
            .transition(FadeInImageTransition::FadeInOver)
            .fade_in_curve(Curve::Linear)
            .fade_in_duration(Duration::from_millis(50))
            .exclude_from_semantics(true)
            .into(),
    );
    placeholder_ready.complete(first.clone());
    h.frame(0);
    assert_eq!(h.painted_images(), [(first.id(), 1.)]);
    target_ready.complete(second.clone());
    h.frame(5);
    h.frame(5);
    for (step, offset) in [0, 10, 20, 30, 40].into_iter().enumerate() {
        h.frame(5 + offset);
        assert_eq!(h.scan().0, 2);
        assert_opacity(&h.scan().1, &[1., step as f32 / 5.]);
        let actual = h.painted_images();
        if step == 0 {
            assert_eq!(actual, [(first.id(), 1.)]);
            continue;
        }
        assert_eq!(actual.len(), 2);
        assert_eq!(actual[0], (first.id(), 1.));
        assert_eq!(actual[1].0, second.id());
        assert_opacity(&[actual[1].1], &[step as f32 / 5.]);
    }
    h.frame(55);
    assert_eq!(h.painted_images().last(), Some(&(second.id(), 1.)));
    h.frame(56);
    h.frame(56);
    assert_eq!(h.scan(), (1, vec![]));
    assert_eq!(h.painted_images(), [(second.id(), 1.)]);
}

#[test]
fn a_mounted_pending_image_can_switch_modes_without_replacing_its_placeholder() {
    let (placeholder, placeholder_ready) = deferred(23);
    let (target, _) = deferred(24);
    let first = opaque_image(12);
    let build = |transition| -> Widget {
        FadeInImage::from_providers(placeholder.clone(), target.clone())
            .transition(transition)
            .into()
    };
    let mut h = Harness::new(build(FadeInImageTransition::Sequential));
    placeholder_ready.complete(first.clone());
    h.frame(2);
    assert_eq!(h.painted_images(), [(first.id(), 1.)]);
    for mode in [
        FadeInImageTransition::FadeInOver,
        FadeInImageTransition::Sequential,
    ] {
        h.tree.update(h.root, build(mode)).unwrap();
        h.frame(4);
        assert_eq!(h.painted_images(), [(first.id(), 1.)]);
    }
}

#[test]
fn sequential_fades_sample_both_phases_and_drop_zero_weight_phases() {
    for (out, input) in [(50, 50), (0, 50), (50, 0), (0, 0)] {
        let (placeholder, placeholder_ready) = deferred(25);
        let (target, target_ready) = deferred(26);
        let first = opaque_image(11);
        let second = opaque_image(99);
        let config = FadeInImage::from_providers(placeholder, target)
            .fade_out_duration(Duration::from_millis(out))
            .fade_in_duration(Duration::from_millis(input))
            .fade_out_curve(Curve::Linear)
            .fade_in_curve(Curve::Linear)
            .exclude_from_semantics(true);
        let mut h = Harness::new(config.into());
        placeholder_ready.complete(first.clone());
        h.frame(0);
        assert_eq!(h.painted_images(), [(first.id(), 1.)]);
        target_ready.complete(second.clone());
        h.frame(5);
        h.frame(5);
        for offset in (0..out + input).step_by(10) {
            h.frame(5 + offset);
            let placeholder_opacity = if offset < out {
                1. - offset as f32 / out as f32
            } else {
                0.
            };
            let target_opacity = if input == 0 {
                1.
            } else if offset < out {
                0.
            } else {
                (offset - out) as f32 / input as f32
            };
            assert_eq!(h.scan().0, 2);
            assert_opacity(&h.scan().1, &[target_opacity, placeholder_opacity]);
            let expected: Vec<_> = [
                (second.id(), target_opacity),
                (first.id(), placeholder_opacity),
            ]
            .into_iter()
            .filter(|(_, alpha)| *alpha > 0.)
            .collect();
            let actual = h.painted_images();
            assert_eq!(
                actual.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
                expected.iter().map(|(id, _)| *id).collect::<Vec<_>>()
            );
            for ((_, alpha), (_, expected)) in actual.into_iter().zip(expected) {
                assert_opacity(&[alpha], &[expected]);
            }
        }
        h.frame(5 + out + input);
        h.frame(6 + out + input);
        assert_eq!(h.scan(), (1, vec![]));
        assert_eq!(h.painted_images(), [(second.id(), 1.)]);
    }
}

#[test]
fn overlap_shows_cached_and_zero_duration_targets_without_a_fade() {
    for cached in [true, false] {
        let (placeholder, placeholder_ready) = deferred(27);
        let (target, target_ready) = deferred(28);
        let first = opaque_image(10);
        let second = opaque_image(90);
        if cached {
            target_ready.complete(second.clone());
        }
        let mut config = FadeInImage::from_providers(placeholder, target)
            .transition(FadeInImageTransition::FadeInOver)
            .exclude_from_semantics(true);
        if !cached {
            config = config.fade_in_duration(Duration::ZERO);
        }
        let mut h = Harness::new(config.into());
        if !cached {
            placeholder_ready.complete(first.clone());
            h.frame(0);
            assert_eq!(h.painted_images(), [(first.id(), 1.)]);
            target_ready.complete(second.clone());
            h.frame(5);
            h.frame(5);
        }
        assert_eq!(h.scan(), (1, vec![]));
        assert_eq!(h.painted_images(), [(second.id(), 1.)]);
    }
}

#[cfg(debug_assertions)]
#[test]
fn overlap_rejects_an_explicit_fade_out_duration_or_curve() {
    for duration in [true, false] {
        let result = std::panic::catch_unwind(|| {
            let config = FadeInImage::from_providers(ready(29, 100), ready(30, 200))
                .transition(FadeInImageTransition::FadeInOver);
            let config = if duration {
                config.fade_out_duration(Duration::from_secs(1))
            } else {
                config.fade_out_curve(Curve::Linear)
            };
            let _: Widget = config.into();
        });
        assert!(result.is_err());
    }
}

#[test]
fn replacing_a_target_keeps_its_last_image_until_the_next_provider_frame() {
    for precached in [false, true] {
        let (placeholder, placeholder_ready) = deferred(31);
        let (first_source, first_ready) = deferred(32);
        let (second_source, second_ready) = deferred(33);
        let first = opaque_image(90);
        let second = opaque_image(160);
        let build = |target| -> Widget {
            FadeInImage::from_providers(placeholder.clone(), target)
                .fade_out_duration(Duration::from_millis(50))
                .fade_in_duration(Duration::from_millis(50))
                .into()
        };
        if precached {
            first_ready.complete(first.clone());
            placeholder_ready.complete(opaque_image(40));
        }
        let mut h = Harness::new(build(first_source));
        if !precached {
            placeholder_ready.complete(opaque_image(40));
            first_ready.complete(first.clone());
            h.frame(1);
            h.frame(1);
            h.frame(101);
            h.frame(201);
        }
        assert_eq!(h.painted_images(), [(first.id(), 1.)]);

        h.tree.update(h.root, build(second_source)).unwrap();
        h.frame(202);
        assert_eq!(h.painted_images(), [(first.id(), 1.)]);
        second_ready.complete(second.clone());
        h.frame(203);
        assert_eq!(h.painted_images(), [(second.id(), 1.)]);
    }
}

#[test]
fn replacing_a_pending_placeholder_keeps_its_state_and_old_pixels_until_ready() {
    let (first_source, first_ready) = deferred(51);
    let (second_source, second_ready) = deferred(52);
    let (target, _) = deferred(53);
    let first = opaque_image(15);
    let second = opaque_image(30);
    let build =
        |placeholder| -> Widget { FadeInImage::from_providers(placeholder, target.clone()).into() };
    let mut h = Harness::new(build(first_source));
    first_ready.complete(first.clone());
    h.frame(1);
    assert_eq!(h.painted_images(), [(first.id(), 1.)]);
    let placeholder = h.tree.element_with_key(&"fade.placeholder".into());
    assert!(placeholder.is_some());

    h.tree.update(h.root, build(second_source)).unwrap();
    h.frame(2);
    assert_eq!(h.painted_images(), [(first.id(), 1.)]);
    assert_eq!(
        h.tree.element_with_key(&"fade.placeholder".into()),
        placeholder
    );
    second_ready.complete(second.clone());
    h.frame(3);
    assert_eq!(h.painted_images(), [(second.id(), 1.)]);
    assert_eq!(
        h.tree.element_with_key(&"fade.placeholder".into()),
        placeholder
    );
}

#[test]
fn fade_in_image_can_mount_in_a_zero_area_box_without_scheduling_a_paint() {
    let (placeholder, _) = deferred(34);
    let (target, _) = deferred(35);
    let widget = incular_widgets::Center::new(incular_widgets::SizedBox::shrink().child(
        Widget::from(FadeInImage::from_providers(placeholder, target)).with_key("fade-zero-area"),
    ));
    let mut h = Harness::new(widget.into());
    let fade = h.tree.element_with_key(&"fade-zero-area".into()).unwrap();
    assert_eq!(h.tree.element_bounds(fade).unwrap().size, Size::ZERO);
    assert!(h.painted_images().is_empty());
}

#[test]
fn updating_timing_does_not_interrupt_an_active_sequential_fade() {
    let (placeholder, placeholder_ready) = deferred(61);
    let (target, target_ready) = deferred(62);
    let first = opaque_image(20);
    let second = opaque_image(60);
    let build = |ms| -> Widget {
        FadeInImage::from_providers(placeholder.clone(), target.clone())
            .fade_out_duration(Duration::from_millis(ms))
            .fade_in_duration(Duration::from_millis(ms))
            .exclude_from_semantics(true)
            .into()
    };
    let mut h = Harness::new(build(50));
    placeholder_ready.complete(first.clone());
    h.frame(0);
    assert_eq!(h.scan(), (1, vec![0., 1.]));
    assert_eq!(h.painted_images(), [(first.id(), 1.)]);
    target_ready.complete(second.clone());
    h.frame(5);
    h.frame(5);
    h.frame(55);
    let id = h.tree.element_with_key(&"fade.placeholder".into());
    assert!(id.is_some());
    h.tree.update(h.root, build(100)).unwrap();
    h.frame(55);
    assert_eq!(h.tree.element_with_key(&"fade.placeholder".into()), id);
    assert_opacity(&h.scan().1, &[0., 0.]);
    assert!(h.painted_images().is_empty());
    h.frame(105);
    assert_opacity(&h.scan().1, &[1., 0.]);
    assert_eq!(h.painted_images(), [(second.id(), 1.)]);
}

#[test]
fn disposing_a_mounted_fade_during_the_transition_removes_its_images() {
    let (placeholder, placeholder_ready) = deferred(71);
    let (target, target_ready) = deferred(72);
    let first = opaque_image(30);
    let mut h = Harness::new(
        incular_widgets::Center::new(
            FadeInImage::from_providers(placeholder, target)
                .fade_out_duration(Duration::from_millis(50))
                .fade_in_duration(Duration::from_millis(50))
                .exclude_from_semantics(true),
        )
        .into(),
    );
    placeholder_ready.complete(first.clone());
    target_ready.complete(opaque_image(70));
    h.frame(5);
    h.frame(5);
    h.frame(30);
    assert_eq!(h.scan().0, 2);
    let before = h.painted_images();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].0, first.id());
    assert!(0. < before[0].1 && before[0].1 < 1.);
    h.tree
        .update(
            h.root,
            incular_widgets::Center::new(incular_widgets::SizedBox::new()).into(),
        )
        .unwrap();
    h.frame(30);
    h.frame(200);
    assert_eq!(h.scan(), (0, vec![]));
    assert!(h.painted_images().is_empty());
}

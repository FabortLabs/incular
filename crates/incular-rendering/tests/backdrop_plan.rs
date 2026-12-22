//! The renderer-neutral backdrop plan: which stages run, which capture and
//! which share a keyed capture (Flutter's `BackdropGroup`), and where
//! `ImageFilter.matrix` samples the backdrop in device pixels.

use incular_core::{Offset, Rect, Size, Transform};
use incular_rendering::{
    BackdropCaptures, BackdropKey, BackdropSample, BlendMode, DisplayList, GaussianBlur, LayerTree,
    PaintCommand, backdrop_filter_is_active, backdrop_matrix_sampling,
};

fn assert_point(actual: Offset, expected: Offset) {
    assert!(
        (actual.x - expected.x).abs() < 1e-4 && (actual.y - expected.y).abs() < 1e-4,
        "expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn only_enabled_stages_with_a_matrix_or_a_blur_run() {
    let none = GaussianBlur::uniform(0.);
    assert!(!backdrop_filter_is_active(none, true, None));
    assert!(!backdrop_filter_is_active(
        GaussianBlur::uniform(4.),
        false,
        None
    ));
    assert!(backdrop_filter_is_active(
        GaussianBlur::uniform(4.),
        true,
        None
    ));
    assert!(backdrop_filter_is_active(
        GaussianBlur::new(0., 2.),
        true,
        None
    ));
    // A matrix runs even at sigma 0; disabling still wins.
    assert!(backdrop_filter_is_active(
        none,
        true,
        Some(Transform::scale(2.))
    ));
    assert!(!backdrop_filter_is_active(
        none,
        false,
        Some(Transform::scale(2.))
    ));
}

fn layers(count: usize) -> Vec<incular_rendering::LayerId> {
    let mut tree = LayerTree::new();
    (0..count)
        .map(|_| {
            tree.create_picture(
                DisplayList::new(),
                Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)),
            )
        })
        .collect()
}

#[test]
fn stages_sharing_a_key_sample_the_first_capture() {
    let ids = layers(4);
    let key = BackdropKey::new();
    let mut captures = BackdropCaptures::new();
    assert_eq!(
        captures.sample(ids[0], Some(key), 0),
        BackdropSample::Capture
    );
    // A later stage with the key does not capture again, so it cannot see
    // the first stage's output.
    assert_eq!(
        captures.sample(ids[1], Some(key), 0),
        BackdropSample::Shared(ids[0])
    );
    assert_eq!(
        captures.sample(ids[2], Some(key), 0),
        BackdropSample::Shared(ids[0])
    );
    // Another key starts its own capture.
    assert_eq!(
        captures.sample(ids[3], Some(BackdropKey::new()), 0),
        BackdropSample::Capture
    );
}

#[test]
fn unkeyed_stages_and_other_targets_capture_their_own_backdrop() {
    let ids = layers(4);
    let key = BackdropKey::new();
    let mut captures = BackdropCaptures::new();
    assert_eq!(captures.sample(ids[0], None, 0), BackdropSample::Capture);
    assert_eq!(captures.sample(ids[1], None, 0), BackdropSample::Capture);
    assert_eq!(
        captures.sample(ids[2], Some(key), 0),
        BackdropSample::Capture
    );
    // The same key in an isolated layer reads that layer.
    assert_eq!(
        captures.sample(ids[3], Some(key), 7),
        BackdropSample::Capture
    );
    // A new frame forgets the captures.
    captures.clear();
    assert_eq!(
        captures.sample(ids[3], Some(key), 0),
        BackdropSample::Capture
    );
}

#[test]
fn a_matrix_moves_the_backdrop_in_the_stage_coordinates() {
    // The stage sits at (10, 20) in a 2x device: device pixel d is logical
    // d / 2, stage point d / 2 - (10, 20), and with the backdrop scaled by 2
    // it shows the backdrop at half that stage point.
    let sampling = backdrop_matrix_sampling(
        Transform::translation(Offset::new(10., 20.)),
        Transform::scale(2.),
        2.,
    )
    .expect("invertible");
    // (60, 80) -> logical (30, 40) -> stage (20, 20) -> backdrop stage
    // point (10, 10) -> logical (20, 30) -> device (40, 60).
    assert_point(
        sampling.transform_point(Offset::new(60., 80.)),
        Offset::new(40., 60.),
    );
    // The stage origin is the fixed point of a scale.
    assert_point(
        sampling.transform_point(Offset::new(20., 40.)),
        Offset::new(20., 40.),
    );
}

#[test]
fn a_rotated_backdrop_is_sampled_through_the_inverse_rotation() {
    // Content at stage point p moves to R(90°) p, so the output at (1, 0)
    // shows what was at R(-90°) (1, 0) = (0, -1).
    let sampling = backdrop_matrix_sampling(
        Transform::IDENTITY,
        Transform::rotation(std::f32::consts::FRAC_PI_2),
        1.,
    )
    .expect("invertible");
    assert_point(
        sampling.transform_point(Offset::new(1., 0.)),
        Offset::new(0., -1.),
    );
}

#[test]
fn a_singular_matrix_leaves_nothing_to_sample() {
    let flatten = Transform::from_coefficients([1., 0., 0., 0., 0., 0.]);
    assert!(backdrop_matrix_sampling(Transform::IDENTITY, flatten, 1.).is_none());
}

#[test]
fn the_flattened_list_keeps_only_active_stages() {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut stages = Vec::new();
    for sigma in [0., 3.] {
        let stage =
            tree.create_backdrop_filter(GaussianBlur::uniform(sigma), BlendMode::SrcOver, true);
        let picture = tree.create_picture(
            DisplayList::new(),
            Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)),
        );
        tree.set_children(stage, vec![picture]);
        stages.push(stage);
    }
    tree.set_children(root, stages);
    tree.set_root(root);
    let list = tree.flatten();
    let stages: Vec<f32> = list
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushBackdropFilter { effect, .. } => Some(effect.blur.sigma_x),
            _ => None,
        })
        .collect();
    assert_eq!(stages, [3.]);
}

#[test]
fn general_backdrop_filters_include_composed_morphology() {
    // paint-001: a composed or colour backdrop filter reaches the paint
    // command whole and is active at sigma 0, including morphology.
    use incular_rendering::{
        BackdropEffect, ColorFilter, ImageFilter, backdrop_image_filter_executable,
    };
    let composed = ImageFilter::compose(
        ImageFilter::color(ColorFilter::matrix([
            0.33, 0.33, 0.33, 0., 0., 0.33, 0.33, 0.33, 0., 0., 0.33, 0.33, 0.33, 0., 0., 0., 0.,
            0., 1., 0.,
        ])),
        ImageFilter::blur(3., 3.),
    );
    assert!(backdrop_image_filter_executable(&composed).is_ok());
    assert!(
        backdrop_image_filter_executable(&ImageFilter::compose(
            ImageFilter::dilate(2., 2.),
            ImageFilter::blur(1., 1.),
        ))
        .is_ok()
    );
    let none = GaussianBlur::uniform(0.);
    let effect = BackdropEffect {
        image_filter: Some(composed.clone().into()),
        ..none.into()
    };
    assert!(effect.is_active(true));
    assert!(!effect.is_active(false));

    let mut tree = LayerTree::new();
    let stage = tree.create_backdrop_filter(none, BlendMode::SrcOver, true);
    assert!(tree.update_backdrop_image_filter(stage, Some(composed.clone())));
    assert!(!tree.update_backdrop_image_filter(stage, Some(composed.clone())));
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)),
    );
    tree.set_children(stage, vec![picture]);
    tree.set_root(stage);
    let list = tree.flatten();
    let filters: Vec<_> = list
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushBackdropFilter { effect, .. } => {
                Some(effect.image_filter.as_deref().cloned())
            }
            _ => None,
        })
        .collect();
    assert_eq!(filters, [Some(composed)]);
}

#[test]
fn a_sampled_transform_flattens_to_a_matrix_filter_over_the_untransformed_child() {
    // transitions-003: Flutter `RenderTransform.paint` with a filterQuality
    // pushes `ImageFilterLayer(ImageFilter.matrix(transform))` and paints the
    // child at its offset, untransformed.
    use incular_rendering::ImageSampling;
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::translation(Offset::new(5., 0.)));
    let scaled = tree.create_transform(Transform::scale(4.));
    assert!(tree.update_transform_sampling(scaled, Some(ImageSampling::Nearest)));
    let picture = tree.create_picture(
        DisplayList::new(),
        Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)),
    );
    tree.set_children(scaled, vec![picture]);
    tree.set_children(root, vec![scaled]);
    tree.set_root(root);
    let list = tree.flatten();
    let commands = list.commands();
    let start = commands
        .iter()
        .position(|command| matches!(command, PaintCommand::PushMatrixFilter { .. }))
        .expect("matrix filter stage");
    let PaintCommand::PushMatrixFilter {
        matrix,
        stage,
        sampling,
        bounds,
        filtered_bounds,
        ..
    } = &commands[start]
    else {
        unreachable!();
    };
    assert_eq!(**matrix, Transform::scale(4.));
    assert_eq!(**stage, Transform::translation(Offset::new(5., 0.)));
    assert_eq!(*sampling, ImageSampling::Nearest);
    assert_eq!(
        *bounds,
        Rect::from_origin_size(Offset::new(5., 0.), Size::new(10., 10.))
    );
    assert_eq!(
        **filtered_bounds,
        Rect::from_origin_size(Offset::new(5., 0.), Size::new(40., 40.))
    );
    // The child paints through the stage transform only.
    assert!(commands[start..].iter().any(|command| matches!(
        command,
        PaintCommand::PushTransform { transform } if *transform == Transform::translation(Offset::new(5., 0.))
    )));
    assert!(matches!(commands.last(), Some(PaintCommand::PopEffect)));
    // Clearing the sampling draws through the transform again.
    assert!(tree.update_transform_sampling(scaled, None));
    let list = tree.flatten();
    assert!(
        !list
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushMatrixFilter { .. }))
    );
}

#[test]
fn isolated_opacity_allocates_the_backdrop_clip_not_just_its_child_pictures() {
    let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
    for (enabled, expected) in [(true, rect(3., 4., 7., 6.)), (false, rect(6., 7., 2., 1.))] {
        let mut tree = LayerTree::new();
        let outside = tree.create_clip_rect(rect(2., 2., 8., 8.));
        let opacity = tree.create_opacity(0.5);
        let inside = tree.create_clip_rect(rect(3., 4., 10., 10.));
        let filter =
            tree.create_backdrop_filter(GaussianBlur::uniform(2.), BlendMode::Src, enabled);
        let sibling = tree.create_picture(DisplayList::new(), rect(6., 7., 2., 1.));
        tree.set_children(inside, vec![filter]);
        tree.set_children(opacity, vec![inside, sibling]);
        tree.set_children(outside, vec![opacity]);
        tree.set_root(outside);

        let list = tree.flatten();
        assert_eq!(
            list.commands().iter().find_map(|command| match command {
                PaintCommand::PushOpacity { bounds, .. } => Some(*bounds),
                _ => None,
            }),
            Some(expected),
        );
        assert_eq!(tree.scene_bounds(), Some(expected));
    }
}

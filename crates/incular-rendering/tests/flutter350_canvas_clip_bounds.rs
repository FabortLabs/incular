use std::sync::Arc;

use incular_core::{Offset, Rect, Size};
use incular_rendering::{Canvas, ClipOp, PaintCommand, Path, RRect};

fn rect(l: f32, t: f32, r: f32, b: f32) -> Rect {
    Rect::from_origin_size(Offset::new(l, t), Size::new(r - l, b - t))
}

#[test]
fn antialiased_intersection_rounds_destination_and_bounded_layer_shrinks_only_its_frame() {
    let initial = rect(0., 0., 100., 100.);
    let mut canvas = Canvas::with_cull_rect(initial);
    assert_eq!(canvas.destination_clip_bounds(), initial);
    canvas.save();
    canvas.translate(10.25, 20.75);
    canvas.scale_non_uniform(2., 4.);
    canvas.clip_rect(rect(1.5, 2., 8.25, 9.5), ClipOp::Intersect, true);
    let clipped = rect(13., 28., 27., 59.);
    assert_eq!(canvas.destination_clip_bounds(), clipped);
    assert_eq!(
        canvas.local_clip_bounds(),
        rect(1.375, 1.8125, 8.375, 9.5625)
    );

    canvas.save_opacity_layer(Some(rect(2., 3., 3., 4.)), 1.);
    assert_eq!(
        canvas.destination_clip_bounds(),
        rect(14.25, 32.75, 16.25, 36.75)
    );
    assert_eq!(canvas.local_clip_bounds(), rect(2., 3., 3., 4.));
    canvas.restore();
    assert_eq!(canvas.destination_clip_bounds(), clipped);
    canvas.restore_to_count(1);
    assert_eq!(canvas.destination_clip_bounds(), initial);
    assert_eq!(canvas.local_clip_bounds(), initial);
}

#[test]
fn hard_clips_and_culling_hints_keep_fractions_and_do_not_record_the_hint_as_a_clip() {
    let initial = rect(0.5, 0.5, 50.5, 50.5);
    let mut canvas = Canvas::with_cull_rect(initial);
    assert_eq!(canvas.destination_clip_bounds(), initial);
    let clip = rect(1.25, 2.75, 10.5, 20.25);
    canvas.clip_rect(clip, ClipOp::Intersect, false);
    assert_eq!(canvas.destination_clip_bounds(), clip);
    assert_eq!(canvas.local_clip_bounds(), clip);
    assert_eq!(
        canvas.finish().commands(),
        [PaintCommand::PushClip { rect: clip }, PaintCommand::PopClip],
    );
}

#[test]
fn rect_difference_can_remove_a_strip_but_not_its_partially_covered_pixel() {
    let surface = rect(0., 0., 20., 20.);
    let mut canvas = Canvas::with_cull_rect(surface);
    canvas.clip_rect(rect(3., 3., 10., 10.), ClipOp::Difference, false);
    assert_eq!(canvas.destination_clip_bounds(), surface);
    canvas.save();
    canvas.clip_rect(rect(0., 0., 5., 20.), ClipOp::Difference, false);
    assert_eq!(canvas.destination_clip_bounds(), rect(5., 0., 20., 20.));
    canvas.clip_rect(surface, ClipOp::Difference, false);
    assert_eq!(canvas.destination_clip_bounds(), Rect::default());
    assert_eq!(canvas.local_clip_bounds(), Rect::default());
    canvas.restore();
    assert_eq!(canvas.destination_clip_bounds(), surface);
    for edge in [5.25, 5.75] {
        canvas.save();
        canvas.clip_rect(rect(-2., -2., edge, 22.), ClipOp::Difference, true);
        assert_eq!(canvas.destination_clip_bounds(), rect(5., 0., 20., 20.));
        canvas.restore();
    }
}

#[test]
fn path_and_round_rect_intersections_stay_conservative_and_restore_cleanly() {
    let mut canvas = Canvas::default();
    assert_eq!(
        canvas.destination_clip_bounds(),
        rect(-1.0e9, -1.0e9, 1.0e9, 1.0e9)
    );
    let shape = |first: Rect, second: Rect| {
        let mut path = Path::builder();
        path.add_rect(first).add_rect(second);
        Arc::new(path.build())
    };
    canvas.clip_path(
        shape(rect(10., 10., 20., 20.), rect(80., 80., 100., 100.)),
        true,
    );
    canvas.clip_path(
        shape(rect(80., 10., 100., 20.), rect(10., 80., 20., 100.)),
        true,
    );
    assert_eq!(canvas.destination_clip_bounds(), rect(10., 10., 100., 100.));
    assert_eq!(canvas.save_count(), 1);

    canvas.save();
    canvas.clip_rrect(RRect::uniform(rect(12.25, 11.75, 99.75, 98.5), 8.), true);
    assert_eq!(canvas.destination_clip_bounds(), rect(12., 11., 100., 99.));
    canvas.restore();
    canvas.scale_non_uniform(0., 1.);
    assert_eq!(canvas.destination_clip_bounds(), rect(10., 10., 100., 100.));
    assert_eq!(canvas.local_clip_bounds(), Rect::default());
}

#[test]
fn a_direct_superellipse_keeps_the_rectangle_and_oval_clip_fast_paths() {
    use incular_rendering::{ClipCoverage, RSuperellipse};

    let bounds = rect(5., 7., 30., 32.);
    for (oval, radii) in [(false, [Size::ZERO; 4]), (true, [Size::new(40., 40.); 4])] {
        let shape = RSuperellipse::new(bounds, radii);
        let mut canvas = Canvas::default();
        canvas.save();
        canvas.clip_rsuperellipse_with_coverage(shape, ClipCoverage::HardEdge);
        assert_eq!(canvas.save_count(), 2);
        assert_eq!(canvas.destination_clip_bounds(), bounds);
        canvas.restore();
        let list = canvas.finish();
        let [clip, PaintCommand::PopClip] = list.commands() else {
            panic!("expected a single retained clip");
        };
        if oval {
            assert!(matches!(clip, PaintCommand::PushClipOval { rect, .. } if *rect == bounds));
        } else {
            assert!(matches!(clip, PaintCommand::PushClip { rect } if *rect == bounds));
        }
    }
}

use incular_core::{Color, Matrix4, Offset, Point64, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerTree, PaintCommand};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn list(bounds: Rect, color: Color) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: bounds,
        color,
    });
    list
}

fn camera(factor: f64) -> Matrix4 {
    Matrix4::from_columns([
        1., 0., 0., 0., 0., 1., 0., factor, 0., 0., 1., 0., 0., 0., 0., 1.,
    ])
}

fn emitted(list: &DisplayList) -> (Matrix4, u64, Rect, Rect) {
    list.commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::PushProjectiveTransform {
                matrix,
                generation,
                bounds,
                projected_bounds,
                ..
            } => Some((**matrix, *generation, *bounds, *projected_bounds)),
            _ => None,
        })
        .expect("retained projective layer emits a pass")
}

#[test]
fn projection_changes_placement_without_changing_the_source_generation() {
    let mut tree = LayerTree::new();
    let stage = Transform::translation(Offset::new(50., 60.)).then(Transform::scale(2.));
    let root = tree.create_transform(stage);
    let effect = tree.create_projective_transform(camera(0.025));
    let local = rect(0., 0., 40., 40.);
    let picture = tree.create_picture(list(local, Color::WHITE), local);
    tree.set_children(effect, vec![picture]);
    tree.set_children(root, vec![effect]);
    tree.set_root(root);

    let first = tree.flatten();
    let (matrix, source_generation, source, destination) = emitted(&first);
    assert_eq!(source, rect(50., 60., 80., 80.));
    assert_eq!(destination, rect(50., 60., 80., 40.));
    assert_eq!(tree.flattened_pictures()[0].world_bounds, destination);
    let world = matrix.transform_point(Point64::new(130., 140.));
    assert_eq!(world, Point64::new(90., 100.));
    assert!(tree.flatten().shares_buffer(&first));
    assert!(!tree.update_projective_transform(effect, camera(0.025)));

    assert!(tree.update_projective_transform(effect, camera(0.05)));
    let moved = tree.flatten();
    let (_, same_source_generation, same_source, moved_bounds) = emitted(&moved);
    assert_eq!(same_source, source);
    assert_eq!(same_source_generation, source_generation);
    assert!((moved_bounds.size.height - 80. / 3.).abs() < 0.00001);
    assert!(!moved.shares_buffer(&first));

    tree.update_picture(picture, list(local, Color::BLACK), local);
    let (_, revised, _, _) = emitted(&tree.flatten());
    assert_ne!(revised, same_source_generation);
}

#[test]
fn a_horizon_crossing_uses_the_finite_ancestor_clip_instead_of_divided_corners() {
    let mut tree = LayerTree::new();
    let limit = rect(0., 0., 80., 100.);
    let clip = tree.create_clip_rect(limit);
    let effect = tree.create_projective_transform(camera(-0.05));
    let source = rect(0., 0., 40., 40.);
    let picture = tree.create_picture(list(source, Color::WHITE), source);
    tree.set_children(clip, vec![effect]);
    tree.set_children(effect, vec![picture]);
    tree.set_root(clip);

    let output = tree.flatten();
    let (_, _, _, projected_bounds) = emitted(&output);
    assert_eq!(projected_bounds, limit);
    assert!(matches!(
        output.commands().first(),
        Some(PaintCommand::PushClip { rect }) if *rect == limit
    ));
}

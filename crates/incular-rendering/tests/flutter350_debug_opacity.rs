#![cfg(debug_assertions)]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, GaussianBlur, LayerTree, PaintCommand};

#[test]
fn opacity_override_rekeys_an_enclosing_effect_without_revealing_zero_alpha() {
    let mut scene = LayerTree::new();
    let root = scene.create_transform(Transform::IDENTITY);
    let blur = scene.create_blur(GaussianBlur::uniform(2.));
    let translucent = scene.create_opacity(0.5);
    let hidden = scene.create_opacity(0.);
    let make_picture = |scene: &mut LayerTree, origin, color| {
        let bounds = Rect::from_origin_size(origin, Size::new(30., 30.));
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: bounds,
            color,
        });
        scene.create_picture(list, bounds)
    };
    let visible = make_picture(&mut scene, Offset::new(30., 44.), Color::WHITE);
    let invisible = make_picture(&mut scene, Offset::new(80., 90.), Color::BLACK);
    scene.set_children(translucent, vec![visible]);
    scene.set_children(hidden, vec![invisible]);
    scene.set_children(blur, vec![translucent, hidden]);
    scene.set_children(root, vec![blur]);
    scene.set_root(root);
    let frame = |scene: &mut LayerTree| {
        let draw = scene.flatten().expanded();
        let generation = draw
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCommand::PushBlur { generation, .. } => Some(*generation),
                _ => None,
            })
            .unwrap();
        let alphas = draw
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushOpacity { alpha, .. } => Some(*alpha),
                _ => None,
            })
            .collect::<Vec<_>>();
        let colors = draw
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { color, .. } => Some(*color),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(colors, [Color::WHITE]);
        (generation, alphas)
    };

    let (regular, alphas) = frame(&mut scene);
    assert_eq!(alphas, [0.5, 0.]);
    assert!(scene.set_debug_disable_opacity_layers(true));
    let (bypassed, alphas) = frame(&mut scene);
    assert_ne!(regular, bypassed);
    assert_eq!(alphas, [0.]);
    assert!(!scene.set_debug_disable_opacity_layers(true));
    assert_eq!(frame(&mut scene), (bypassed, vec![0.]));
    assert!(scene.set_debug_disable_opacity_layers(false));
    assert_eq!(frame(&mut scene), (regular, vec![0.5, 0.]));
}

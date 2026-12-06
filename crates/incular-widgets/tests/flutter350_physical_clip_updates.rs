use std::sync::Arc;

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_rendering::{ClipCoverage, PaintCommand, Path};
use incular_widgets::{
    BoxShape, PhysicalModel, PhysicalShape, Widget,
    internal::{Key, WidgetTree},
};

const SIZE: Size = Size {
    width: 100.,
    height: 40.,
};

#[derive(Clone, Copy)]
enum Surface {
    Model,
    OvalModel,
    Path,
}

impl Surface {
    fn widget(self, clip: Clip, child: Widget) -> Widget {
        match self {
            Self::Model => PhysicalModel::new(Color::WHITE, child)
                .clip_behavior(clip)
                .into(),
            Self::OvalModel => PhysicalModel::new(Color::WHITE, child)
                .shape(BoxShape::Circle)
                .clip_behavior(clip)
                .into(),
            Self::Path => PhysicalShape::new(inner_path(), Color::WHITE, child)
                .clip_behavior(clip)
                .into(),
        }
    }
}

fn inner_path() -> Arc<Path> {
    let mut path = Path::builder();
    path.move_to(Offset::new(20., 10.));
    path.line_to(Offset::new(80., 10.));
    path.line_to(Offset::new(80., 30.));
    path.line_to(Offset::new(20., 30.));
    path.close();
    Arc::new(path.build())
}

fn coverages(tree: &mut WidgetTree) -> Vec<ClipCoverage> {
    tree.paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushClipRRect { coverage, .. }
            | PaintCommand::PushClipOval { coverage, .. }
            | PaintCommand::PushClipPath { coverage, .. } => Some(*coverage),
            PaintCommand::PushClip { .. } => Some(ClipCoverage::HardEdge),
            _ => None,
        })
        .collect()
}

fn verify_replacement(surface: Surface) {
    let child_key = Key::from("physical-child");
    let child = Widget::box_(SIZE, Color::BLACK).with_key(child_key.clone());
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(surface.widget(Clip::None, child.clone()))
        .unwrap();
    let now = Instant::now();
    let bounds = Constraints::tight(SIZE);
    tree.layout(bounds).unwrap();
    tree.update_compositor(now).unwrap();
    let mounted_child = tree.element_with_key(&child_key).unwrap();
    let mounted_child_render = tree.render_id(mounted_child).unwrap();
    let mounted_render = tree.render_id(root).unwrap();
    assert!(coverages(&mut tree).is_empty());

    for (clip, expected) in [
        (Clip::AntiAlias, &[ClipCoverage::AntiAlias][..]),
        (
            Clip::AntiAliasWithSaveLayer,
            &[ClipCoverage::AntiAliasWithSaveLayer][..],
        ),
        (Clip::None, &[][..]),
    ] {
        tree.update(root, surface.widget(clip, child.clone()))
            .unwrap();
        tree.layout(bounds).unwrap();
        tree.update_compositor(now).unwrap();
        assert_eq!(tree.render_id(root), Some(mounted_render));
        assert_eq!(tree.element_with_key(&child_key), Some(mounted_child));
        assert_eq!(tree.render_id(mounted_child), Some(mounted_child_render));
        assert_eq!(coverages(&mut tree), expected, "{clip:?}");
        let display = tree.paint().expanded();
        let mut clips = Vec::new();
        let mut backing = 0;
        for command in display.commands() {
            match command {
                PaintCommand::PushClip { .. } => clips.push(ClipCoverage::HardEdge),
                PaintCommand::PushClipRRect { coverage, .. }
                | PaintCommand::PushClipOval { coverage, .. }
                | PaintCommand::PushClipPath { coverage, .. } => clips.push(*coverage),
                PaintCommand::PopClip => {
                    clips.pop().expect("physical clip restores its scope");
                }
                PaintCommand::ClipBacking { bounds, color } => {
                    assert_eq!(clips.last(), Some(&ClipCoverage::AntiAliasWithSaveLayer));
                    assert_eq!(Some(*bounds), inner_path().tight_bounds());
                    assert_eq!(*color, Color::WHITE);
                    backing += 1;
                }
                _ => {}
            }
        }
        assert!(clips.is_empty());
        assert_eq!(
            backing,
            usize::from(matches!(surface, Surface::Path) && clip == Clip::AntiAliasWithSaveLayer)
        );
    }
}

#[test]
fn physical_model_updates_clipping_on_the_existing_child() {
    verify_replacement(Surface::Model);
    verify_replacement(Surface::OvalModel);
}

#[test]
fn physical_shape_updates_clipping_on_the_existing_child() {
    verify_replacement(Surface::Path);
}

#[test]
fn only_the_custom_physical_shape_restricts_hit_testing_as_clip_mode_changes() {
    for (surface, hit_outside) in [(Surface::OvalModel, true), (Surface::Path, false)] {
        for clip in [Clip::None, Clip::AntiAlias] {
            let mut tree = WidgetTree::new();
            tree.mount(surface.widget(clip, Widget::box_(SIZE, Color::BLACK)))
                .unwrap();
            tree.layout(Constraints::tight(SIZE)).unwrap();
            assert_eq!(
                tree.hit_test(Offset::new(2., 2.)).is_some(),
                hit_outside,
                "{clip:?}"
            );
            assert!(tree.hit_test(Offset::new(50., 20.)).is_some(), "{clip:?}");
        }
    }
}

#[test]
fn physical_shape_matches_the_circle_tangent_in_an_eight_hundred_by_six_hundred_view() {
    use incular_core::Rect;
    use incular_widgets::{BorderSide, CircleBorder, ShapeBorder};

    let view = Size::new(800., 600.);
    let outline =
        CircleBorder::new(BorderSide::NONE).outer_path(Rect::from_origin_size(Offset::ZERO, view));
    let blue = Color::rgba(0, 0, 255, 255);
    let green = Color::rgba(0, 255, 0, 255);
    let mut tree = WidgetTree::new();
    tree.mount(
        PhysicalShape::new(
            outline,
            blue,
            Widget::box_(view, blue).with_key("physical-child"),
        )
        .shadow_color(green)
        .elevation(2.)
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(view)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let target = tree
        .render_id(tree.element_with_key(&Key::from("physical-child")).unwrap())
        .unwrap();
    for (x, y, expected) in [
        (99., 300., None),
        (100., 300., Some(target)),
        (100., 299., None),
        (100., 301., None),
    ] {
        assert_eq!(tree.hit_test(Offset::new(x, y)), expected, "({}, {})", x, y);
    }
}

#[test]
fn physical_shape_sends_its_circle_fill_shadow_color_and_elevation_to_painting() {
    use incular_core::Rect;
    use incular_rendering::Brush;
    use incular_widgets::{BorderSide, CircleBorder, ShapeBorder, SizedBox};

    let view = Size::new(800., 600.);
    let viewport = Rect::from_origin_size(Offset::ZERO, view);
    let circle = CircleBorder::new(BorderSide::NONE).outer_path(viewport);
    let blue = Color::rgba(0, 0, 255, 255);
    let green = Color::rgba(0, 255, 0, 255);
    let scene = |elevation| -> Widget {
        PhysicalShape::new(circle.clone(), blue, SizedBox::expand())
            .shadow_color(green)
            .elevation(elevation)
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(2.)).unwrap();
    for (elevation, dpr) in [(2., 1.), (2., 2.), (4., 2.), (0., 1.)] {
        tree.set_environment(incular_config::RuntimeEnvironment {
            scale_factor: dpr,
            ..Default::default()
        });
        tree.update(root, scene(elevation)).unwrap();
        tree.layout(Constraints::tight(view)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let display = tree.paint().expanded();
        let mut fills = display.commands().iter().filter_map(|op| match op {
            PaintCommand::FillPath {
                path,
                brush: Brush::Solid(color),
                ..
            } if *color == blue => Some(path),
            _ => None,
        });
        let fill = fills.next().unwrap();
        assert_eq!(fill.as_ref(), &circle);
        assert_eq!(
            fill.bounds(),
            Some(Rect::from_origin_size(
                Offset::new(100., 0.),
                Size::new(600., 600.)
            ))
        );
        assert!(fills.next().is_none());
        let shadows: Vec<_> = display
            .commands()
            .iter()
            .filter_map(|op| match op {
                PaintCommand::PushDropShadow { shadow, .. } => Some(shadow),
                _ => None,
            })
            .collect();
        if elevation == 0. {
            assert!(shadows.is_empty());
        } else {
            let [ambient, spot] = shadows.as_slice() else {
                panic!("expected ambient and spot shadows");
            };
            assert_eq!(ambient.color, Color::rgba(0, 0, 0, 18));
            assert_eq!(ambient.offset, Offset::ZERO);
            assert_eq!(spot.color, Color::rgba(0, 160, 0, 136));
            assert_eq!(spot.offset, Offset::new(0., elevation * dpr as f32));
        }
    }
}

#[test]
fn a_physical_shape_uses_its_retained_shape_clipper_at_each_size() {
    use std::rc::Rc;

    use incular_core::Rect;
    use incular_rendering::Brush;
    use incular_widgets::{BorderSide, CircleBorder, PhysicalShapeClipper, ShapeBorderClipper};

    let blue = Color::rgba(0, 0, 255, 255);
    let green = Color::rgba(0, 255, 0, 255);
    let child_key = Key::from("relative-physical-child");
    let circle = ShapeBorderClipper::new(Rc::new(CircleBorder::new(BorderSide::NONE)), None);
    let paint = PhysicalShape::new(
        circle.clone(),
        blue,
        Widget::box_(Size::new(42., 26.), Color::WHITE).with_key(child_key.clone()),
    )
    .shadow_color(green)
    .elevation(2.)
    .clip_behavior(Clip::HardEdge);
    let PhysicalShapeClipper::Shape(configured) = paint.clipper() else {
        panic!("a retained shape border is not a fixed path");
    };
    assert!(Rc::ptr_eq(&configured.shape, &circle.shape));
    assert_eq!(configured.text_direction, None);
    let mut tree = WidgetTree::new();
    tree.mount(paint.into()).unwrap();
    let child = tree.element_with_key(&child_key).unwrap();
    let target = tree.render_id(child).unwrap();

    for (size, origin, inside, outside) in [
        (
            Size::new(100., 40.),
            Offset::new(30., 0.),
            Offset::new(35., 20.),
            Offset::new(20., 20.),
        ),
        (
            Size::new(40., 100.),
            Offset::new(0., 30.),
            Offset::new(20., 35.),
            Offset::new(20., 20.),
        ),
        (
            Size::new(100., 40.),
            Offset::new(30., 0.),
            Offset::new(35., 20.),
            Offset::new(20., 20.),
        ),
    ] {
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        assert_eq!(tree.element_with_key(&child_key), Some(child));
        assert_eq!(tree.render_id(child), Some(target));
        assert_eq!(tree.element_layout_size(child), Some(size));
        assert_eq!(tree.hit_test(inside), Some(target));
        assert_eq!(tree.hit_test(outside), None);
        let display = tree.paint().expanded();
        let bounds = Rect::from_origin_size(origin, Size::new(40., 40.));
        let fills = display
            .commands()
            .iter()
            .filter_map(|op| match op {
                PaintCommand::FillPath {
                    path,
                    brush: Brush::Solid(color),
                    ..
                } if *color == blue => Some(path.bounds()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(fills, [Some(bounds)]);
        let shadow_masks = display
            .commands()
            .iter()
            .filter(|op| {
                matches!(
                    op,
                    PaintCommand::FillPath { path, brush: Brush::Solid(Color::WHITE), .. }
                        if path.bounds() == Some(bounds)
                )
            })
            .count();
        assert_eq!(shadow_masks, 2);
    }
}

#[test]
fn replacement_clipper_can_keep_the_existing_outline_until_size_changes() {
    use incular_core::Rect;
    use incular_rendering::Brush;
    use incular_widgets::{ClipShape, CustomClipper};

    struct ConditionalClip(f32);
    impl CustomClipper for ConditionalClip {
        fn get_clip(&self, size: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(self.0, 0.),
                Size::new(20., size.height),
            ))
        }
        fn should_reclip(&self, _: &Self) -> bool {
            false
        }
    }

    let blue = Color::rgba(0, 0, 255, 255);
    let green = Color::rgba(0, 255, 0, 255);
    let key = Key::from("child with existing clip");
    let scene = |left, color| {
        PhysicalShape::from_custom_clipper(
            ConditionalClip(left),
            color,
            Widget::box_(Size::new(20., 20.), Color::WHITE).with_key(key.clone()),
        )
        .clip_behavior(Clip::HardEdge)
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(0., blue)).unwrap();
    let child = tree.element_with_key(&key).unwrap();
    let target = tree.render_id(child).unwrap();
    let read_fill = |tree: &mut WidgetTree, width, color| {
        tree.layout(Constraints::tight(Size::new(width, 40.)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .find_map(|op| match op {
                PaintCommand::FillPath {
                    path,
                    brush: Brush::Solid(fill),
                    ..
                } if *fill == color => path.bounds(),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(read_fill(&mut tree, 60., blue).origin, Offset::ZERO);

    tree.update(root, scene(40., green)).unwrap();
    assert_eq!(read_fill(&mut tree, 60., green).origin, Offset::ZERO);
    assert_eq!(tree.hit_test(Offset::new(10., 20.)), Some(target));
    assert_eq!(tree.hit_test(Offset::new(50., 20.)), None);

    assert_eq!(
        read_fill(&mut tree, 80., green).origin,
        Offset::new(40., 0.)
    );
    assert_eq!(tree.hit_test(Offset::new(10., 20.)), None);
    assert_eq!(tree.hit_test(Offset::new(50., 20.)), Some(target));
    assert_eq!(tree.element_with_key(&key), Some(child));
}

//! `Icon` maps its path into the icon square: by the path's own bounds by
//! default, or by an icon set's authoring canvas (`view_box`) so the set's
//! built-in padding survives. Outline icon sets paint with a stroke that
//! scales with the icon.

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{PaintCommand, Path, Stroke};
use incular_widgets::internal::WidgetTree;
use incular_widgets::{Icon, PathView, Widget};

/// A square authored on a 24px canvas with 3px of padding on every side.
fn padded_square() -> Path {
    let mut builder = Path::builder();
    builder
        .move_to(Offset::new(3., 3.))
        .line_to(Offset::new(21., 3.))
        .line_to(Offset::new(21., 21.))
        .line_to(Offset::new(3., 21.))
        .close();
    builder.build()
}

fn painted(widget: Widget) -> Vec<PaintCommand> {
    let mut tree = WidgetTree::new();
    tree.mount(widget).expect("mount");
    tree.layout(Constraints::loose(Size::new(200., 200.)))
        .expect("layout");
    tree.paint().expanded().commands().to_vec()
}

fn assert_rect(got: Rect, want: Rect) {
    assert!(
        (got.origin.x - want.origin.x).abs() < 0.01
            && (got.origin.y - want.origin.y).abs() < 0.01
            && (got.size.width - want.size.width).abs() < 0.01
            && (got.size.height - want.size.height).abs() < 0.01,
        "{got:?} != {want:?}"
    );
}

#[test]
fn icon_without_a_view_box_fits_the_path_bounds() {
    let commands = painted(Icon::new(padded_square()).size(12.).into());
    let fill = commands
        .iter()
        .find_map(|command| match command {
            PaintCommand::FillPath { path, .. } => path.bounds(),
            _ => None,
        })
        .expect("filled icon");
    assert_rect(
        fill,
        Rect::from_origin_size(Offset::ZERO, Size::new(12., 12.)),
    );
}

#[test]
fn icon_view_box_keeps_the_icon_sets_padding() {
    let commands = painted(
        Icon::new(padded_square())
            .size(12.)
            .view_box(Rect::from_origin_size(Offset::ZERO, Size::new(24., 24.)))
            .into(),
    );
    let fill = commands
        .iter()
        .find_map(|command| match command {
            PaintCommand::FillPath { path, .. } => path.bounds(),
            _ => None,
        })
        .expect("filled icon");
    assert_rect(
        fill,
        Rect::from_origin_size(Offset::new(1.5, 1.5), Size::new(9., 9.)),
    );
}

#[test]
fn stroked_icon_scales_its_outline_and_does_not_fill() {
    let commands = painted(
        Icon::new(padded_square())
            .size(48.)
            .brush(Color::WHITE)
            .view_box(Rect::from_origin_size(Offset::ZERO, Size::new(24., 24.)))
            .stroke(Stroke {
                width: 2.,
                ..Stroke::default()
            })
            .into(),
    );
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PaintCommand::FillPath { .. })),
        "an outline icon is not filled"
    );
    let (bounds, width) = commands
        .iter()
        .find_map(|command| match command {
            PaintCommand::StrokePath { path, stroke, .. } => {
                Some((path.bounds().expect("bounds"), stroke.width))
            }
            _ => None,
        })
        .expect("stroked icon");
    assert_rect(
        bounds,
        Rect::from_origin_size(Offset::new(6., 6.), Size::new(36., 36.)),
    );
    assert!((width - 4.).abs() < 0.001, "stroke width {width}");
}

#[test]
fn path_view_is_public_and_paints_fill_and_stroke() {
    let commands = painted(
        PathView::new(padded_square())
            .fill(Color::BLACK)
            .stroke(Color::WHITE, Stroke::default())
            .size(Size::new(24., 24.))
            .into(),
    );
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, PaintCommand::FillPath { .. }))
    );
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, PaintCommand::StrokePath { .. }))
    );
}

#[test]
fn scoped_icon_size_precedence_matches_flutter() {
    use incular_widgets::{Center, IconTheme};

    for (theme, specified, expected) in [
        (None, None, 24.),
        (None, Some(96.), 96.),
        (Some(Some(36.)), None, 36.),
        (Some(Some(36.)), Some(48.), 48.),
        (Some(None), None, 24.),
    ] {
        let mut icon = Icon::new(Path::builder().build());
        if let Some(size) = specified {
            icon = icon.size(size);
        }
        let key = incular_widgets::internal::Key::Value(1);
        let mut child = Widget::from(icon).with_key(key.clone());
        if let Some(theme) = theme {
            let mut scope = IconTheme::new(child);
            if let Some(size) = theme {
                scope = scope.size(size);
            }
            child = scope.into();
        }
        let mut tree = WidgetTree::new();
        tree.mount(Center::new(child).into()).unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let id = tree.element_with_key(&key).unwrap();
        assert_eq!(
            tree.element_bounds(id).unwrap().size,
            Size::new(expected, expected)
        );
    }
}

#[test]
fn icon_scope_updates_retained_geometry_and_multiplies_color_opacity() {
    use incular_rendering::Brush;
    use incular_widgets::IconTheme;

    let icon = Icon::new(padded_square());
    let key = incular_widgets::internal::Key::Value(1);
    let gray = Color::rgba(102, 102, 102, 255);
    let explicit = Color::rgba(255, 0, 0, 127);
    let child = Widget::from(icon.clone()).with_key(key.clone());
    let first = IconTheme::new(child.clone())
        .color(gray)
        .opacity(0.5)
        .size(36.);
    let mut tree = WidgetTree::new();
    let root = tree.mount(first.into()).unwrap();
    let constraints = Constraints::loose(Size::new(800., 600.));
    tree.layout(constraints).unwrap();
    let id = tree.element_with_key(&key).unwrap();
    let paint = |tree: &mut WidgetTree| {
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCommand::FillPath {
                    path,
                    brush: Brush::Solid(color),
                    ..
                } => Some((path.bounds().unwrap(), *color)),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(tree.element_bounds(id).unwrap().size, Size::new(36., 36.));
    let (bounds, color) = paint(&mut tree);
    assert_eq!(bounds.size, Size::new(36., 36.));
    assert_eq!(color, Color::rgba(102, 102, 102, 128));

    let changed = IconTheme::new(child)
        .color(Color::WHITE)
        .opacity(0.25)
        .size(20.);
    tree.update(root, changed.into()).unwrap();
    tree.layout(constraints).unwrap();
    assert_eq!(tree.element_with_key(&key), Some(id));
    assert_eq!(tree.element_bounds(id).unwrap().size, Size::new(20., 20.));
    assert_eq!(paint(&mut tree).1, Color::rgba(255, 255, 255, 64));

    let next = IconTheme::new(Widget::from(icon.clone().brush(explicit)).with_key(key.clone()))
        .color(gray)
        .opacity(0.5)
        .size(48.);
    tree.update(root, next.into()).unwrap();
    tree.layout(constraints).unwrap();
    assert_eq!(tree.element_with_key(&key), Some(id));
    assert_eq!(tree.element_bounds(id).unwrap().size, Size::new(48., 48.));
    let (bounds, color) = paint(&mut tree);
    assert_eq!(bounds.size, Size::new(48., 48.));
    assert_eq!(color, Color::rgba(255, 0, 0, 64));

    let defaults = IconTheme::new(Widget::from(icon).with_key(key.clone()));
    tree.update(root, defaults.into()).unwrap();
    tree.layout(constraints).unwrap();
    assert_eq!(tree.element_with_key(&key), Some(id));
    assert_eq!(tree.element_bounds(id).unwrap().size, Size::new(24., 24.));
    assert_eq!(paint(&mut tree).1, Color::BLACK);
}

#[test]
fn icon_sizes_apply_the_media_scaler_only_when_the_icon_or_theme_opts_in() {
    use incular_config::RuntimeEnvironment;
    use incular_widgets::{Center, IconTheme, MediaQuery};

    for (icon_size, icon_scale, theme, expected) in [
        (None, Some(true), None, 48.),
        (Some(96.), Some(true), None, 192.),
        (None, None, Some((Some(36.), Some(true))), 72.),
        (Some(48.), Some(false), Some((Some(36.), Some(true))), 48.),
        (None, None, Some((None, None)), 24.),
    ] {
        let mut icon = Icon::new(Path::builder().build());
        if let Some(size) = icon_size {
            icon = icon.size(size);
        }
        if let Some(apply) = icon_scale {
            icon = icon.apply_text_scaling(apply);
        }
        let icon = Widget::from(icon).with_key("sized icon");
        let icon = if let Some((size, apply)) = theme {
            let mut theme = IconTheme::new(icon);
            if let Some(size) = size {
                theme = theme.size(size);
            }
            if let Some(apply) = apply {
                theme = theme.apply_text_scaling(apply);
            }
            theme.into()
        } else {
            icon
        };
        let data = RuntimeEnvironment {
            text_scale: 2.,
            ..Default::default()
        };
        let mut tree = WidgetTree::new();
        tree.mount(MediaQuery::new(data, Center::new(icon)).into())
            .unwrap();
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        let element = tree.element_with_key(&"sized icon".into()).unwrap();
        assert_eq!(
            tree.element_bounds(element).unwrap().size,
            Size::new(expected, expected),
            "extent {icon_size:?}, icon policy {icon_scale:?}, theme {theme:?}"
        );
    }
}

#[test]
fn a_media_scaler_change_resizes_only_the_opted_in_icon_without_replacing_it() {
    use incular_config::RuntimeEnvironment;
    use incular_widgets::{Center, Directionality, MediaQuery, Row, TextDirection};

    let scaled = Widget::from(Icon::new(Path::builder().build()).apply_text_scaling(true))
        .with_key("scaled");
    let regular = Widget::from(Icon::new(Path::builder().build())).with_key("regular");
    let content: Widget =
        Directionality::new(TextDirection::Ltr, Center::new(Row::new([scaled, regular]))).into();
    let scope = |scale| {
        Widget::from(MediaQuery::new(
            RuntimeEnvironment {
                text_scale: scale,
                ..Default::default()
            },
            content.clone(),
        ))
    };
    let limits = Constraints::tight(Size::new(800., 600.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scope(2.)).unwrap();
    tree.layout(limits).unwrap();
    let scaled = tree.element_with_key(&"scaled".into()).unwrap();
    let regular = tree.element_with_key(&"regular".into()).unwrap();
    assert_eq!(
        tree.element_bounds(scaled).unwrap().size,
        Size::new(48., 48.)
    );
    assert_eq!(
        tree.element_bounds(regular).unwrap().size,
        Size::new(24., 24.)
    );

    tree.update(root, scope(3.)).unwrap();
    tree.layout(limits).unwrap();
    assert_eq!(tree.element_with_key(&"scaled".into()), Some(scaled));
    assert_eq!(tree.element_with_key(&"regular".into()), Some(regular));
    assert_eq!(
        tree.element_bounds(scaled).unwrap().size,
        Size::new(72., 72.)
    );
    assert_eq!(
        tree.element_bounds(regular).unwrap().size,
        Size::new(24., 24.)
    );
}

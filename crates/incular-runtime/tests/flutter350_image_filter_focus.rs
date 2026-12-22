use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
    Transform,
};
use incular_platform::TextInputCommand;
use incular_rendering::{BlendMode, ColorFilter, ImageFilter, PaintCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{Align, EditableText, FocusNode, ImageFiltered};

#[test]
fn toggling_a_matrix_image_filter_keeps_the_editor_client_and_selection() {
    let shift = Transform::translation(Offset::new(24., 0.));
    check_focus(ImageFilter::matrix(shift), Some(shift), false);
}

#[test]
fn a_singular_paint_filter_does_not_make_a_focused_editor_inert() {
    let collapsed = Transform::scale(0.);
    check_focus(ImageFilter::matrix(collapsed), Some(collapsed), false);
}

#[test]
fn toggling_color_and_composed_image_filters_keeps_the_editor_client_and_selection() {
    let color = ImageFilter::color(
        ColorFilter::mode(Color::rgba(255, 0, 0, 255), BlendMode::SrcIn).unwrap(),
    );
    let shift = Transform::translation(Offset::new(24., 0.));
    check_focus(color.clone(), None, true);
    check_focus(
        ImageFilter::compose(ImageFilter::matrix(shift), color),
        Some(shift),
        true,
    );
}

#[test]
fn changing_filter_families_and_composition_keeps_the_same_editor_client() {
    let shift = Transform::translation(Offset::new(24., 0.));
    let matrix = ImageFilter::matrix(shift);
    let color = ImageFilter::color(
        ColorFilter::mode(Color::rgba(255, 0, 0, 255), BlendMode::SrcIn).unwrap(),
    );
    let combined = ImageFilter::compose(matrix.clone(), color.clone());
    check_focus_updates([
        (matrix.clone(), Some(shift), false, true),
        (color.clone(), None, true, true),
        (combined, Some(shift), true, true),
        (color, None, true, false),
        (matrix, Some(shift), false, true),
    ]);
}

type FilterUpdate = (ImageFilter, Option<Transform>, bool, bool);
type FilterOrUniformBlurUpdate = (Option<ImageFilter>, Option<Transform>, bool, bool);

#[test]
fn switching_the_uniform_blur_constructor_does_not_remount_the_focused_editor() {
    let shift = Transform::translation(Offset::new(24., 0.));
    check_focus_updates_with_uniform_blur([
        (None, None, false, true),
        (Some(ImageFilter::matrix(shift)), Some(shift), false, true),
        (None, None, false, false),
        (None, None, false, true),
    ]);
}

fn check_focus(filter: ImageFilter, matrix: Option<Transform>, color: bool) {
    check_focus_updates(
        [true, false, true, false].map(|enabled| (filter.clone(), matrix, color, enabled)),
    );
}

fn check_focus_updates<const N: usize>(updates: [FilterUpdate; N]) {
    check_focus_updates_with_uniform_blur(
        updates.map(|(filter, matrix, color, enabled)| (Some(filter), matrix, color, enabled)),
    );
}

fn check_focus_updates_with_uniform_blur<const N: usize>(updates: [FilterOrUniformBlurUpdate; N]) {
    let mut updates = updates.into_iter();
    let (initial, matrix, color, enabled) = updates.next().unwrap();
    let controller = TextEditingController::with_text("draft");
    let focus = FocusNode::new();
    let bounds = Constraints::tight(Size::new(180., 40.));
    let scene = |filter: Option<ImageFilter>, enabled| {
        let child = EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .focus_node(focus.clone());
        let filtered = match filter {
            Some(filter) => ImageFiltered::new(filter, child).unwrap(),
            None => ImageFiltered::blur(3., child),
        };
        Align::new(Alignment::TOP_LEFT, filtered.enabled(enabled)).into()
    };
    let initial_blur = initial.is_none() && enabled;
    let mut runtime = Runtime::new(scene(initial, enabled)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    let (first, _) = runtime.run_frame(bounds).unwrap();
    check_stages(first.commands(), matrix, color);
    check_uniform_blur(first.commands(), initial_blur);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(8., 8.),
        });
    }
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    let field = runtime
        .focused_element()
        .expect("first tap focuses real editor");
    let render = runtime.tree().render_id(field).unwrap();
    let filter_owner = runtime.tree().parent(field).unwrap();
    let owner_render = runtime.tree().render_id(filter_owner).unwrap();
    let geometry = runtime.tree().element_layout_size(field).unwrap();
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    let range = TextSelection::new(1, 3);
    controller.set_selection(range);
    runtime.run_frame(bounds).unwrap();
    let _ = runtime.take_text_input_commands();

    for (filter, matrix, color, enabled) in updates {
        let uniform_blur = filter.is_none() && enabled;
        runtime
            .schedule_update(root, scene(filter, enabled))
            .unwrap();
        let (display, _) = runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.focused_element(), Some(field), "enabled={enabled}");
        assert_eq!(runtime.tree().render_id(field), Some(render));
        assert_eq!(runtime.tree().parent(field), Some(filter_owner));
        assert_eq!(runtime.tree().render_id(filter_owner), Some(owner_render));
        assert_eq!(runtime.tree().element_layout_size(field), Some(geometry));
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
        assert!(focus.has_primary_focus());
        assert_eq!(controller.selection(), range);
        check_stages(
            display.commands(),
            matrix.filter(|_| enabled),
            enabled && color,
        );
        check_uniform_blur(display.commands(), uniform_blur);
        assert!(
            !runtime
                .take_text_input_commands()
                .iter()
                .any(|command| matches!(
                    command,
                    TextInputCommand::SetClient { .. }
                        | TextInputCommand::Hide { .. }
                        | TextInputCommand::Clear { .. }
                ))
        );
    }
    let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
        KeyboardKey::Named(NamedKey::Backspace),
        Code::Backspace,
    )));
    assert_eq!(controller.text(), "dft");
}

fn check_uniform_blur(commands: &[PaintCommand], expected: bool) {
    let sigmas: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushBlur { blur, .. } => Some(*blur),
            _ => None,
        })
        .collect();
    let blur = expected.then_some(incular_rendering::GaussianBlur::uniform(3.));
    assert_eq!(sigmas, blur.as_slice());
}

fn check_stages(commands: &[PaintCommand], matrix: Option<Transform>, color: bool) {
    let matrices: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushMatrixFilter { matrix, .. } => Some(**matrix),
            _ => None,
        })
        .collect();
    assert_eq!(matrices, matrix.into_iter().collect::<Vec<_>>());
    assert_eq!(
        commands
            .iter()
            .filter(|command| matches!(command, PaintCommand::PushColorFilter { .. }))
            .count(),
        usize::from(color)
    );
}

#[test]
fn a_matrix_filter_moves_only_paint_not_the_hit_and_semantics_geometry() {
    use incular_core::Rect;
    use incular_widgets::{GestureDetector, HitTestBehavior, Semantics};
    use std::{cell::Cell, rc::Rc};

    let taps = Rc::new(Cell::new(0));
    let shift = Transform::translation(Offset::new(24., 0.));
    let size = Size::new(20., 15.);
    let scene = |enabled| {
        let taps = taps.clone();
        let target = GestureDetector::new(incular_widgets::Widget::box_(
            size,
            Color::rgba(255, 0, 0, 255),
        ))
        .behavior(HitTestBehavior::Opaque)
        .on_tap(move || taps.set(taps.get() + 1));
        let target = Semantics::new(target)
            .container(true)
            .label("filter contact");
        Align::new(
            Alignment::TOP_LEFT,
            ImageFiltered::new(ImageFilter::matrix(shift), target)
                .unwrap()
                .enabled(enabled),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    runtime.set_platform_semantics_enabled(true);
    let bounds = Constraints::tight(Size::new(60., 40.));
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    let mut original = None;
    for enabled in [true, false, true] {
        runtime.schedule_update(root, scene(enabled)).unwrap();
        let (display, _) = runtime.run_frame(bounds).unwrap();
        check_stages(display.commands(), enabled.then_some(shift), false);
        let (_, semantic) = runtime
            .tree()
            .semantics()
            .iter()
            .find(|(_, semantic)| semantic.label.as_deref() == Some("filter contact"))
            .expect("the logical target is published");
        assert_eq!(semantic.bounds, Rect::from_origin_size(Offset::ZERO, size));
        let id = semantic.id;
        if let Some(expected) = original {
            assert_eq!(
                id, expected,
                "toggling the effect does not replace the semantic ID"
            );
        } else {
            original = Some(id);
        }
        let before = taps.get();
        for point in [Offset::new(5., 5.), Offset::new(29., 5.)] {
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                let _ = runtime.handle_input(InputEvent::Pointer {
                    phase,
                    position: point,
                });
            }
            runtime.run_frame(bounds).unwrap();
            assert_eq!(taps.get(), before + 1, "enabled={enabled}, point={point:?}");
        }
    }
}

#[test]
fn a_general_blur_keeps_its_layer_on_parameter_updates_but_not_when_disabled() {
    use incular_widgets::{Widget, internal::WidgetTree};

    let shape = |sigma, enabled| {
        ImageFiltered::new(
            ImageFilter::blur(sigma, sigma),
            Widget::box_(Size::new(20., 15.), Color::WHITE),
        )
        .unwrap()
        .enabled(enabled)
        .into()
    };
    let constraints = Constraints::tight(Size::new(60., 40.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(shape(5., true)).unwrap();
    tree.layout(constraints).unwrap();
    let _ = tree.paint();
    let layer = tree.render_compositing_layer(root).unwrap();
    let render = tree.render_id(root).unwrap();

    tree.update(root, shape(10., true)).unwrap();
    tree.layout(constraints).unwrap();
    let _ = tree.paint();
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(tree.render_compositing_layer(root), Some(layer));

    tree.update(root, shape(10., false)).unwrap();
    tree.layout(constraints).unwrap();
    let _ = tree.paint();
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(tree.render_compositing_layer(root), None);
    assert!(!tree.compositor_layers().contains(layer));
}

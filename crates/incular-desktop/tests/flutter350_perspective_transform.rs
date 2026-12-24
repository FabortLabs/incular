#![cfg(target_os = "linux")]

use incular_config::{Alignment, Constraints};
use incular_core::{Color, Matrix4, Size};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, ColoredBox, RepaintBoundary, SizedBox, Transform, Widget, internal::WidgetTree,
};

fn widget(matrix: Matrix4) -> Widget {
    let colored = SizedBox::square(100.).child(ColoredBox::empty(Color::rgba(0, 0, 255, 255)));
    RepaintBoundary::new(Align::new(
        Alignment::TOP_LEFT,
        Transform::from_matrix4(matrix, colored).unwrap(),
    ))
    .into()
}

#[test]
fn retained_perspective_paints_the_projected_plane_instead_of_the_affine_rectangle() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for the mounted perspective capture: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut values = *Matrix4::IDENTITY.columns();
    values[7] = 0.01;
    let projective = Matrix4::from_columns(values);
    let mut tree = WidgetTree::new();
    let root = tree.mount(widget(projective)).unwrap();
    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    for matrix in [projective, Matrix4::IDENTITY, projective] {
        tree.update(root, widget(matrix)).unwrap();
        tree.layout(Constraints::tight(Size::new(200., 150.)))
            .unwrap();
        let _ = tree.paint();
        let scene = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (200, 150));
        let pixel = |x: usize, y: usize| -> [u8; 4] {
            let at = (y * 200 + x) * 4;
            image.rgba8[at..at + 4].try_into().unwrap()
        };
        assert_eq!(pixel(25, 30), BLUE);
        assert_eq!(pixel(125, 30), CLEAR);
        let covered_only_without_projection = if matrix == projective { CLEAR } else { BLUE };
        assert_eq!(pixel(80, 30), covered_only_without_projection);
        assert_eq!(pixel(30, 70), covered_only_without_projection);
    }
}

#[test]
fn cylindrical_projection_rasters_identically_with_or_without_a_child_boundary() {
    use incular_core::{CylindricalOrientation, Offset, Rect};
    use incular_rendering::Canvas;
    use incular_widgets::CustomPaint;

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for cylindrical capture: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let bounds = Size::new(800., 600.);
    let ink = Rect::from_origin_size(Offset::new(200., 200.), Size::new(10., 10.));
    let mut canvas = Canvas::default();
    canvas.rect(ink, Color::rgba(255, 0, 0, 255));
    let inside: Widget = CustomPaint::new(Size::ZERO, canvas.finish()).into();
    let scene = |composited, angle| {
        let child = if composited {
            RepaintBoundary::new(inside.clone()).into()
        } else {
            inside.clone()
        };
        let matrix = Matrix4::cylindrical_projection_with(
            100.,
            angle,
            0.003,
            CylindricalOrientation::Vertical,
        );
        Widget::from(RepaintBoundary::new(
            Transform::from_matrix4(matrix, child).unwrap(),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(true, 0.)).unwrap();
    let mut capture = |composited, angle| {
        tree.update(root, scene(composited, angle)).unwrap();
        tree.layout(Constraints::tight(bounds)).unwrap();
        let _ = tree.paint();
        let elements = tree.element_count();
        let picture = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let image = renderer.capture_layer_image(&picture).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        (elements, image)
    };

    let mut angle = 0.;
    let mut samples = 0;
    while angle <= std::f64::consts::FRAC_PI_4 {
        let (with, layered) = capture(true, angle);
        let (without, plain) = capture(false, angle);
        assert_eq!(
            with,
            without + 1,
            "the child boundary really mounted at {angle}"
        );
        assert!(
            layered.rgba8.as_chunks::<4>().0.contains(&[255, 0, 0, 255]),
            "visible red at {angle}"
        );
        // Compare all pixels, including the antialiased edge and clear
        // surroundings, without retaining a sweep's worth of images.
        let first_diff = layered
            .rgba8
            .iter()
            .zip(&plain.rgba8)
            .position(|(a, b)| a != b);
        assert_eq!(first_diff, None, "wgpu readbacks differ at angle {angle}");
        samples += 1;
        angle += 0.01;
    }
    assert_eq!(samples, 79);
}

#[test]
fn projected_editor_handles_rasterize_at_their_view_space_tips() {
    use incular_config::TextDirection;
    use incular_core::{Offset, Rect, Transform as Affine};
    use incular_rendering::LayerTree;
    use incular_runtime::{Runtime, TextShortcutPlatform};
    use incular_widgets::{
        EditableText, FocusNode, Positioned, Stack, TextEditingController, TextSelection, TextStyle,
    };

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for selection handle capture: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let controller = TextEditingController::with_text("abcdefghij");
    let selection = TextSelection::new(2, 8);
    controller.set_selection(selection);
    let focus = FocusNode::new();
    const START: Color = Color::rgba(231, 51, 22, 255);
    const END: Color = Color::rgba(27, 84, 227, 255);
    let editor = EditableText::new(controller.clone())
        .autofocus(true)
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::new().font_size(14.))
        .show_selection_handles(true)
        .selection_handles_builder(|_, handles| {
            let marker = |color, key, anchor: Offset| {
                Widget::from(
                    Positioned::new(ColoredBox::new(color, SizedBox::square(20.)))
                        .left(anchor.x)
                        .top(anchor.y),
                )
                .with_key(key)
            };
            Stack::new([
                marker(START, "start pixels", handles.start.anchor),
                marker(END, "end pixels", handles.end.unwrap().anchor),
            ])
            .alignment(Alignment::TOP_LEFT)
            .into()
        });
    let editor: Widget = editor.into();
    let scene = |coefficient| {
        let mut matrix = *Matrix4::IDENTITY.columns();
        matrix[7] = coefficient;
        let editor = SizedBox::new().width(160.).child(editor.clone());
        Widget::from(Align::new(
            Alignment::TOP_LEFT,
            Transform::from_matrix4(Matrix4::from_columns(matrix), editor).unwrap(),
        ))
    };
    let mut runtime = Runtime::new(scene(0.01)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let size = Size::new(240., 120.);
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    let view = Constraints::tight(size);
    let initial = incular_core::time::Instant::now();
    runtime.run_frame_at(view, initial).unwrap();
    let root = runtime.tree().root().unwrap();
    let mut retained = None;
    for (index, coefficient) in [0.01, 0., -0.01, 0.01].into_iter().enumerate() {
        runtime.schedule_update(root, scene(coefficient)).unwrap();
        let (paint, _) = runtime
            .run_frame_at(
                view,
                initial + std::time::Duration::from_millis(180 * (index as u64 + 1)),
            )
            .unwrap();
        let tree = runtime.tree();
        let markers =
            ["start pixels", "end pixels"].map(|key| tree.element_with_key(&key.into()).unwrap());
        if let Some(first) = retained {
            assert_eq!(
                markers, first,
                "projection changes must not remount handles"
            );
        } else {
            retained = Some(markers);
        }
        assert!(focus.has_primary_focus());
        let editor = runtime.focused_element().unwrap();
        let endpoints = tree
            .editable_selection_endpoints(editor, selection, controller.caret_affinity())
            .unwrap();
        let [start, end] = endpoints.as_slice() else {
            panic!("expected two local selection endpoints")
        };

        let mut layers = LayerTree::new();
        let root = layers.create_transform(Affine::IDENTITY);
        let picture = layers.create_picture(paint, bounds);
        layers.set_root(root);
        layers.set_children(root, vec![picture]);
        let frame = layers
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let image = renderer.capture_layer_image(&frame).unwrap();
        assert_eq!((image.width, image.height), (240, 120));
        for (tip, rgba) in [
            (start.point, [231, 51, 22, 255]),
            (end.point, [27, 84, 227, 255]),
        ] {
            let divisor = 1. + tip.y * coefficient as f32;
            let (x0, y0) = (tip.x / divisor, tip.y / divisor);
            for (index, pixel) in image.rgba8.as_chunks::<4>().0.iter().enumerate() {
                let x = (index % 240) as f32 + 0.5;
                let y = (index / 240) as f32 + 0.5;
                // Fractional rectangle edges contribute partial coverage.
                // Check all fully covered and fully uncovered pixel areas,
                // leaving the one-pixel antialiasing band unclassified.
                let inside =
                    (x0 + 0.5..=x0 + 19.5).contains(&x) && (y0 + 0.5..=y0 + 19.5).contains(&y);
                let outside =
                    !(x0 - 0.5..=x0 + 20.5).contains(&x) || !(y0 - 0.5..=y0 + 20.5).contains(&y);
                if inside || outside {
                    assert_eq!(
                        *pixel == rgba,
                        inside,
                        "coefficient {coefficient}: ({x}, {y}); got {pixel:?}, marker {rgba:?}"
                    );
                }
            }
        }
    }
}

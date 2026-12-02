use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform, time::Instant};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{Application, ProfilerMode, RenderFrameMetrics};
use incular_widgets::{
    Directionality, PerformanceOverlay, TextDirection, Widget, internal::TranslationController,
};

fn panel_bounds(list: &DisplayList) -> Rect {
    let mut transforms = vec![Transform::IDENTITY];
    let mut panel = None;
    for op in list.commands() {
        match op {
            PaintCommand::PushTransform { transform } => {
                transforms.push(transforms.last().unwrap().then(*transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::RRect {
                rrect,
                brush: Brush::Solid(color),
            } if *color == Color::rgba(12, 14, 18, 216) => {
                assert!(panel.is_none());
                panel = Some(transforms.last().unwrap().transform_rect_bbox(rrect.rect));
            }
            _ => {}
        }
    }
    panel.expect("installed performance panel paints a retained background")
}

#[test]
fn relocating_an_installed_performance_overlay_reuses_its_layer_content() {
    let offset = TranslationController::new();
    let mut app = Application::new({
        let offset = offset.clone();
        move |_| {
            Directionality::new(
                TextDirection::Ltr,
                Widget::translate(offset.clone(), PerformanceOverlay::new().into()),
            )
            .into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    let frame = |app: &mut Application| {
        app.run_window_frame_at(
            window,
            Constraints::tight(Size::new(400., 300.)),
            Instant::now(),
        )
        .unwrap()
        .unwrap()
    };
    app.set_profiler_mode(ProfilerMode::Diagnostic);
    let _ = frame(&mut app);
    app.install_performance_overlay(window).unwrap();
    let _ = frame(&mut app);
    app.note_presented(window, true);
    app.note_render_metrics(
        window,
        RenderFrameMetrics {
            draw_calls: 4,
            ..Default::default()
        },
        None,
    );
    assert_eq!(
        app.performance_hub().snapshot().windows[0]
            .render
            .draw_calls,
        4
    );

    let (base_frame, _) = frame(&mut app);
    let base = panel_bounds(&base_frame);
    let shift = Offset::new(11., 9.);
    assert!(offset.set_offset(shift));
    let (moved_frame, stats) = frame(&mut app);
    let moved = panel_bounds(&moved_frame);
    assert_eq!(moved.origin, base.origin + shift);
    assert_eq!(moved.size, base.size);
    assert_eq!(stats.laid_out_render_objects, 0);
    assert_eq!(stats.repainted_render_objects, 0);
    assert!(!offset.set_offset(shift));
    assert_eq!(panel_bounds(&frame(&mut app).0), moved);
}

#[test]
fn standalone_overlay_can_enable_and_release_metrics_without_manual_installation() {
    use incular_runtime::Signal;

    let enabled = Signal::new(false);
    let mut app = Application::new({
        let enabled = enabled.clone();
        move |_| {
            if enabled.get() {
                PerformanceOverlay::all_enabled().into()
            } else {
                PerformanceOverlay.into()
            }
        }
    })
    .unwrap();
    let window = app.primary_window();
    let frame = |app: &mut Application| {
        app.run_window_frame_at(
            window,
            Constraints::tight(Size::new(800., 600.)),
            Instant::now(),
        )
        .unwrap()
        .unwrap()
        .0
    };
    let contains_panel = |frame: &DisplayList| {
        frame.commands().iter().any(|command| {
            matches!(
                command,
                PaintCommand::RRect { brush: Brush::Solid(color), .. }
                    if *color == Color::rgba(12, 14, 18, 216)
            )
        })
    };
    assert!(!contains_panel(&frame(&mut app)));
    assert!(!app.performance_hub().observed());

    enabled.set(true);
    assert!(contains_panel(&frame(&mut app)));
    assert!(app.performance_hub().observed());

    enabled.set(false);
    assert!(!contains_panel(&frame(&mut app)));
    assert!(!app.performance_hub().observed());
}

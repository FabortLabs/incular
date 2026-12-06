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
    for op in list.expanded().commands() {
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
        frame.expanded().commands().iter().any(|command| {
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

#[test]
fn masked_overlay_uses_the_application_hubs_sample_and_releases_observation() {
    use incular_runtime::{GpuSample, Signal};
    use incular_widgets::{Center, PerformanceOverlayOption};

    let mask = Signal::new(0_u32);
    let mut app = Application::new({
        let mask = mask.clone();
        move |_| Center::new(PerformanceOverlay::with_options_mask(mask.get())).into()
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
        .0
    };
    let graph_rects = |list: &DisplayList| {
        list.expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { rect, color } => Some((rect.size, *color)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(graph_rects(&frame(&mut app)).is_empty());
    assert!(!app.performance_hub().observed());

    mask.set(PerformanceOverlayOption::VisualizeRasterizerStatistics.mask());
    let _ = frame(&mut app);
    assert!(app.performance_hub().observed());
    app.note_render_metrics(
        window,
        RenderFrameMetrics::default(),
        Some(GpuSample {
            supported: true,
            frame: 17,
            main_pass_us: 8_000.,
        }),
    );
    app.performance_hub().publish(app.performance_snapshot());
    let rects = graph_rects(&frame(&mut app));
    assert_eq!(rects.len(), 2);
    assert_eq!(
        rects[0],
        (Size::new(400., 80.), Color::rgba(12, 14, 18, 216))
    );
    assert_ne!(rects[1].1, rects[0].1);
    assert!(rects[1].0.width > 0. && rects[1].0.width < 400. && rects[1].0.height > 0.);

    mask.set(0);
    assert!(graph_rects(&frame(&mut app)).is_empty());
    assert!(!app.performance_hub().observed());
}

#[test]
fn selected_overlay_paints_only_requested_rows_and_live_samples() {
    use incular_runtime::{
        BudgetStatistics, FrameRecord, FrameTimings, GpuSample, PerformanceSnapshot, Signal,
        WindowPerformance,
    };
    use incular_widgets::{Center, PerformanceOverlayOption as OptionBit, SizedBox};

    const BACKGROUND: Color = Color::rgba(12, 14, 18, 216);
    const WITHIN_BUDGET: Color = Color::rgba(81, 200, 137, 255);
    const OVER_BUDGET: Color = Color::rgba(239, 98, 105, 255);

    let mask = Signal::new(
        OptionBit::VisualizeEngineStatistics.mask()
            | OptionBit::VisualizeRasterizerStatistics.mask(),
    );
    let mut app = Application::new({
        let mask = mask.clone();
        move |_| {
            Directionality::new(
                TextDirection::Ltr,
                Center::new(
                    SizedBox::new()
                        .width(120.)
                        .child(PerformanceOverlay::with_options_mask(mask.get())),
                ),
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
        .0
    };
    let rects = |list: &DisplayList| {
        list.expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Rect { rect, color } => Some((rect.size, *color)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let colors = |list: &DisplayList| {
        rects(list)
            .into_iter()
            .map(|(_, color)| color)
            .collect::<Vec<_>>()
    };
    let mut snapshot = PerformanceSnapshot {
        budget: BudgetStatistics {
            budget_us: Some(16_000.),
            ..Default::default()
        },
        windows: vec![WindowPerformance {
            latest: Some(FrameRecord {
                frame: 1,
                timings: FrameTimings {
                    cpu_total: 8_000,
                    ..Default::default()
                },
                ..Default::default()
            }),
            gpu: Some(GpuSample {
                supported: true,
                frame: 1,
                main_pass_us: 24_000.,
            }),
            ..Default::default()
        }],
        ..Default::default()
    };
    let _ = frame(&mut app);
    assert!(app.performance_hub().observed());
    app.performance_hub().publish(snapshot.clone());

    // Rasterizer row first, then engine; each a background and one sample.
    let both = frame(&mut app);
    assert_eq!(
        colors(&both),
        [BACKGROUND, OVER_BUDGET, BACKGROUND, WITHIN_BUDGET]
    );
    assert_eq!(rects(&both)[0].0, Size::new(120., 80.));

    snapshot.windows[0].gpu = None;
    app.performance_hub().publish(snapshot);
    mask.set(OptionBit::DisplayEngineStatistics.mask());
    let engine_only = frame(&mut app);
    assert_eq!(rects(&engine_only), [(Size::new(120., 80.), BACKGROUND)]);
    assert!(
        engine_only
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::GlyphRun { .. }))
    );

    mask.set(0);
    assert!(colors(&frame(&mut app)).is_empty());
    assert!(!app.performance_hub().observed());
}

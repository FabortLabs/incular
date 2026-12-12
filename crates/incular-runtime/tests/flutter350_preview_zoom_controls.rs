use std::time::Duration;

use incular_config::{Constraints, TextDirection};
use incular_controls::widget_previews::PreviewZoomControls;
use incular_core::{InputEvent, Offset, PointerPhase, Size, Transform, time::Instant};
use incular_runtime::Runtime;
use incular_semantics::Role;
use incular_widgets::{Directionality, TransformationController};

struct Fixture {
    runtime: Runtime,
    controller: TransformationController,
    now: Instant,
}

impl Fixture {
    fn new() -> Self {
        let controller = TransformationController::new();
        let mut runtime = Runtime::new(
            Directionality::new(
                TextDirection::Ltr,
                PreviewZoomControls::new(controller.clone()),
            )
            .into(),
        )
        .unwrap();
        runtime.set_platform_semantics_enabled(true);
        let mut scene = Self {
            runtime,
            controller,
            now: Instant::now(),
        };
        scene.frame();
        scene
    }

    fn frame(&mut self) {
        self.now += Duration::from_millis(20);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(520., 60.)), self.now)
            .unwrap();
    }

    fn point(&self, key: &str) -> Offset {
        let tree = self.runtime.tree();
        let id = tree.element_with_key(&key.into()).unwrap();
        let rect = tree.element_bounds(id).unwrap();
        rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.)
    }

    fn tap(&mut self, key: &str) {
        let point = self.point(key);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            self.now += Duration::from_millis(1);
            let _ = self.runtime.handle_input_at(
                InputEvent::Pointer {
                    phase,
                    position: point,
                },
                self.now,
            );
        }
        self.frame();
    }

    fn assert_scale(&self, scale: f32, label: &str) {
        assert_eq!(self.controller.value().coefficients()[0], f64::from(scale));
        let tree = self.runtime.tree().semantics();
        let (_, slider) = tree
            .iter()
            .find(|(_, node)| node.role == Role::Slider)
            .unwrap();
        assert_eq!(slider.state.numeric_value, Some(f64::from(scale)));
        assert!(
            tree.iter()
                .any(|(_, node)| node.label.as_deref() == Some(label)),
            "{} lacks percentage {label}",
            self.runtime.tree().semantics_debug_dump()
        );
    }
}

#[test]
fn preview_zoom_initializes_to_one_and_bound_buttons_are_inert() {
    let mut scene = Fixture::new();
    scene.assert_scale(1., "100%");
    let tree = scene.runtime.tree().semantics();
    for name in ["Zoom in", "Zoom out", "Reset zoom"] {
        assert!(
            tree.iter()
                .any(|(_, node)| node.state.tooltip.as_deref() == Some(name))
        );
    }
    scene.tap("preview.zoom.out");
    scene.tap("preview.zoom.reset");
    scene.assert_scale(1., "100%");
}

#[test]
fn preview_zoom_buttons_move_in_linear_quarters() {
    let mut scene = Fixture::new();
    for (key, scale, label) in [
        ("preview.zoom.in", 1.25, "125%"),
        ("preview.zoom.in", 1.5, "150%"),
        ("preview.zoom.out", 1.25, "125%"),
        ("preview.zoom.out", 1., "100%"),
    ] {
        scene.tap(key);
        scene.assert_scale(scale, label);
    }
}

#[test]
fn reset_uses_identity_and_removes_preview_translation_too() {
    let mut scene = Fixture::new();
    scene.tap("preview.zoom.in");
    scene.tap("preview.zoom.in");
    scene.assert_scale(1.5, "150%");
    scene
        .controller
        .set_value(Transform::from_coefficients([1.5, 0., 0., 1.5, 12., -8.]));
    scene.frame();
    scene.tap("preview.zoom.reset");
    assert_eq!(scene.controller.value(), Transform::IDENTITY);
    scene.assert_scale(1., "100%");
}

#[test]
fn external_transform_changes_refresh_the_slider_and_visible_percentage() {
    let mut scene = Fixture::new();
    scene.assert_scale(1., "100%");
    scene.controller.set_value(Transform::scale(2.5));
    scene.frame();
    scene.assert_scale(2.5, "250%");
}

#[test]
fn slider_is_live_and_the_upper_button_clamps_without_overshooting() {
    let mut scene = Fixture::new();
    scene.tap("preview.zoom.slider");
    assert!(scene.controller.value().coefficients()[0] > 1.);
    scene.controller.set_value(Transform::scale(3.875));
    scene.frame();
    scene.tap("preview.zoom.in");
    scene.assert_scale(4., "400%");
    scene.tap("preview.zoom.in");
    scene.assert_scale(4., "400%");
}

#[test]
fn accessibility_steps_the_slider_without_rounding_the_shared_transform_to_the_track_step() {
    use incular_semantics::SemanticAction;

    let mut scene = Fixture::new();
    scene.controller.set_value(Transform::scale(1.253_125));
    scene.frame();
    scene.assert_scale(1.253_125, "125%");
    let (slider, _) = scene
        .runtime
        .tree()
        .semantics()
        .iter()
        .find(|(_, node)| node.role == Role::Slider)
        .unwrap();
    assert!(
        scene
            .runtime
            .dispatch_semantic_action(slider, SemanticAction::Increment)
    );
    scene.frame();
    let increment = if cfg!(any(target_os = "ios", target_os = "macos")) {
        0.3
    } else {
        0.15
    };
    let actual = scene.controller.value().coefficients()[0] as f32;
    assert!((actual - (1.253_125 + increment)).abs() < 0.000_001);
}

#[test]
fn preview_card_controls_fit_all_six_upstream_window_widths_and_still_work() {
    use incular_config::{Brightness, EdgeInsets, MainAxisSize};
    use incular_controls::widget_previews::PreviewCardControls;
    use incular_core::{Rect, ValueNotifier};
    use incular_widgets::{
        Builder, Column, Padding, Text, Widget,
        widget_previews::{PreviewBuilder, ZoomablePreviewArea, restart::PreviewSoftRestart},
    };

    for width in [250., 300., 350., 400., 520., 560.] {
        let transform = TransformationController::new();
        let brightness = ValueNotifier::new(Brightness::Light);
        let restart = PreviewSoftRestart::default();
        let content = PreviewBuilder::new().build().compose_with_restart(
            || {
                Builder::new(|context| {
                    Text::new(match context.media_query_platform_brightness().unwrap() {
                        Brightness::Light => "Light preview content",
                        Brightness::Dark => "Dark preview content",
                    })
                    .into()
                })
                .into()
            },
            brightness.clone(),
            &restart,
        );
        let card = Column::new([
            Widget::from(ZoomablePreviewArea::new(content, transform.clone())),
            PreviewCardControls::new(transform.clone(), brightness.clone(), restart.clone()).into(),
        ])
        .main_axis_size(MainAxisSize::Min);
        let root = Directionality::new(
            TextDirection::Ltr,
            Padding::new(EdgeInsets::symmetric(32., 16.), card),
        );
        let mut runtime = Runtime::new(root.into()).unwrap();
        runtime.set_platform_semantics_enabled(true);
        let constraints = Constraints::tight(Size::new(width, 800.));
        let mut now = Instant::now();
        let frame = |runtime: &mut Runtime, now: &mut Instant| {
            *now += Duration::from_millis(20);
            runtime.run_frame_at(constraints, *now).unwrap();
        };
        let bounds = |runtime: &Runtime, key: &str| -> Rect {
            let tree = runtime.tree();
            tree.element_bounds(
                tree.element_with_key(&key.into())
                    .unwrap_or_else(|| panic!("missing {key} at width {width}")),
            )
            .unwrap()
        };
        let assert_fits = |runtime: &Runtime, keys: &[&str]| {
            let mut seen = Vec::new();
            for key in keys {
                let rect = bounds(runtime, key);
                assert!(
                    rect.size.width > 0. && rect.size.height > 0.,
                    "empty {key} at width {width}"
                );
                assert!(
                    rect.origin.x >= 0. && rect.origin.x + rect.size.width <= width,
                    "{key} overflows width {width}: {rect:?}"
                );
                assert!(rect.origin.y >= 0. && rect.origin.y + rect.size.height <= 800.);
                assert!(
                    seen.iter().all(|previous| !rect.intersects(*previous)),
                    "{key} {rect:?} overlaps another control at width {width}: {seen:?}"
                );
                seen.push(rect);
            }
        };
        let tap = |runtime: &mut Runtime, now: &mut Instant, key| {
            let rect = bounds(runtime, key);
            let point = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                *now += Duration::from_millis(1);
                let _ = runtime.handle_input_at(
                    InputEvent::Pointer {
                        phase,
                        position: point,
                    },
                    *now,
                );
            }
        };
        frame(&mut runtime, &mut now);
        assert_fits(
            &runtime,
            &[
                "preview.zoom.controls",
                "preview.brightness.toggle",
                "preview.restart.soft",
            ],
        );
        assert_fits(
            &runtime,
            &[
                "preview.zoom.out",
                "preview.zoom.slider",
                "preview.zoom.in",
                "preview.zoom.reset",
                "preview.zoom.percentage",
                "preview.brightness.toggle",
                "preview.restart.soft",
            ],
        );
        tap(&mut runtime, &mut now, "preview.zoom.in");
        frame(&mut runtime, &mut now);
        tap(&mut runtime, &mut now, "preview.brightness.toggle");
        frame(&mut runtime, &mut now);
        let dark_preview_is_visible = |runtime: &Runtime| {
            runtime
                .tree()
                .semantics()
                .iter()
                .any(|(_, node)| node.label.as_deref() == Some("Dark preview content"))
        };
        assert!(dark_preview_is_visible(&runtime), "at width {width}");
        assert!(
            runtime
                .tree()
                .semantics()
                .iter()
                .any(|(_, node)| node.state.tooltip.as_deref() == Some("Switch to light mode"))
        );
        tap(&mut runtime, &mut now, "preview.restart.soft");
        assert_eq!(
            transform.value(),
            Transform::scale(1.25),
            "at width {width}"
        );
        assert_eq!(brightness.value(), Brightness::Dark, "at width {width}");
        assert!(restart.is_restarting(), "at width {width}");
        frame(&mut runtime, &mut now);
        assert!(!dark_preview_is_visible(&runtime), "at width {width}");
        frame(&mut runtime, &mut now);
        assert!(dark_preview_is_visible(&runtime), "at width {width}");
        assert_eq!(transform.value(), Transform::scale(1.25));
    }
}

#[test]
fn preview_brightness_toggle_and_hot_reload_retain_the_same_neutral_preview() {
    use std::rc::Rc;

    use incular_config::Brightness::{Dark, Light};
    use incular_controls::widget_previews::PreviewCardControls;
    use incular_widgets::{
        BuildContext, Builder, Column, Text, Widget,
        widget_previews::{PreviewBrightness, PreviewBuilder, restart::PreviewSoftRestart},
    };

    let state = PreviewBrightness::new(None, Light);
    let transform = TransformationController::new();
    let restart = PreviewSoftRestart::default();
    let controls = Widget::from(PreviewCardControls::new(
        transform,
        state.notifier(),
        restart,
    ));
    let root = |configured| {
        let mut preview = PreviewBuilder::new();
        preview.brightness = configured;
        preview.theme = Some(Rc::new(|| {
            Rc::new(|context: &BuildContext<'_>, child: Widget| {
                let theme = if context.media_query_platform_brightness() == Some(Dark) {
                    "Theme: dark"
                } else {
                    "Theme: light"
                };
                Column::new([Widget::from(Text::new(theme)), child]).into()
            })
        }));
        let child = Widget::from(Builder::new(|context| {
            let label = if context.media_query_platform_brightness() == Some(Dark) {
                "Child: dark"
            } else {
                "Child: light"
            };
            Text::new(label).into()
        }))
        .with_key("preview-reader");
        let sibling = Builder::new(|context| {
            assert_ne!(context.media_query_platform_brightness(), Some(Dark));
            Text::new("Unchanged sibling").into()
        });
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Column::new([
                preview
                    .build()
                    .compose_with_brightness(child, state.notifier()),
                controls.clone(),
                sibling.into(),
            ]),
        ))
    };
    let mut runtime = Runtime::new(root(None)).unwrap();
    runtime.set_platform_semantics_enabled(true);
    let mut now = Instant::now();
    let frame = |runtime: &mut Runtime, now: &mut Instant| {
        *now += Duration::from_millis(20);
        runtime
            .run_frame_at(Constraints::tight(Size::new(520., 400.)), *now)
            .unwrap();
    };
    frame(&mut runtime, &mut now);
    let reader = runtime.tree().element_with_key(&"preview-reader".into());
    assert!(reader.is_some());
    let check = |runtime: &Runtime, expected| {
        let tree = runtime.tree();
        let (theme, child, tooltip) = if expected == Dark {
            ("Theme: dark", "Child: dark", "Switch to light mode")
        } else {
            ("Theme: light", "Child: light", "Switch to dark mode")
        };
        for label in [theme, child, "Unchanged sibling"] {
            assert!(
                tree.semantics()
                    .iter()
                    .any(|(_, node)| node.label.as_deref() == Some(label))
            );
        }
        assert!(
            tree.semantics()
                .iter()
                .any(|(_, node)| node.state.tooltip.as_deref() == Some(tooltip))
        );
        assert_eq!(tree.element_with_key(&"preview-reader".into()), reader);
        assert_eq!(state.notifier().value(), expected);
    };
    let toggle = |runtime: &mut Runtime, now: &mut Instant| {
        let tree = runtime.tree();
        let id = tree
            .element_with_key(&"preview.brightness.toggle".into())
            .unwrap();
        let rect = tree.element_bounds(id).unwrap();
        let position = rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            *now += Duration::from_millis(1);
            let _ = runtime.handle_input_at(InputEvent::Pointer { phase, position }, *now);
        }
        frame(runtime, now);
    };
    let configure = |runtime: &mut Runtime, now: &mut Instant, configured, platform| {
        state.update_configuration(configured, platform);
        let id = runtime.tree().root().unwrap();
        runtime.schedule_update(id, root(configured)).unwrap();
        frame(runtime, now);
    };

    check(&runtime, Light);
    toggle(&mut runtime, &mut now);
    check(&runtime, Dark);
    configure(&mut runtime, &mut now, Some(Light), Light);
    check(&runtime, Dark);
    toggle(&mut runtime, &mut now);
    check(&runtime, Light);
    configure(&mut runtime, &mut now, Some(Dark), Light);
    check(&runtime, Dark);
    configure(&mut runtime, &mut now, None, Light);
    check(&runtime, Light);
    configure(&mut runtime, &mut now, Some(Dark), Light);
    check(&runtime, Dark);
    toggle(&mut runtime, &mut now);
    check(&runtime, Light);
    configure(&mut runtime, &mut now, None, Dark);
    check(&runtime, Light);
    configure(&mut runtime, &mut now, None, Light);
    check(&runtime, Light);
}

#[test]
fn neutral_preview_theme_wrappers_preserve_order_defaults_and_brightness() {
    use std::rc::Rc;

    use incular_config::Brightness::{Dark, Light};
    use incular_widgets::{
        BuildContext, Builder, Column, MediaQuery, Text, Widget,
        widget_previews::{MultiPreviewThemeData, PreviewBuilder, PreviewThemeData},
    };

    #[derive(Clone, PartialEq, Debug)]
    struct Accent(&'static str);
    #[derive(Clone, PartialEq, Debug)]
    struct Density(&'static str);

    let label = |context: &BuildContext<'_>, name| {
        let accent = context.depend_on::<Accent>().unwrap().0;
        let density = context.depend_on::<Density>().unwrap().0;
        let mode = match context.media_query_platform_brightness().unwrap() {
            Light => "light",
            Dark => "dark",
        };
        Widget::from(Text::new(format!("{name}: {accent}, {density}, {mode}")))
    };
    let mut themed = PreviewBuilder::new();
    themed.theme = Some(Rc::new(move || {
        let outer: Rc<dyn PreviewThemeData> =
            Rc::new(move |context: &BuildContext<'_>, child: Widget| {
                assert_eq!(context.depend_on::<Accent>(), Some(Accent("ambient")));
                assert_eq!(context.depend_on::<Density>(), Some(Density("normal")));
                let accent = match context.media_query_platform_brightness().unwrap() {
                    Light => "blue",
                    Dark => "gold",
                };
                let witness = Builder::new(move |context| label(context, "Outer witness")).into();
                Widget::environment_scope(Accent(accent), Column::new([witness, child]).into())
            });
        let inner: Rc<dyn PreviewThemeData> =
            Rc::new(|context: &BuildContext<'_>, child: Widget| {
                // Both wrappers apply against the same outer context, not each
                // other's new inherited scopes. Those take effect on mount.
                assert_eq!(context.depend_on::<Accent>(), Some(Accent("ambient")));
                let density = match context.media_query_platform_brightness().unwrap() {
                    Light => "compact",
                    Dark => "roomy",
                };
                Widget::environment_scope(Density(density), child)
            });
        Rc::new(MultiPreviewThemeData::new([outer, inner]))
    }));
    let themed = themed.build();
    let plain = PreviewBuilder::new().build();
    let root = |brightness| {
        let contents = Column::new([
            themed.compose(Builder::new(move |context| label(context, "Themed"))),
            plain.compose(Builder::new(move |context| label(context, "Plain"))),
        ]);
        let media = incular_widgets::MediaQueryData {
            brightness,
            ..Default::default()
        };
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            MediaQuery::new(
                media,
                Widget::environment_scope(
                    Accent("ambient"),
                    Widget::environment_scope(Density("normal"), contents.into()),
                ),
            ),
        ))
    };

    let mut runtime = Runtime::new(root(Light)).unwrap();
    runtime.set_platform_semantics_enabled(true);
    let mut now = Instant::now();
    for (brightness, labels) in [
        (
            Light,
            [
                "Outer witness: blue, normal, light",
                "Themed: blue, compact, light",
                "Plain: ambient, normal, light",
            ],
        ),
        (
            Dark,
            [
                "Outer witness: gold, normal, dark",
                "Themed: gold, roomy, dark",
                "Plain: ambient, normal, dark",
            ],
        ),
    ] {
        let root_id = runtime.tree().root().unwrap();
        runtime.schedule_update(root_id, root(brightness)).unwrap();
        now += Duration::from_millis(20);
        runtime
            .run_frame_at(Constraints::tight(Size::new(520., 400.)), now)
            .unwrap();
        for label in labels {
            assert_eq!(
                runtime
                    .tree()
                    .semantics()
                    .iter()
                    .filter(|(_, node)| node.label.as_deref() == Some(label))
                    .count(),
                1,
                "{label}"
            );
        }
    }
}

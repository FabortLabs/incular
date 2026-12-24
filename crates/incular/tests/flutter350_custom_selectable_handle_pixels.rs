//! Read back the custom selectable's actually presented handles on wgpu.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Constraints, RuntimeEnvironment, TargetPlatform};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, Positioned, Selectable, SelectableSurface, SelectedContent, SelectionDetails,
    SelectionEvent, SelectionGeometry, SelectionHandleType, SelectionPoint, SelectionResult,
    SelectionStatus, SizedBox, TextMagnifierConfiguration, Widget,
};

#[derive(Default)]
struct Surface(Cell<bool>);

impl Selectable for Surface {
    fn dispatch_selection_event(&self, event: SelectionEvent) -> SelectionResult {
        self.0
            .set(matches!(event, SelectionEvent::SelectWord { .. }));
        SelectionResult::End
    }

    fn selection_details(&self) -> SelectionDetails {
        let active = self.0.get();
        let status = if active {
            SelectionStatus::Uncollapsed
        } else {
            SelectionStatus::None
        };
        SelectionDetails {
            status,
            geometry: SelectionGeometry {
                status,
                has_content: true,
                start_selection_point: active.then_some(SelectionPoint {
                    local_position: Offset::new(0., 100.),
                    line_height: 14.,
                    handle_type: SelectionHandleType::Left,
                }),
                end_selection_point: active.then_some(SelectionPoint {
                    local_position: Offset::new(160., 100.),
                    line_height: 14.,
                    handle_type: SelectionHandleType::Right,
                }),
                ..SelectionGeometry::default()
            },
            range: None,
        }
    }

    fn selected_content(&self) -> Option<SelectedContent> {
        self.0.get().then(|| SelectedContent::new("word"))
    }
}

fn headless() -> Option<WgpuRenderer> {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for custom handles readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

#[test]
fn custom_linked_selection_handles_only_paint_the_two_expected_rectangles() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let surface = SelectableSurface::new(
        SizedBox::new().width(160.).height(100.),
        Rc::new(Surface::default()),
    )
    .platform(TargetPlatform::Android)
    .selection_handle_builder(|_, _| {
        Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255))
    });
    let mut runtime = Runtime::new(Center::new(surface).into()).unwrap();
    let viewport = Size::new(800., 600.);
    let _ = runtime.tree_mut().set_environment(RuntimeEnvironment {
        viewport,
        physical_width: 800,
        physical_height: 600,
        ..RuntimeEnvironment::default()
    });
    let at = Instant::now();
    let frame = |runtime: &mut Runtime, millis| {
        runtime
            .run_frame_at(
                Constraints::tight(viewport),
                at + Duration::from_millis(millis),
            )
            .unwrap();
    };
    let input = |runtime: &mut Runtime, phase, kind, millis| {
        runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind,
                phase,
                position: Offset::new(380., 285.),
                buttons: if phase == PointerPhase::Down {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
            },
            at + Duration::from_millis(millis),
        );
    };
    let mut expect = |runtime: &mut Runtime, handles| {
        let scene = runtime
            .tree_mut()
            .record_painted_view_for_image(1.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        for (index, pixel) in image.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (index % 800, index / 800);
            let artwork = handles
                && (350..372).contains(&y)
                && ((298..320).contains(&x) || (480..502).contains(&x));
            assert_eq!(
                pixel,
                if artwork {
                    &[11, 23, 37, 255]
                } else {
                    &[0, 0, 0, 0]
                },
                "({x}, {y})"
            );
        }
    };

    frame(&mut runtime, 0);
    input(
        &mut runtime,
        PointerPhase::Down,
        PointerDeviceKind::Touch,
        1,
    );
    frame(&mut runtime, 502);
    expect(&mut runtime, false);
    input(
        &mut runtime,
        PointerPhase::Up,
        PointerDeviceKind::Touch,
        503,
    );
    frame(&mut runtime, 504);
    expect(&mut runtime, true);
    input(
        &mut runtime,
        PointerPhase::Down,
        PointerDeviceKind::Mouse,
        800,
    );
    input(
        &mut runtime,
        PointerPhase::Up,
        PointerDeviceKind::Mouse,
        801,
    );
    frame(&mut runtime, 802);
    expect(&mut runtime, false);
}

#[test]
fn custom_magnifier_paints_on_the_requested_side_of_live_handles() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let viewport = Size::new(800., 600.);
    for sample_handles in [false, true] {
        let magnifier = TextMagnifierConfiguration::new(|_| {
            Some(
                Positioned::builder()
                    .left(294.)
                    .top(355.)
                    .width(18.)
                    .height(10.)
                    .child(Widget::box_(
                        Size::new(18., 10.),
                        Color::rgba(210, 30, 90, 255),
                    ))
                    .build()
                    .into(),
            )
        })
        .should_display_handles_in_magnifier(sample_handles);
        let surface = SelectableSurface::new(
            SizedBox::new().width(160.).height(100.),
            Rc::new(Surface::default()),
        )
        .platform(TargetPlatform::Android)
        .selection_handle_builder(|_, _| {
            Widget::box_(Size::new(22., 22.), Color::rgba(11, 23, 37, 255))
        })
        .magnifier_configuration(magnifier);
        let mut runtime = Runtime::new(Center::new(surface).into()).unwrap();
        let _ = runtime.tree_mut().set_environment(RuntimeEnvironment {
            viewport,
            physical_width: 800,
            physical_height: 600,
            ..Default::default()
        });
        let now = Instant::now();
        let frame = |runtime: &mut Runtime, ms| {
            runtime
                .run_frame_at(
                    Constraints::tight(viewport),
                    now + Duration::from_millis(ms),
                )
                .unwrap();
        };
        let send = |runtime: &mut Runtime, phase, position, ms| {
            runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: 1,
                    device: 1,
                    kind: PointerDeviceKind::Touch,
                    phase,
                    position,
                    buttons: if phase == PointerPhase::Down {
                        PRIMARY_POINTER_BUTTON
                    } else {
                        0
                    },
                    button: matches!(phase, PointerPhase::Down | PointerPhase::Up)
                        .then_some(PRIMARY_POINTER_BUTTON),
                    sample: Default::default(),
                },
                now + Duration::from_millis(ms),
            );
        };
        let mut row = |runtime: &mut Runtime| {
            let scene = runtime
                .tree_mut()
                .record_painted_view_for_image(1.)
                .unwrap();
            let image = renderer.capture_layer_image(&scene).unwrap();
            assert_eq!((image.width, image.height), (800, 600));
            [295, 305, 318].map(|x| {
                let index = (357 * 800 + x) * 4;
                <[u8; 4]>::try_from(&image.rgba8[index..index + 4]).unwrap()
            })
        };
        frame(&mut runtime, 0);
        let word = Offset::new(380., 285.);
        send(&mut runtime, PointerPhase::Down, word, 1);
        frame(&mut runtime, 502);
        send(&mut runtime, PointerPhase::Up, word, 503);
        frame(&mut runtime, 720);
        let handle = Offset::new(306., 360.);
        send(&mut runtime, PointerPhase::Down, handle, 1000);
        frame(&mut runtime, 1008);

        let blue = [11, 23, 37, 255];
        let rose = [210, 30, 90, 255];
        assert_eq!(
            row(&mut runtime),
            [rose, if sample_handles { rose } else { blue }, blue]
        );
        send(&mut runtime, PointerPhase::Cancel, handle, 1016);
        frame(&mut runtime, 1024);
        assert_eq!(row(&mut runtime), [[0, 0, 0, 0], blue, blue]);
    }
}

#[test]
fn custom_secondary_menu_paints_only_the_supplied_rectangle_and_clears_it() {
    use incular_core::SECONDARY_POINTER_BUTTON;
    use incular_widgets::{Clip, Stack, StackFit};

    let Some(mut renderer) = headless() else {
        return;
    };
    let surface = SelectableSurface::new(
        SizedBox::new().width(160.).height(100.),
        Rc::new(Surface::default()),
    )
    .platform(TargetPlatform::MacOs)
    .secondary_context_menu_builder(|_, anchors, selection| {
        assert_eq!(selection.selected_text(), "word");
        assert!(anchors.secondary_anchor.is_none());
        let point = anchors.primary_anchor + Offset::new(12., 14.);
        Stack::new([Positioned::builder()
            .left(point.x)
            .top(point.y)
            .child(Widget::box_(
                Size::new(24., 16.),
                Color::rgba(210, 30, 90, 255),
            ))
            .build()])
        .fit(StackFit::Expand)
        .clip_behavior(Clip::None)
        .into()
    });
    let mut runtime = Runtime::new(Center::new(surface).into()).unwrap();
    let viewport = Size::new(800., 600.);
    let _ = runtime.tree_mut().set_environment(RuntimeEnvironment {
        viewport,
        physical_width: 800,
        physical_height: 600,
        ..RuntimeEnvironment::default()
    });
    let now = Instant::now();
    let frame = |runtime: &mut Runtime, millis| {
        runtime
            .run_frame_at(
                Constraints::tight(viewport),
                now + Duration::from_millis(millis),
            )
            .unwrap();
    };
    let click = |runtime: &mut Runtime, millis: u64| {
        for (phase, dt) in [(PointerPhase::Down, 0), (PointerPhase::Up, 32)] {
            runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: 1,
                    device: 1,
                    kind: PointerDeviceKind::Mouse,
                    phase,
                    position: Offset::new(354., 280.),
                    buttons: if phase == PointerPhase::Down {
                        SECONDARY_POINTER_BUTTON
                    } else {
                        0
                    },
                    button: Some(SECONDARY_POINTER_BUTTON),
                    sample: Default::default(),
                },
                now + Duration::from_millis(millis + dt),
            );
            frame(runtime, millis + dt + 16);
        }
    };
    let mut capture = |runtime: &mut Runtime| {
        let scene = runtime
            .tree_mut()
            .record_painted_view_for_image(1.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        image.rgba8
    };

    frame(&mut runtime, 0);
    let empty = capture(&mut runtime);
    assert!(empty.iter().all(|&channel| channel == 0));
    click(&mut runtime, 100);
    for (index, pixel) in capture(&mut runtime).as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (index % 800, index / 800);
        let inside = (366..390).contains(&x) && (294..310).contains(&y);
        assert_eq!(
            pixel,
            if inside { &[210, 30, 90, 255] } else { &[0; 4] },
            "({x}, {y})"
        );
    }
    click(&mut runtime, 600);
    assert_eq!(capture(&mut runtime), empty);
}

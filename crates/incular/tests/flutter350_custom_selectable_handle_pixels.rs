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
    Center, Selectable, SelectableSurface, SelectedContent, SelectionDetails, SelectionEvent,
    SelectionGeometry, SelectionHandleType, SelectionPoint, SelectionResult, SelectionStatus,
    SizedBox, Widget,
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

#[test]
fn custom_linked_selection_handles_only_paint_the_two_expected_rectangles() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for custom handles readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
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
        for (index, pixel) in image.rgba8.chunks_exact(4).enumerate() {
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

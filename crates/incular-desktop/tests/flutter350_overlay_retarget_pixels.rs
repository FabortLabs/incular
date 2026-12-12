#![cfg(target_os = "linux")]

use std::{cell::Cell, rc::Rc};

use incular_config::{Alignment, Constraints};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Rect, Size, Transform};
use incular_navigation::Overlay;
use incular_rendering::{DisplayList, LayerTree};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, Center, GestureDetector, HitTestBehavior, OverlayPortal, OverlayPortalController,
    Positioned, SizedBox, Stack, TransientPresentation, Widget,
};

const INK: Color = Color::from_argb32(0xffc035a1);

fn sample(
    renderer: &mut WgpuRenderer,
    commands: DisplayList,
    points: [(u32, u32); 2],
) -> [[[u8; 4]; 2]; 2] {
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(240., 240.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(commands, bounds);
    tree.set_root(root);
    tree.set_children(root, vec![picture]);
    [1_u32, 2].map(|dpr| {
        let scene = tree
            .record_offset_layer_for_image(root, bounds, f64::from(dpr))
            .unwrap();
        let capture = renderer.capture_layer_image(&scene).unwrap();
        points.map(|(x, y)| {
            let i = ((y * dpr * capture.width + x * dpr) * 4) as usize;
            <[u8; 4]>::try_from(&capture.rgba8[i..i + 4]).unwrap()
        })
    })
}

fn headless_renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for overlay readback: {error}");
            None
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    }
}

#[test]
fn a_root_targeted_popup_rasters_and_hits_outside_the_inner_overlay() {
    let Some(mut renderer) = headless_renderer() else {
        return;
    };
    let to_root = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0));
    let taps = Rc::new(Cell::new(0));
    let controller = OverlayPortalController::new();
    controller.show();
    let portal = Widget::stateful_builder(revision.clone(), {
        let (to_root, taps) = (to_root.clone(), taps.clone());
        move |_| {
            let taps = taps.clone();
            OverlayPortal::new(Widget::from(SizedBox::square(40.)).with_key("retained anchor"))
                .root_overlay(to_root.get())
                .controller(controller.clone())
                .presentation(TransientPresentation::Overlay)
                .overlay_child_layout_builder(move |_, info| {
                    let side = info.overlay_size.width;
                    let taps = taps.clone();
                    let hit = GestureDetector::new(Widget::box_(Size::new(20., 10.), INK))
                        .behavior(HitTestBehavior::Opaque)
                        .on_tap(move || taps.set(taps.get() + 1));
                    Stack::new([Widget::from(
                        Positioned::new(Widget::from(hit).with_key("retained popup"))
                            .left(side - 30.)
                            .top(if side > 150. { 80. } else { 10. }),
                    )])
                    .into()
                })
                .into()
        }
    });
    let inner = Overlay::wrap(Center::new(portal));
    let outer = Overlay::wrap(Center::new(SizedBox::square(100.).child(inner)));
    let root = Align::new(Alignment::TOP_LEFT, SizedBox::square(240.).child(outer));
    let mut runtime = Runtime::new(root.into()).unwrap();
    let constraints = Constraints::tight(Size::new(240., 240.));
    let render = |runtime: &mut Runtime| runtime.run_frame(constraints).unwrap().0;

    let tap = |runtime: &mut Runtime, x| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(x, 85.),
            });
        }
    };
    let ink = [192, 53, 161, 255];
    let blank = [0; 4];
    let first = render(&mut runtime);
    assert_eq!(
        sample(&mut renderer, first, [(145, 85), (215, 85)]),
        [[ink, blank]; 2]
    );
    tap(&mut runtime, 145.);
    assert_eq!(taps.get(), 1);
    let id = runtime
        .tree()
        .element_with_key(&"retained popup".into())
        .unwrap();

    to_root.set(true);
    revision.set(1);
    let root = render(&mut runtime);
    assert_eq!(
        runtime.tree().element_with_key(&"retained popup".into()),
        Some(id)
    );
    assert_eq!(
        sample(&mut renderer, root, [(145, 85), (215, 85)]),
        [[blank, ink]; 2]
    );
    tap(&mut runtime, 145.);
    assert_eq!(taps.get(), 1);
    tap(&mut runtime, 215.);
    assert_eq!(taps.get(), 2);
}

#[test]
fn the_manual_overlay_clips_its_own_popup_ink_and_can_disable_that_clip() {
    use incular_widgets::Clip;

    let Some(mut renderer) = headless_renderer() else {
        return;
    };
    let clipping = Rc::new(Cell::new(Clip::HardEdge));
    let revision = Rc::new(Cell::new(0));
    let scene = Widget::stateful_builder(revision.clone(), {
        let clipping = clipping.clone();
        let portal = OverlayPortal::new(SizedBox::square(20.))
            .presentation(TransientPresentation::Overlay)
            .show(true)
            .overlay_child_layout_builder(|_, _| {
                Stack::new([Widget::from(
                    Positioned::new(
                        Widget::box_(Size::new(20., 10.), INK).with_key("overflow ink"),
                    )
                    .left(90.)
                    .top(20.),
                )])
                .clip_behavior(Clip::None)
                .into()
            });
        let center: Widget = Center::new(portal).into();
        move |_| {
            Align::new(
                Alignment::TOP_LEFT,
                SizedBox::square(100.).child(Overlay::wrap_with_sizing(
                    center.clone(),
                    clipping.get(),
                    false,
                )),
            )
            .into()
        }
    });
    let mut runtime = Runtime::new(scene).unwrap();
    let constraints = Constraints::tight(Size::new(240., 240.));
    let read = |runtime: &mut Runtime, renderer: &mut WgpuRenderer| {
        let list = runtime.run_frame(constraints).unwrap().0;
        sample(renderer, list, [(95, 25), (105, 25)])
    };
    let ink = [192, 53, 161, 255];
    assert_eq!(read(&mut runtime, &mut renderer), [[ink, [0; 4]]; 2]);
    let id = runtime
        .tree()
        .element_with_key(&"overflow ink".into())
        .unwrap();
    clipping.set(Clip::None);
    revision.set(1);
    assert_eq!(read(&mut runtime, &mut renderer), [[ink, ink]; 2]);
    assert_eq!(
        runtime.tree().element_with_key(&"overflow ink".into()),
        Some(id)
    );
    clipping.set(Clip::HardEdge);
    revision.set(2);
    assert_eq!(read(&mut runtime, &mut renderer), [[ink, [0; 4]]; 2]);
}

#[test]
fn later_overlay_entry_stays_above_an_earlier_entrys_popup() {
    use incular_navigation::OverlayEntry;
    use incular_widgets::Listener;

    let Some(mut renderer) = headless_renderer() else {
        return;
    };
    let controller = OverlayPortalController::new();
    controller.show();
    let hits = Rc::new(std::cell::RefCell::new(Vec::new()));
    let listener = |id, color| {
        let hits = hits.clone();
        Listener::new(Widget::box_(Size::new(20., 20.), color))
            .behavior(HitTestBehavior::Opaque)
            .on_pointer_down(move |_| hits.borrow_mut().push(id))
    };
    let popup = Widget::from(listener("popup", INK)).with_key("order popup");
    let covering_color = Color::from_argb32(0xff14c8d2);
    let later = OverlayEntry::new(
        Positioned::new(listener("later", covering_color))
            .left(80.)
            .top(70.)
            .width(20.)
            .height(20.),
    );
    let earlier = OverlayEntry::new(
        OverlayPortal::new(SizedBox::shrink())
            .controller(controller.clone())
            .presentation(TransientPresentation::Overlay)
            .overlay_child_layout_builder(move |_, _| {
                Stack::new([Widget::from(
                    Positioned::new(popup.clone()).left(70.).top(70.),
                )])
                .into()
            }),
    );
    let overlay = Overlay::new();
    overlay.insert(earlier);
    let later_id = overlay.insert(later);
    let mut runtime = Runtime::new(
        Align::new(
            Alignment::TOP_LEFT,
            SizedBox::square(100.).child(overlay.host()),
        )
        .into(),
    )
    .unwrap();
    let render = |runtime: &mut Runtime, renderer: &mut WgpuRenderer| {
        let list = runtime
            .run_frame(Constraints::tight(Size::new(240., 240.)))
            .unwrap()
            .0;
        sample(renderer, list, [(75, 75), (85, 75)])
    };
    let tap = |runtime: &mut Runtime, x| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(x, 75.),
            });
        }
    };
    let ink = [192, 53, 161, 255];
    let cover = [20, 200, 210, 255];
    assert_eq!(render(&mut runtime, &mut renderer), [[ink, cover]; 2]);
    tap(&mut runtime, 75.);
    tap(&mut runtime, 85.);
    assert_eq!(*hits.borrow(), ["popup", "later"]);

    controller.show();
    assert_eq!(render(&mut runtime, &mut renderer), [[ink, cover]; 2]);
    tap(&mut runtime, 85.);
    assert_eq!(*hits.borrow(), ["popup", "later", "later"]);

    overlay.remove(later_id).unwrap();
    assert_eq!(render(&mut runtime, &mut renderer), [[ink, ink]; 2]);
    tap(&mut runtime, 85.);
    assert_eq!(*hits.borrow(), ["popup", "later", "later", "popup"]);
}

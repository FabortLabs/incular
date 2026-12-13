//! WidgetsApp/PageRouteBuilder barrier from the unchanged pinned Flutter golden.
#![cfg(all(target_os = "linux", feature = "vulkan", debug_assertions))]

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder, Route};
use incular_runtime::{RouteOutlet, Runtime};
use incular_text::{TextStyle, register_application_font_as};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, Banner, BannerLocation, Center, ColoredBox, Column, Directionality, Expanded,
    FocusableActionDetector, GestureDetector, MediaQuery, RepaintBoundary, SafeArea, SizedBox,
    Stack, Text, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const TEAL: Color = Color::from_argb32(0xff009688);
const BLACK54: Color = Color::from_argb32(0x8a000000);
const FAMILY: &str = "FlutterTestPageRouteBarrier";

fn base_text(caption: &str) -> Text {
    Text::new(caption).style(TextStyle::default().font_family(FAMILY))
}

fn modal(nav: &Navigator) -> Widget {
    let backdrop = GestureDetector::new(SizedBox::expand()).on_tap({
        let nav = nav.clone();
        move || {
            let _ = nav.pop();
        }
    });
    let bottom = Align::new(
        Alignment::BOTTOM_CENTER,
        SizedBox::new()
            .height(150.)
            .width(800.)
            .child(ColoredBox::empty(TEAL)),
    );
    SafeArea::new(Stack::new([Widget::from(backdrop), bottom.into()])).into()
}

fn home(nav: &Navigator) -> Widget {
    let plus = GestureDetector::new(base_text("+")).on_tap({
        let nav = nav.clone();
        move || {
            nav.push(
                PageRouteBuilder::new("/modal", modal(&nav))
                    .opaque(false)
                    .barrier_color(BLACK54)
                    .build(),
            );
        }
    });
    let button = FocusableActionDetector::new(plus);
    Column::new([
        Widget::from(Expanded::new(Center::new(base_text("Test Home")))),
        Align::new(Alignment::BOTTOM_RIGHT, button).into(),
    ])
    .into()
}

fn tap(runtime: &mut Runtime, position: Offset, now: Instant) {
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input_at(InputEvent::Pointer { phase, position }, now);
    }
}

#[test]
fn page_route_builder_barrier_dims_the_old_page_but_not_the_new_panel() {
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH") else {
        eprintln!("Set INCULAR_FLUTTER_TEST_FONT_PATH to the pinned flutter_tester face");
        return;
    };
    register_application_font_as(FAMILY, std::fs::read(font).unwrap());
    let nav = Navigator::new();
    nav.push(Route::new("/", home(&nav)));
    let mut runtime = Runtime::new(RepaintBoundary::new(SizedBox::expand()).into()).unwrap();
    let _ = runtime.set_environment(RuntimeEnvironment {
        viewport: VIEW,
        physical_width: 2400,
        physical_height: 1800,
        scale_factor: 3.,
        ..Default::default()
    });
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &nav,
        &runtime.spawner().scope(),
    )));
    let root = runtime.tree().root().unwrap();
    runtime
        .register_builder(root, {
            let outlet = outlet.clone();
            move || {
                let ribbon = Banner::new("DEBUG", BannerLocation::TopEnd);
                let banner_style = ribbon.text_style_value().clone().font_family(FAMILY);
                let route = Directionality::new(
                    TextDirection::Ltr,
                    ribbon
                        .text_style(banner_style)
                        .child(outlet.borrow().widget()),
                );
                RepaintBoundary::new(MediaQuery::new(RuntimeEnvironment::default(), route)).into()
            }
        })
        .unwrap();
    let constraints = Constraints::tight(VIEW);
    runtime.run_frame(constraints).unwrap();
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let now = Instant::now();
    RouteOutlet::present_frame_at(&outlet, &mut runtime, constraints, now).unwrap();
    tap(&mut runtime, Offset::new(793., 593.), now);
    assert_eq!(nav.current().unwrap().name, "/modal");
    RouteOutlet::present_frame_at(&outlet, &mut runtime, constraints, now).unwrap();
    RouteOutlet::present_frame_at(
        &outlet,
        &mut runtime,
        constraints,
        now + Duration::from_millis(500),
    )
    .unwrap();
    runtime.tree().verify_invariants().unwrap();

    let scene = runtime
        .tree_mut()
        .record_repaint_boundary_for_image(root, 3.)
        .unwrap();
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((image.width, image.height), (2400, 1800));
    if let Some(path) = std::env::var_os("INCULAR_PAGE_ROUTE_BARRIER_OUTPUT") {
        std::fs::write(path, &image.rgba8).unwrap();
    }
    let sample = |x: usize, y: usize| {
        let start = (y * 2400 + x) * 4;
        <[u8; 4]>::try_from(&image.rgba8[start..start + 4]).unwrap()
    };
    for column in [0, 1199, 2399] {
        assert_eq!(sample(column, 1349), [0, 0, 0, 138]);
        assert_eq!(sample(column, 1350), [0, 150, 136, 255]);
        assert_eq!(sample(column, 1799), [0, 150, 136, 255]);
    }
    assert_eq!(sample(1083, 885), [117, 117, 117, 255]);

    let modal_id = nav.current().unwrap().id;
    for (index, position) in [Offset::new(12., 12.), Offset::new(793., 593.)]
        .into_iter()
        .enumerate()
    {
        let at = now + Duration::from_millis(550 + 25 * index as u64);
        tap(&mut runtime, position, at);
        RouteOutlet::present_frame_at(&outlet, &mut runtime, constraints, at).unwrap();
        assert_eq!(nav.current().unwrap().id, modal_id, "tap at {position:?}");
    }
    nav.pop().unwrap();
    RouteOutlet::present_frame_at(
        &outlet,
        &mut runtime,
        constraints,
        now + Duration::from_secs(1),
    )
    .unwrap();
    RouteOutlet::present_frame_at(
        &outlet,
        &mut runtime,
        constraints,
        now + Duration::from_secs(2),
    )
    .unwrap();
    assert_eq!(nav.current().unwrap().name, "/");
}

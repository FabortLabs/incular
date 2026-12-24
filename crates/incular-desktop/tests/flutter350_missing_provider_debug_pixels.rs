#![cfg(all(debug_assertions, any(target_os = "linux", target_os = "windows")))]

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex},
};

use incular_animation::scheduler::{has_ready_scheduled_task, run_one_scheduled_task};
use incular_assets::{AssetBundle, AssetError, AssetLoadCallback};
use incular_config::Constraints;
use incular_core::{
    Color, FlutterError, Size,
    standard_message_codec::{MessageValue, StandardMessageCodec},
};
use incular_rendering::PaintCommand;
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use incular_widgets::{
    Border, BorderSide, BoxDecoration, Container, DefaultAssetBundle, Image, RepaintBoundary,
    internal::{ElementId, WidgetTree},
};

const MISSING: &str = "missing-asset";
const ERROR: &str =
    "Unable to load asset: \"missing-asset\".\nThe asset does not exist or has empty data.";

#[derive(Default)]
struct Bundle {
    waiting: Mutex<Option<AssetLoadCallback>>,
}

impl AssetBundle for Bundle {
    fn load(&self, asset: &str) -> Result<Arc<[u8]>, AssetError> {
        if asset == "AssetManifest.bin" {
            let manifest = StandardMessageCodec::encode_message(&MessageValue::Map(vec![]))
                .unwrap()
                .unwrap();
            return Ok(Arc::from(manifest));
        }
        Err(AssetError::NotFound(asset.into()))
    }

    fn load_async(&self, asset: &str, done: AssetLoadCallback) {
        if asset == MISSING {
            assert!(self.waiting.lock().unwrap().replace(done).is_none());
        } else {
            done(self.load(asset));
        }
    }
}

fn run_ui_tasks() {
    for _ in 0..32 {
        if !has_ready_scheduled_task() {
            return;
        }
        let _ = run_one_scheduled_task();
    }
    panic!("image scheduling did not settle");
}

fn readback(
    renderer: &mut WgpuRenderer,
    tree: &mut WidgetTree,
    boundary: ElementId,
) -> CapturedFrame {
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn pixel(frame: &CapturedFrame, x: usize, y: usize) -> [u8; 4] {
    let i = (y * frame.width as usize + x) * 4;
    frame.rgba8[i..i + 4].try_into().unwrap()
}

#[test]
fn a_missing_asset_reports_before_repainting_the_debug_placeholder() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for missing asset readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let bundle = Arc::new(Bundle::default());
    let green = Color::rgba(0, 255, 153, 255);
    let image = DefaultAssetBundle::new(bundle.clone(), Image::asset(MISSING));
    let scene = RepaintBoundary::new(
        Container::new()
            .width(150.)
            .height(50.)
            .decoration(BoxDecoration::new().border(Border::all(BorderSide::solid(green, 2.))))
            .child(image),
    );
    let reports = Rc::new(RefCell::new(Vec::new()));
    let capture = reports.clone();
    FlutterError::with_error_handler(
        move |error| capture.borrow_mut().push(error.to_string()),
        || {
            let mut tree = WidgetTree::new();
            let boundary = tree.mount(scene.into()).unwrap();
            let bounds = Constraints::tight(Size::new(150., 50.));
            tree.layout(bounds).unwrap();
            let _ = tree.paint();
            run_ui_tasks();
            let before = readback(&mut renderer, &mut tree, boundary);
            assert_eq!((before.width, before.height), (150, 50));
            assert_eq!(pixel(&before, 1, 25), [0, 255, 153, 255]);
            assert_eq!(pixel(&before, 75, 25), [0; 4]);
            assert!(reports.borrow().is_empty());

            let fail = bundle.waiting.lock().unwrap().take().unwrap();
            fail(Err(AssetError::NotFound(MISSING.into())));
            run_ui_tasks();
            assert_eq!(reports.borrow().len(), 1, "failure precedes the paint");
            let seen = reports.borrow();
            for line in ERROR.lines() {
                assert!(seen[0].contains(line), "diagnostic was {:?}", seen[0]);
            }
            drop(seen);

            tree.layout(bounds).unwrap();
            let commands = tree.paint().expanded();
            assert!(commands.commands().iter().any(|command| {
                matches!(command, PaintCommand::StrokePath { brush: incular_rendering::Brush::Solid(color), stroke, .. }
                    if *color == Color::rgba(141, 2, 31, 207) && stroke.width == 2.)
            }));
            assert!(
                commands
                    .commands()
                    .iter()
                    .any(|command| matches!(command, PaintCommand::GlyphRun { .. }))
            );
            assert!(
                !commands
                    .expanded()
                    .commands()
                    .iter()
                    .any(|command| matches!(command, PaintCommand::Image { .. }))
            );
            let after = readback(&mut renderer, &mut tree, boundary);
            assert_eq!(pixel(&after, 0, 25), [0, 255, 153, 255]);
            assert_ne!(after.rgba8, before.rgba8);
            assert!(
                after
                    .rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|ink| ink[0] > 120 && ink[1] < 10 && ink[2] > 20 && ink[3] > 100)
            );
            tree.layout(bounds).unwrap();
            let _ = tree.paint();
            assert_eq!(reports.borrow().len(), 1, "idle frames do not re-report");
        },
    );
}

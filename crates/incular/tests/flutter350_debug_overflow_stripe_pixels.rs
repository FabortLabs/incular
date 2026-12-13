//! Mounted wgpu counterpart of debug_overflow_stripe_phase_test.dart.
#![cfg(all(target_os = "linux", feature = "vulkan", debug_assertions))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Size, Transform as Affine, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Directionality, Positioned, RepaintBoundary, Row, SizedBox, Stack, Transform, Widget,
    internal::{Key, WidgetTree},
};

#[test]
fn a_moved_row_uses_the_active_paint_canvas_stripe_phase() {
    let key = Key::from("striped row");
    let build = |isolated, translated, left| {
        let row =
            Widget::from(Row::new([SizedBox::new().width(120.).height(10.)])).with_key(key.clone());
        let row = if isolated {
            RepaintBoundary::new(row).into()
        } else {
            row
        };
        let row = if translated {
            Transform::new(Affine::translation(Offset::new(left - 10., 0.)), row).into()
        } else {
            row
        };
        RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            Stack::new([Positioned::new(row)
                .left(if translated { 10. } else { left })
                .top(10.)
                .width(100.)
                .height(300.)]),
        ))
        .into()
    };
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    for (isolated, translated) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut tree = WidgetTree::new();
        let root = tree.mount(build(isolated, translated, 10.)).unwrap();
        let mut first = None;
        let mut observed = Vec::new();
        for (frame_number, left) in [10., 18., 10.].into_iter().enumerate() {
            tree.update(root, build(isolated, translated, left))
                .unwrap();
            tree.layout(Constraints::tight(Size::new(128., 320.)))
                .unwrap();
            tree.update_compositor(Instant::now()).unwrap();
            let _ = tree.paint();
            let reports = tree.take_flex_overflow_diagnostics();
            assert_eq!(reports.len(), usize::from(frame_number == 0));
            assert!(reports.iter().all(|report| report.pixels == 20.));
            let row = tree.element_with_key(&key).unwrap();
            if let Some(initial) = first {
                assert_eq!(row, initial);
            } else {
                first = Some(row);
            }
            let scene = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
            let frame = renderer.capture_layer_image(&scene).unwrap();
            let index = (18 * frame.width as usize + left as usize + 90) * 4;
            observed.push(<[u8; 4]>::try_from(&frame.rgba8[index..index + 4]).unwrap());
        }
        let black = [0, 0, 0, 191];
        let yellow = [255, 255, 0, 191];
        let expected = [black, if isolated { black } else { yellow }, black];
        assert_eq!(
            observed, expected,
            "isolated: {isolated}, translated: {translated}"
        );
    }
}

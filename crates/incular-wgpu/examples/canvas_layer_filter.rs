//! Render two shapes as one filtered layer, then capture through WGPU.
//! cargo run -p incular-wgpu --features vulkan --example canvas_layer_filter
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use incular_core::{Color, Offset, Rect, Size};
    use incular_rendering::{Canvas, CanvasLayerPaint, ImageFilter};
    use incular_wgpu::PictureCapture;
    pollster::block_on(async {
        let mut canvas = Canvas::default();
        canvas.save_layer_filtered(
            None,
            CanvasLayerPaint {
                opacity: 0.75,
                ..Default::default()
            },
            ImageFilter::blur(3., 3.),
        );
        canvas.rect(
            Rect::from_origin_size(Offset::new(12., 12.), Size::new(20., 20.)),
            Color::rgba(255, 60, 50, 255),
        );
        canvas.rect(
            Rect::from_origin_size(Offset::new(24., 18.), Size::new(20., 20.)),
            Color::rgba(60, 120, 255, 255),
        );
        canvas.restore();
        let mut capture = PictureCapture::new().await?;
        let image = capture
            .capture_display_list(canvas.finish(), Size::new(56., 48.), 1.)
            .await?;
        let bytes = image.encode_png_async().await?;
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        println!("Captured a filtered layer as {} PNG bytes", bytes.len());
        Ok(())
    })
}

#[cfg(target_arch = "wasm32")]
fn main() {}

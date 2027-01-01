//! Writes a small transparent PNG with the same WGPU path as the application.
//! cargo run -p incular-wgpu --example picture_capture -- picture.png
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use incular_core::{Color, Offset, Rect, Size};
    use incular_rendering::Canvas;
    use incular_wgpu::PictureCapture;
    pollster::block_on(async {
        let mut canvas = Canvas::default();
        canvas.rect(
            Rect::from_origin_size(Offset::new(8., 8.), Size::new(32., 16.)),
            Color::rgba(40, 100, 255, 180),
        );
        let mut capture = PictureCapture::new().await?;
        let image = capture
            .capture_display_list(canvas.finish(), Size::new(48., 32.), 2.)
            .await?;
        let path = std::env::args_os()
            .nth(1)
            .unwrap_or_else(|| "picture.png".into());
        std::fs::write(path, image.encode_png_async().await?)?;
        Ok(())
    })
}

#[cfg(target_arch = "wasm32")]
fn main() {}

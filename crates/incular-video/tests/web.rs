//! Lets `scripts/web-video-frames.py` make frames of a video element in a
//! browser and read them later.
#![allow(missing_docs)]

fn main() {}

#[cfg(target_arch = "wasm32")]
mod page {
    use incular_video::VideoFrame;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    pub struct Kept(VideoFrame);

    #[wasm_bindgen]
    pub fn keep(element: web_sys::HtmlVideoElement) -> Option<Kept> {
        VideoFrame::from_video_element(element).map(Kept)
    }

    #[wasm_bindgen]
    impl Kept {
        /// The pixels in RGBA.
        pub async fn read(&self) -> Result<Vec<u8>, String> {
            let pixels = self.0.read().await.map_err(|error| error.to_string())?;
            Ok(pixels.to_rgba())
        }
    }
}

use incular_core::Color;
use incular_platform::{PhysicalSize, TransparencyMode};
use incular_wgpu::WgpuRenderer;

struct RawWindowHandles(raw_window_handle::RawWindowHandle);

// A function item, not a call: the compiler quotes the constructor's
// definition under a wrong call, and how much of it changes between versions.
const NEW: fn(RawWindowHandles, PhysicalSize, TransparencyMode, Color) = WgpuRenderer::new;

fn main() {}

//! Retain a complex enclosing mask in the existing window stencil. The
//! enclosed draws only test the stencil, and no later draw needs depth zero,
//! so the closing decrement can be omitted. On a hit omit the opening draw
//! too. Offscreen stencils are shared scratch and never participate.
use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;

pub(crate) struct WindowStencil {
    _texture: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
    pub(super) coverage: Option<Coverage>,
}

impl WindowStencil {
    pub(super) fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let (texture, view) = create_stencil_attachment(device, width, height);
        Self {
            _texture: texture,
            view,
            coverage: None,
        }
    }
}

/// Exact inputs to the stencil rasterization. Path identity and fill rule
/// select the immutable mesh; instance bytes include the physical transform
/// and target dimensions, including every merged sibling's placement.
pub(super) struct Coverage {
    key: PathMeshKey,
    scissor: [u32; 4],
    first: GpuPathInstance,
    more: Vec<GpuPathInstance>,
}

impl Coverage {
    pub(super) fn instances(&self) -> usize {
        1 + self.more.len()
    }
}

pub(super) struct StencilPass {
    pub(super) size: [u32; 2],
    pub(super) view: wgpu::TextureView,
    pub(super) ops: wgpu::Operations<u32>,
}

impl StencilPass {
    pub(super) fn transient(view: wgpu::TextureView, size: [u32; 2]) -> Self {
        Self {
            view,
            size,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(0),
                store: wgpu::StoreOp::Discard,
            },
        }
    }
}

impl WgpuRenderer {
    /// Only called for a direct frame with two stencil commands. Splitting
    /// off the matching pair leaves no stencil writes in the interior.
    pub(super) fn enclosing_mask(
        &mut self,
        batches: &[DrawBatch],
        width: u32,
        height: u32,
        scale: f32,
    ) -> Option<(Coverage, bool)> {
        let [
            DrawBatch::StencilPath {
                clip,
                key,
                instance,
                more,
                increment: true,
            },
            ..,
            DrawBatch::StencilPath {
                key: closing,
                increment: false,
                ..
            },
        ] = batches
        else {
            return None;
        };
        if key != closing || stencil_depth(*clip) != 0 {
            return None;
        }
        let scissor = scissor_rect(*clip, width, height, scale)?;
        let mesh = self.gpu_path_cache.get_mut(key)?;
        // Storing and loading a full attachment can cost more than replay on
        // tiled GPUs. Require a complex draw and scale the cutoff with area.
        let triangles = u64::from(mesh.index_count / 3) * (1 + more.len() as u64);
        if triangles < 256.max(u64::from(width) * u64::from(height) / 1024) {
            return None;
        }
        mesh.last_used_frame = self.mesh_arena.epoch;
        let cached = self
            .window_gpu
            .stencil
            .as_mut()
            .and_then(|s| s.coverage.take());
        if let Some(old) = &cached
            && old.key == *key
            && old.scissor == scissor
            && bytemuck::bytes_of(&old.first) == bytemuck::bytes_of(instance)
            && bytemuck::cast_slice::<_, u8>(&old.more) == bytemuck::cast_slice::<_, u8>(more)
        {
            return cached.map(|c| (c, true));
        }
        let mut placements = cached.map_or_else(Vec::new, |c| c.more);
        placements.clone_from(more);
        Some((
            Coverage {
                key: *key,
                scissor,
                first: *instance,
                more: placements,
            },
            false,
        ))
    }

    pub(super) fn window_stencil_pass(
        &mut self,
        retained: Option<&(Coverage, bool)>,
    ) -> StencilPass {
        let window = &mut self.window_gpu;
        let stencil = window.stencil.get_or_insert_with(|| {
            self.counters.stencil_texture_creations += 1;
            WindowStencil::new(&self.device, window.config.width, window.config.height)
        });
        // An aborted pass must never leave a usable key for overwritten data.
        stencil.coverage = None;
        let mut pass = StencilPass::transient(
            stencil.view.clone(),
            [window.config.width, window.config.height],
        );
        if let Some((_, hit)) = retained {
            pass.ops.store = wgpu::StoreOp::Store;
            if *hit {
                pass.ops.load = wgpu::LoadOp::Load;
            }
        }
        pass
    }
}

//! GPU selection for sparse text batches. The ordinary CPU trim can skip
//! only two ends. Here each workgroup compacts a contiguous block in paint
//! order and writes its own DrawIndirectArgs. A single native multi-draw
//! consumes the blocks in order, using the existing text pipeline.
//!
//! The first eligible pass per submission has the scratch arena. No later
//! queue write can overwrite its parameters before the GPU consumes them.
//! Smaller, dense, oversized and unsupported batches stay on the direct path.

use super::*;
use wgpu::{Buffer, BufferUsages as Usage, Device};

const LANES: usize = 128;
pub(super) const MIN_BATCH: usize = 1024;
const MAX_BLOCKS: usize = 512;
const STRIDE: usize = size_of::<GpuSnappedGlyph>();
const ARGS: usize = size_of::<wgpu::util::DrawIndirectArgs>();
const _: () = assert!(STRIDE == 48 && ARGS == 16 && crate::pipelines::SLOT_TABLE_SLOTS == 256);

pub(crate) fn features() -> wgpu::Features {
    // COUNT guarantees that multi_draw_indirect isn't emulated as N calls.
    wgpu::Features::INDIRECT_FIRST_INSTANCE | wgpu::Features::MULTI_DRAW_INDIRECT_COUNT
}

/// Indirect validation compiles internal shaders at device creation.
/// Instance flags precede adapter selection: keep validation for *any*
/// candidate capable of native multi-draw. Never dispatch if a user
/// explicitly disabled it. Respect a force-on even on direct-only hosts.
pub(crate) fn configure(descriptor: &mut wgpu::InstanceDescriptor) -> bool {
    let candidates = descriptor.backends & wgpu::Instance::enabled_backend_features();
    configure_validation(
        &mut descriptor.flags,
        candidates,
        std::env::var_os("INCULAR_GPU_DISABLE_INDIRECT_GLYPHS").is_none(),
        std::env::var_os("WGPU_VALIDATION_INDIRECT_CALL").is_some(),
    )
}

fn configure_validation(
    flags: &mut wgpu::InstanceFlags,
    candidates: wgpu::Backends,
    enabled: bool,
    explicit: bool,
) -> bool {
    let possible = enabled
        && !cfg!(target_arch = "wasm32")
        && candidates.intersects(wgpu::Backends::DX12 | wgpu::Backends::VULKAN);
    if !possible && !explicit {
        flags.remove(wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL);
    }
    possible && flags.contains(wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL)
}

pub(crate) fn supported(adapter: &wgpu::Adapter) -> bool {
    let flags = wgpu::DownlevelFlags::INDIRECT_EXECUTION | wgpu::DownlevelFlags::COMPUTE_SHADERS;
    adapter.features().contains(features())
        && adapter.get_downlevel_capabilities().flags.contains(flags)
}

fn capacity(limits: &wgpu::Limits) -> u64 {
    let bytes = (MAX_BLOCKS * LANES * STRIDE) as u64;
    if limits.max_compute_invocations_per_workgroup < LANES as u32
        || limits.max_compute_workgroup_size_x < LANES as u32
        || limits.max_compute_workgroup_storage_size < 16
        || limits.max_compute_workgroups_per_dimension < MAX_BLOCKS as u32
        || limits.max_storage_buffers_per_shader_stage < 4
        || limits.max_storage_buffer_binding_size < bytes
        || limits.max_buffer_size < bytes
    {
        0
    } else {
        limits
            .max_storage_buffer_binding_size
            .min(u64::from(u32::MAX))
    }
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
struct Block {
    word: u32,
    count: u32,
    slot: u32,
    reserved: u32,
    clip: [f32; 4],
}

#[derive(Default)]
pub(super) struct IndirectGlyphs {
    input_limit: u64,
    blocks: Vec<Block>,
    scratch: Option<Scratch>,
    busy: bool,
}

impl IndirectGlyphs {
    pub(super) fn new(device: &Device) -> Self {
        if !device.features().contains(features()) {
            return Self::default();
        }
        Self {
            input_limit: capacity(&device.limits()),
            ..Self::default()
        }
    }

    pub(super) fn begin(&mut self, input: &Buffer) -> bool {
        self.blocks.clear();
        if self.scratch.as_ref().is_some_and(|s| s.input != *input) {
            self.scratch = None;
        }
        !self.busy && input.size() <= self.input_limit
    }

    pub(super) fn submitted(&mut self) {
        self.busy = false;
    }

    pub(super) fn bytes(&self) -> u64 {
        self.scratch
            .as_ref()
            .map_or(0, |s| s.commands.size() + s.output.size() + s.params.size())
    }

    pub(super) fn trim(&mut self) -> usize {
        let bytes = self.bytes();
        self.scratch = None;
        self.blocks = Vec::new();
        bytes as usize
    }

    pub(super) fn plan(
        &mut self,
        slots: &SlotFrame,
        start: u64,
        glyphs: &[GpuGlyphInstance],
        [x, y, w, h]: [u32; 4],
    ) {
        let groups = glyphs.len().div_ceil(LANES);
        if glyphs.len() < MIN_BATCH || self.blocks.len() + groups > MAX_BLOCKS {
            return;
        }
        // append_glyph only merges equal slots. The packed stream may
        // follow an affine run, so address the source in words, not glyphs.
        let slot = glyphs[0].draw_slot();
        let Some([dx, dy]) = slots.static_glyph_offset(slot) else {
            return;
        };
        let clip = [x, y, x + w, y + h].map(|v| v as f32);
        // Admission only: misprediction cannot suppress any pixels.
        let outside = (0..8)
            .filter(|i| {
                let [left, top, width, height] = glyphs[i * (glyphs.len() - 1) / 7].rect;
                left + width + dx < clip[0] - 2.
                    || left + dx > clip[2] + 2.
                    || top + height + dy < clip[1] - 2.
                    || top + dy > clip[3] + 2.
            })
            .count();
        if outside < 4 {
            return;
        }
        self.blocks.extend((0..groups).map(|group| Block {
            word: (start / 4) as u32 + (group * LANES * STRIDE / 4) as u32,
            count: (glyphs.len() - group * LANES).min(LANES) as u32,
            slot,
            reserved: 0,
            clip,
        }));
    }

    pub(super) fn draw(&self, next: &mut usize, start: u64, count: usize) -> Option<Draw<'_>> {
        if u64::from(self.blocks.get(*next)?.word) * 4 != start {
            return None;
        }
        let first = *next;
        let groups = count.div_ceil(LANES);
        *next += groups;
        Some(Draw {
            scratch: self.scratch.as_ref().expect("encoded before drawing"),
            offset: (first * ARGS) as u64,
            count: groups as u32,
        })
    }
}

pub(super) struct Draw<'a> {
    scratch: &'a Scratch,
    offset: u64,
    count: u32,
}

impl Draw<'_> {
    pub(super) fn encode(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(1, self.scratch.output.slice(..));
        pass.multi_draw_indirect(&self.scratch.commands, self.offset, self.count);
    }
}

struct Scratch {
    input: Buffer,
    params: Buffer,
    output: Buffer,
    commands: Buffer,
    bindings: wgpu::BindGroup,
    uploaded: Vec<Block>,
}

impl Scratch {
    fn new(
        device: &Device,
        pipeline: &wgpu::ComputePipeline,
        input: &Buffer,
        slots: &Buffer,
        blocks: usize,
    ) -> Self {
        let buffer = |label, stride, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: (blocks.next_power_of_two() * stride) as u64,
                usage: Usage::STORAGE | usage,
                mapped_at_creation: false,
            })
        };
        let params = buffer(
            "incular glyph visibility",
            size_of::<Block>(),
            Usage::COPY_DST,
        );
        let output = buffer("incular visible glyphs", LANES * STRIDE, Usage::VERTEX);
        let commands = buffer(
            "incular glyph commands",
            ARGS,
            Usage::INDIRECT | Usage::COPY_SRC,
        );
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("incular indirect glyph buffers"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &std::array::from_fn::<_, 5, _>(|i| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: [input, &params, &output, &commands, slots][i].as_entire_binding(),
            }),
        });
        Self {
            input: input.clone(),
            params,
            output,
            commands,
            bindings,
            uploaded: Vec::new(),
        }
    }
}

fn pipeline(device: &Device) -> Option<wgpu::ComputePipeline> {
    // An optional optimization must not take down a renderer if a driver's
    // shader validation is stricter than the exposed feature set.
    #[cfg(not(target_arch = "wasm32"))]
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("incular glyph compaction"),
        source: crate::built_in_shaders::decode(crate::built_in_shaders::INDIRECT_GLYPHS),
    });
    let compiled = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("incular glyph compaction"),
        layout: None,
        module: &module,
        entry_point: Some("compact"),
        compilation_options: Default::default(),
        cache: None,
    });
    #[cfg(not(target_arch = "wasm32"))]
    if pollster::block_on(scope.pop()).is_some() {
        return None;
    }
    Some(compiled)
}

impl WgpuRenderer {
    pub(super) fn compact_glyphs(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let plan = &mut self.indirect_glyphs;
        if plan.blocks.is_empty() {
            return;
        }
        let Some(pipeline) = self
            .shared
            .inner
            .glyph_compaction
            .get_or_init(|| pipeline(&self.device))
        else {
            plan.blocks.clear();
            plan.input_limit = 0;
            return;
        };
        let groups = plan.blocks.len();
        if plan
            .scratch
            .as_ref()
            .is_none_or(|s| s.commands.size() < (groups * ARGS) as u64)
        {
            plan.scratch = Some(Scratch::new(
                &self.device,
                pipeline,
                &self.glyph_instances,
                &self.slot_buffer,
                groups,
            ));
        }
        let scratch = plan.scratch.as_mut().expect("allocated for this pass");
        if scratch.uploaded != plan.blocks {
            let data = bytemuck::cast_slice(&plan.blocks);
            self.uploads.write(&self.queue, &scratch.params, 0, data);
            self.counters.buffer_upload_bytes += data.len() as u64;
            self.counters.buffer_uploads += 1;
            scratch.uploaded.clone_from(&plan.blocks);
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("incular select visible glyphs"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &scratch.bindings, &[]);
        pass.dispatch_workgroups(groups as u32, 1, 1);
        plan.busy = true;
        self.counters.glyph_compaction_dispatches += 1;
        self.counters.glyph_indirect_commands += groups as u64;
    }
}

#[cfg(test)]
#[path = "../../tests/unit/indirect_glyphs.rs"]
mod tests;

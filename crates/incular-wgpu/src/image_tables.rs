//! Batch differently sized, immutable image views without copying pixels.
//! Repeat the first view to avoid requiring partially-bound descriptors.
use super::*;
use crate::bind_layouts::IMAGE_VIEWS;
use crate::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ImageTable {
    ids: [ImageId; IMAGE_VIEWS],
    len: usize,
}

impl ImageTable {
    fn new(first: ImageId) -> Self {
        Self {
            ids: [first; IMAGE_VIEWS],
            len: 1,
        }
    }
    pub(crate) fn still_live(&self, cache: &RendererImageCache<ImageId, GpuImage>) -> bool {
        self.ids[..self.len]
            .iter()
            .all(|id| cache.get(id).is_some())
    }

    fn index(&mut self, image: ImageId) -> Option<usize> {
        if let Some(index) = self.ids[..self.len].iter().position(|id| *id == image) {
            return Some(index);
        }
        let index = self.len;
        *self.ids.get_mut(index)? = image;
        self.len += 1;
        Some(index)
    }
}

/// Only append to the immediately preceding draw. The spare LOD component
/// can carry a descriptor index for linear and nearest, but not for mipmaps
/// or icon strips. Keep same-image draws on their usual fast path.
pub(crate) fn extend(
    batches: &mut [DrawBatch],
    clip: ClipState,
    image: ImageId,
    mut instance: GpuImageInstance,
) -> bool {
    let Some(DrawBatch::Images {
        image: first,
        clip: previous,
        table,
        instances,
        bounds,
        binding: ImageBinding::Cached,
        ..
    }) = batches.last_mut()
    else {
        return false;
    };
    let simple = |i: &GpuImageInstance| matches!(i.translation[2], -1. | 0.);
    if *previous != clip
        || !simple(&instance)
        || (table.is_none() && (*first == image || !instances.iter().all(simple)))
    {
        return false;
    }
    let Some(index) = table
        .get_or_insert_with(|| ImageTable::new(*first))
        .index(image)
    else {
        return false;
    };
    instance.translation[3] = index as f32;
    bounds.add(
        quad_bounds(instance.rect, instance.affine, &instance.translation),
        instance.draw_slot(),
    );
    instances.push(instance);
    true
}

#[derive(Clone)]
pub(crate) struct TablePipeline {
    pub(crate) pipeline: DeferredPipeline,
    #[cfg(not(incular_d3d11))]
    pub(crate) layout: wgpu::BindGroupLayout,
    pub(crate) indexed: bool,
}

#[cfg(not(incular_d3d11))]
pub(crate) fn indexing_features() -> wgpu::Features {
    wgpu::Features::TEXTURE_BINDING_ARRAY
        | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
}

#[cfg(not(incular_d3d11))]
impl TablePipeline {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        mut layouts: SharedBindGroupLayoutsOwned,
    ) -> Option<Self> {
        let limits = device.limits();
        // One sampled texture in the clip group. Fixed slots occupy 2..=9.
        if limits.max_sampled_textures_per_shader_stage < IMAGE_VIEWS as u32 + 1
            || limits.max_bindings_per_bind_group < IMAGE_VIEWS as u32 + 2
        {
            return None;
        }
        let indexed = device.features().contains(indexing_features())
            && limits.max_binding_array_elements_per_shader_stage >= IMAGE_VIEWS as u32;
        let mut entries = vec![layout_entry(1, BindingKind::Sampler)];
        if indexed {
            let mut textures = layout_entry(0, BindingKind::FloatTexture);
            textures.count = std::num::NonZeroU32::new(IMAGE_VIEWS as u32);
            entries.push(textures);
        } else {
            entries.extend(
                (2..2 + IMAGE_VIEWS as u32).map(|i| layout_entry(i, BindingKind::FloatTexture)),
            );
        }
        let label = "incular image table";
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(label),
            entries: &entries,
        });
        layouts.images = layout.clone();
        let mut contract = pipeline_contracts()
            .into_iter()
            .find(|c| c.class == PipelineClass::Image)
            .expect("image contract");
        contract.label = label;
        contract.shader_module_label = label;
        contract.shader = if indexed {
            crate::built_in_shaders::IMAGE_INDEXED
        } else {
            crate::built_in_shaders::IMAGE_FIXED
        };
        let gpu = device.clone();
        let pipeline = DeferredPipeline::new(device, label, true, move |stenciled| {
            create_contract_pipeline(&gpu, format, &contract, &layouts.borrowed(), stenciled)
        });
        Some(Self {
            pipeline,
            layout,
            indexed,
        })
    }

    pub(crate) fn bind(
        &self,
        device: &wgpu::Device,
        images: &RendererImageCache<ImageId, GpuImage>,
        sampler: &wgpu::Sampler,
        table: &ImageTable,
    ) -> wgpu::BindGroup {
        let views = table.ids.map(|id| {
            &images
                .get(&id)
                .expect("resolved image in table")
                .resource
                .resource
                .view
        });
        let sampler_entry = wgpu::BindGroupEntry {
            binding: 1,
            resource: wgpu::BindingResource::Sampler(sampler),
        };
        let indexed;
        let fixed: [wgpu::BindGroupEntry<'_>; IMAGE_VIEWS + 1];
        let entries: &[_] = if self.indexed {
            indexed = [
                sampler_entry,
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureViewArray(&views),
                },
            ];
            &indexed
        } else {
            fixed = std::array::from_fn(|i| {
                if i == 0 {
                    sampler_entry.clone()
                } else {
                    wgpu::BindGroupEntry {
                        binding: i as u32 + 1,
                        resource: wgpu::BindingResource::TextureView(views[i - 1]),
                    }
                }
            });
            &fixed
        };
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("incular image views"),
            layout: &self.layout,
            entries,
        })
    }
}

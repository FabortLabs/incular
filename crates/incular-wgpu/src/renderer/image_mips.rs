//! Build a native WGPU mip chain only for raw images that are minified.

use super::*;

pub(super) struct RawImageMipper {
    layout: wgpu::BindGroupLayout,
    base: wgpu::RenderPipeline,
    mip: wgpu::RenderPipeline,
}

impl RawImageMipper {
    fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("incular raw image mip source layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("incular raw image mip pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("incular raw image mip shader"),
            source: crate::built_in_shaders::decode(crate::built_in_shaders::RAW_IMAGE_MIP_SHADER),
        });
        let pipeline = |fragment| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let base = pipeline("fs_base");
        let mip = pipeline("fs_mip");
        Self { layout, base, mip }
    }

    fn record(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        input: &wgpu::TextureView,
        output: &wgpu::TextureView,
        base: bool,
    ) {
        let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("incular raw image mip source"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(input),
            }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("incular raw image mip level"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(if base { &self.base } else { &self.mip });
        pass.set_bind_group(0, &binding, &[]);
        pass.draw(0..3, 0..1);
    }
}

impl WgpuRenderer {
    /// Builds the image's full mip chain once and returns its highest level,
    /// or `None` when the image has no levels above its base. Shaders cannot
    /// query the level count on WebGL2, so callers clamp LODs to this level.
    pub(super) fn ensure_raw_image_mips(&mut self, id: ImageId) -> Option<u32> {
        let entry = self.image_cache.get(&id)?;
        let source = entry.resource.resource.clone();
        let width = source.width;
        let height = source.height;
        let levels = u32::BITS - width.max(height).leading_zeros();
        if levels <= 1 {
            return None;
        }
        if entry.resource.mips.is_some() {
            return Some(levels - 1);
        }
        let mipper = self
            .raw_image_mipper
            .get_or_insert_with(|| RawImageMipper::new(&self.device));
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("incular retained raw mip chain"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("incular raw image mip generation"),
            });
        let mut previous = source.view.clone();
        let mut bytes = 0;
        for level in 0..levels {
            let next = texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            });
            mipper.record(&self.device, &mut encoder, &previous, &next, level == 0);
            previous = next;
            bytes += u64::from((width >> level).max(1)) * u64::from((height >> level).max(1)) * 4;
        }
        self.submit(encoder);
        let entry = self.image_cache.get_mut(&id)?;
        entry.resource.mips = Some(GpuImageMips {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            bytes,
        });
        Some(levels - 1)
    }
}

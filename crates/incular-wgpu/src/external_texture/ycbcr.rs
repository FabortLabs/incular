//! Reads images that Vulkan samples only through a `VkSamplerYcbcrConversion`,
//! which `wgpu` cannot express: the vendor formats of Android's cameras and
//! decoders.
//!
//! Two small passes copy the stored samples, not converted, into an `R8Unorm`
//! and an `Rg8Unorm` texture that are drawn like any other YUV frame. That is
//! 1.5 bytes a pixel written, against 4 for RGB, and one place that knows
//! about colors. The textures are used again once nothing shows them.
//!
//! The sequence of calls follows `wgpu-external-frame`
//! (<https://crates.io/crates/wgpu-external-frame>), which waterkit uses.

use std::{ffi::CStr, io::Cursor, sync::Arc};

use ash::vk;
use incular_platform::PhysicalSize;
use wgpu::hal::api::Vulkan;

use super::{GpuDevice, GpuTexture, GpuTextureError, Plane, YuvLayout};

// Made from the sources next to them with
// `glslangValidator -V --target-env vulkan1.1 -g0 -Os <source> -o <source>.spv`.
const VERTEX: &[u8] = include_bytes!("ycbcr.vert.spv");
const FRAGMENT: &[u8] = include_bytes!("ycbcr.frag.spv");

/// Planes of the largest formats: a sampler with a conversion can take a
/// descriptor for each.
const DESCRIPTORS: u32 = 3;

const COLOR: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

fn rejected(error: vk::Result) -> GpuTextureError {
    GpuTextureError::Rejected(error.to_string())
}

/// Opens a device with sampler conversions and `extensions`, neither of which
/// `wgpu` turns on. `None` if it is not a Vulkan device that has them all.
pub(super) fn request_device(
    adapter: &wgpu::Adapter,
    descriptor: &wgpu::DeviceDescriptor<'_>,
    extensions: &'static [&'static CStr],
) -> Option<Result<(wgpu::Device, wgpu::Queue), wgpu::RequestDeviceError>> {
    let mut conversion = vk::PhysicalDeviceSamplerYcbcrConversionFeatures::default();
    // SAFETY: the guard only lends the adapter. The callback adds extensions
    // and a feature the driver reports and changes nothing else; `wgpu` does
    // not put that feature's structure in the chain itself.
    let opened = unsafe {
        let adapter = adapter.as_hal::<Vulkan>()?;
        let properties = adapter.physical_device_capabilities();
        if properties.properties().api_version < vk::API_VERSION_1_1
            || !extensions
                .iter()
                .all(|name| properties.supports_extension(name))
        {
            return None;
        }
        adapter
            .shared_instance()
            .raw_instance()
            .get_physical_device_features2(
                adapter.raw_physical_device(),
                &mut vk::PhysicalDeviceFeatures2::default().push_next(&mut conversion),
            );
        if conversion.sampler_ycbcr_conversion == vk::FALSE {
            return None;
        }
        conversion.p_next = std::ptr::null_mut();
        adapter.open_with_callback(
            descriptor.required_features,
            &descriptor.required_limits,
            &descriptor.memory_hints,
            Some(Box::new(|arguments| {
                for name in extensions {
                    if !arguments.extensions.contains(name) {
                        arguments.extensions.push(name);
                    }
                }
                *arguments.create_info = arguments.create_info.push_next(&mut conversion);
            })),
        )
    };
    // Any failure is one `wgpu` runs into and reports as well.
    let opened = opened.ok()?;
    // SAFETY: the device was opened from this adapter with this descriptor.
    Some(unsafe { adapter.create_device_from_hal::<Vulkan>(opened, descriptor) })
}

/// What a conversion is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Format {
    /// `UNDEFINED` for a format only the driver knows.
    pub(super) format: vk::Format,
    /// The driver's number for it, or zero.
    pub(super) external: u64,
    pub(super) chroma_offsets: [vk::ChromaLocation; 2],
    /// Where red, green, blue and alpha come from: some drivers name a format
    /// with U and V the other way round.
    pub(super) components: [vk::ComponentSwizzle; 4],
}

/// An image to read, with memory of its own. Destroyed with this value.
pub(super) struct Source {
    pub(super) device: ash::Device,
    pub(super) image: vk::Image,
    pub(super) memory: vk::DeviceMemory,
    /// The queue family that wrote it last.
    pub(super) owner: u32,
    pub(super) format: Format,
    pub(super) size: PhysicalSize,
}

impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: both handles are this value's own, or null. It is dropped
        // before anything was submitted, or once that is done.
        unsafe {
            self.device.destroy_image(self.image, None);
            self.device.free_memory(self.memory, None);
        }
    }
}

/// The passes and textures of one device.
#[derive(Default)]
pub(super) struct Converter {
    /// One for each format seen, which is one for a camera.
    pipelines: Vec<Arc<Pipelines>>,
    targets: Vec<Target>,
    /// Counts the frames converted.
    now: u64,
}

struct Target {
    texture: GpuTexture,
    /// [`Converter::now`] when it was last written.
    used: u64,
}

impl Target {
    fn is_free(&self) -> bool {
        Arc::strong_count(&self.texture.shared) == 1
    }
}

/// Frames converted until a free target that fits none of them goes. Two
/// cameras or videos of different sizes both keep theirs, whatever their rates.
const KEPT_FOR: u64 = 32;

impl std::fmt::Debug for Converter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Converter")
            .field("targets", &self.targets.len())
            .finish_non_exhaustive()
    }
}

impl Converter {
    pub(super) fn release_textures(&mut self) {
        self.targets.clear();
    }

    /// Submits the passes for `source` and returns the frame they write.
    pub(super) fn convert(
        &mut self,
        gpu: &GpuDevice,
        source: Source,
    ) -> Result<GpuTexture, GpuTextureError> {
        let pipelines = self.pipelines(&source)?;
        let mut prepare = gpu.device().create_command_encoder(&Default::default());
        let target = self.target(gpu, source.size, &mut prepare)?;
        // The state their last use left them in, for the passes to rely on.
        prepare.transition_resources(
            std::iter::empty(),
            target.planes().map(|texture| wgpu::wgt::TextureTransition {
                texture,
                selector: None,
                state: wgpu::TextureUses::RESOURCE,
            }),
        );
        let images = {
            let image = |texture: &wgpu::Texture| {
                // SAFETY: the guard only lends the texture, which outlives
                // the passes: `prepare` uses it in the same submission.
                unsafe {
                    texture
                        .as_hal::<Vulkan>()
                        .map(|texture| texture.raw_handle())
                }
                .ok_or(GpuTextureError::SharedHandlesUnsupported)
            };
            let planes = &target.shared.planes;
            [image(&planes[0].texture)?, image(&planes[1].texture)?]
        };
        let frame = Frame::new(pipelines, source, images)?;
        let mut passes = gpu.device().create_command_encoder(&Default::default());
        // SAFETY: the encoder records nothing but this, and `frame` lives
        // until the queue is done with it.
        unsafe {
            passes.as_hal_mut::<Vulkan, _, _>(|encoder| {
                let encoder = encoder.ok_or(GpuTextureError::SharedHandlesUnsupported)?;
                frame.record(encoder.raw_handle());
                Ok::<_, GpuTextureError>(())
            })?;
        }
        gpu.queue().submit([prepare.finish(), passes.finish()]);
        gpu.queue().on_submitted_work_done(move || drop(frame));
        Ok(target)
    }

    fn pipelines(&mut self, source: &Source) -> Result<Arc<Pipelines>, GpuTextureError> {
        if let Some(known) = self
            .pipelines
            .iter()
            .find(|known| known.format == source.format)
        {
            return Ok(Arc::clone(known));
        }
        let new = Arc::new(Pipelines::new(&source.device, source.format)?);
        self.pipelines.push(Arc::clone(&new));
        Ok(new)
    }

    /// Textures for a frame that nothing else shows.
    fn target(
        &mut self,
        gpu: &GpuDevice,
        size: PhysicalSize,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<GpuTexture, GpuTextureError> {
        self.now += 1;
        let now = self.now;
        self.targets
            .retain(|target| now - target.used <= KEPT_FOR || !target.is_free());
        if let Some(free) = self
            .targets
            .iter_mut()
            .find(|target| target.texture.size() == size && target.is_free())
        {
            free.used = now;
            return Ok(free.texture.clone());
        }
        let target = gpu.checked(|| {
            let planes = YuvLayout::Nv12.textures(size).map(|plane| {
                let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
                    label: Some("incular hardware buffer plane"),
                    size: wgpu::Extent3d {
                        width: plane.size.width,
                        height: plane.size.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: plane.format,
                    usage: super::REQUIRED_USAGES | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                let plane = Plane::whole(texture, wgpu::TextureAspect::All);
                // Otherwise `wgpu`, which does not see the passes write,
                // clears the texture when it is first read.
                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &plane.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations::default(),
                    })],
                    ..Default::default()
                });
                plane
            });
            gpu.wrap(planes.collect(), Some(YuvLayout::Nv12), size)
        })?;
        self.targets.push(Target {
            texture: target.clone(),
            used: now,
        });
        Ok(target)
    }
}

/// What depends on the format only. Null handles are of steps not reached.
struct Pipelines {
    device: ash::Device,
    format: Format,
    conversion: vk::SamplerYcbcrConversion,
    sampler: vk::Sampler,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    /// Luma, then color.
    passes: [vk::RenderPass; 2],
    pipelines: [vk::Pipeline; 2],
}

impl Pipelines {
    fn new(device: &ash::Device, format: Format) -> Result<Self, GpuTextureError> {
        let mut this = Self {
            device: device.clone(),
            format,
            conversion: vk::SamplerYcbcrConversion::null(),
            sampler: vk::Sampler::null(),
            set_layout: vk::DescriptorSetLayout::null(),
            layout: vk::PipelineLayout::null(),
            passes: [vk::RenderPass::null(); 2],
            pipelines: [vk::Pipeline::null(); 2],
        };
        // SAFETY: every description is complete and names objects of this
        // device made just before. The device has the conversion feature, and
        // `format` is what the driver reported for the image.
        unsafe { this.create() }.map_err(rejected)?;
        Ok(this)
    }

    /// # Safety
    ///
    /// The device must have the `samplerYcbcrConversion` feature and support
    /// the format.
    unsafe fn create(&mut self) -> Result<(), vk::Result> {
        let device = &self.device;
        let mut external =
            vk::ExternalFormatANDROID::default().external_format(self.format.external);
        let mut conversion = vk::SamplerYcbcrConversionCreateInfo::default()
            .format(self.format.format)
            .ycbcr_model(vk::SamplerYcbcrModelConversion::RGB_IDENTITY)
            .ycbcr_range(vk::SamplerYcbcrRange::ITU_FULL)
            .x_chroma_offset(self.format.chroma_offsets[0])
            .y_chroma_offset(self.format.chroma_offsets[1])
            // Texels are copied one to one.
            .chroma_filter(vk::Filter::NEAREST);
        if self.format.external != 0 {
            conversion = conversion.push_next(&mut external);
        } else {
            let [r, g, b, a] = self.format.components;
            conversion = conversion.components(vk::ComponentMapping { r, g, b, a });
        }
        // SAFETY: the caller's promise covers this function.
        unsafe {
            self.conversion = device.create_sampler_ycbcr_conversion(&conversion, None)?;
            let mut with_conversion =
                vk::SamplerYcbcrConversionInfo::default().conversion(self.conversion);
            self.sampler = device.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .push_next(&mut with_conversion),
                None,
            )?;
            let samplers = [self.sampler];
            let bindings = [vk::DescriptorSetLayoutBinding::default()
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)
                .immutable_samplers(&samplers)];
            self.set_layout = device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            let layouts = [self.set_layout];
            self.layout = device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(&layouts),
                None,
            )?;
            for (pass, format) in self
                .passes
                .iter_mut()
                .zip([vk::Format::R8_UNORM, vk::Format::R8G8_UNORM])
            {
                *pass = render_pass(device, format)?;
            }
            let vertex = shader(device, VERTEX)?;
            let fragment = shader(device, FRAGMENT);
            let made = fragment.and_then(|fragment| {
                let made = pipelines(device, self.layout, self.passes, [vertex, fragment]);
                device.destroy_shader_module(fragment, None);
                made
            });
            device.destroy_shader_module(vertex, None);
            self.pipelines = made?;
        }
        Ok(())
    }
}

impl Drop for Pipelines {
    fn drop(&mut self) {
        // SAFETY: the handles are this value's own, or null. Every submitted
        // frame holds this value until the queue is done with it.
        unsafe {
            for pipeline in self.pipelines {
                self.device.destroy_pipeline(pipeline, None);
            }
            for pass in self.passes {
                self.device.destroy_render_pass(pass, None);
            }
            self.device.destroy_pipeline_layout(self.layout, None);
            self.device
                .destroy_descriptor_set_layout(self.set_layout, None);
            self.device.destroy_sampler(self.sampler, None);
            self.device
                .destroy_sampler_ycbcr_conversion(self.conversion, None);
        }
    }
}

/// # Safety
///
/// `code` must be valid SPIR-V.
unsafe fn shader(device: &ash::Device, code: &[u8]) -> Result<vk::ShaderModule, vk::Result> {
    let words = ash::util::read_spv(&mut Cursor::new(code)).expect("embedded SPIR-V");
    // SAFETY: the caller's promise.
    unsafe {
        device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
    }
}

/// A pass that writes all of one plane and leaves it as `wgpu` expects a
/// texture it can sample.
///
/// # Safety
///
/// The device must be able to render to `format`.
unsafe fn render_pass(
    device: &ash::Device,
    format: vk::Format,
) -> Result<vk::RenderPass, vk::Result> {
    let attachments = [vk::AttachmentDescription::default()
        .format(format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::DONT_CARE)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
    let colors = [vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
    let subpasses = [vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&colors)];
    let readers = vk::PipelineStageFlags::VERTEX_SHADER
        | vk::PipelineStageFlags::FRAGMENT_SHADER
        | vk::PipelineStageFlags::COMPUTE_SHADER;
    let dependencies = [
        // Earlier draws have read the frame that was here before.
        vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(readers)
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE),
        vk::SubpassDependency::default()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
            .dst_stage_mask(readers)
            .dst_access_mask(vk::AccessFlags::SHADER_READ),
    ];
    // SAFETY: the description is complete and refers to itself only.
    unsafe {
        device.create_render_pass(
            &vk::RenderPassCreateInfo::default()
                .attachments(&attachments)
                .subpasses(&subpasses)
                .dependencies(&dependencies),
            None,
        )
    }
}

/// The pipeline of each plane.
///
/// # Safety
///
/// The objects must be ones [`Pipelines::create`] made on this device.
unsafe fn pipelines(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    passes: [vk::RenderPass; 2],
    [vertex, fragment]: [vk::ShaderModule; 2],
) -> Result<[vk::Pipeline; 2], vk::Result> {
    let input = vk::PipelineVertexInputStateCreateInfo::default();
    let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let rasterization = vk::PipelineRasterizationStateCreateInfo::default().line_width(1.);
    let multisample = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    let states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&states);
    let targets = [vk::PipelineColorBlendAttachmentState::default()
        .color_write_mask(vk::ColorComponentFlags::RGBA)];
    let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&targets);
    let constants = [vk::SpecializationMapEntry::default().size(size_of::<vk::Bool32>())];
    let mut made = [vk::Pipeline::null(); 2];
    for (index, pipeline) in made.iter_mut().enumerate() {
        let is_chroma = u32::from(index == 1).to_ne_bytes();
        let specialization = vk::SpecializationInfo::default()
            .map_entries(&constants)
            .data(&is_chroma);
        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vertex)
                .name(c"main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(fragment)
                .name(c"main")
                .specialization_info(&specialization),
        ];
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&input)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&rasterization)
            .multisample_state(&multisample)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(layout)
            .render_pass(passes[index]);
        // SAFETY: the state is complete, and the shaders fit the layout and
        // the pass. A first pipeline is destroyed if the second one fails.
        match unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None) }
        {
            Ok(new) => *pipeline = new[0],
            Err((_, error)) => {
                // SAFETY: nothing uses it yet, and null is ignored.
                unsafe { device.destroy_pipeline(made[0], None) };
                return Err(error);
            }
        }
    }
    Ok(made)
}

/// What the passes of one frame need. Null handles are of steps not reached.
struct Frame {
    pipelines: Arc<Pipelines>,
    source: Source,
    source_view: vk::ImageView,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    views: [vk::ImageView; 2],
    framebuffers: [vk::Framebuffer; 2],
}

impl Frame {
    fn new(
        pipelines: Arc<Pipelines>,
        source: Source,
        targets: [vk::Image; 2],
    ) -> Result<Self, GpuTextureError> {
        let mut this = Self {
            pipelines,
            source,
            source_view: vk::ImageView::null(),
            pool: vk::DescriptorPool::null(),
            set: vk::DescriptorSet::null(),
            views: [vk::ImageView::null(); 2],
            framebuffers: [vk::Framebuffer::null(); 2],
        };
        // SAFETY: the images are live ones of this device, the targets with
        // the formats and sizes of an NV12 frame as large as the source.
        unsafe { this.create(targets) }.map_err(rejected)?;
        Ok(this)
    }

    /// The size of each plane.
    fn extents(&self) -> [vk::Extent2D; 2] {
        let PhysicalSize { width, height } = self.source.size;
        [
            vk::Extent2D { width, height },
            vk::Extent2D {
                width: width.div_ceil(2),
                height: height.div_ceil(2),
            },
        ]
    }

    /// # Safety
    ///
    /// As [`Self::new`] explains.
    unsafe fn create(&mut self, targets: [vk::Image; 2]) -> Result<(), vk::Result> {
        let extents = self.extents();
        let device = &self.pipelines.device;
        let view = |image, format| {
            vk::ImageViewCreateInfo::default()
                .image(image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(format)
                .subresource_range(COLOR)
        };
        let mut conversion =
            vk::SamplerYcbcrConversionInfo::default().conversion(self.pipelines.conversion);
        // SAFETY: the caller's promise; everything else was made just before.
        unsafe {
            self.source_view = device.create_image_view(
                &view(self.source.image, self.source.format.format).push_next(&mut conversion),
                None,
            )?;
            let sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(DESCRIPTORS)];
            self.pool = device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )?;
            let layouts = [self.pipelines.set_layout];
            self.set = device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(self.pool)
                    .set_layouts(&layouts),
            )?[0];
            let images = [vk::DescriptorImageInfo::default()
                .image_view(self.source_view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            device.update_descriptor_sets(
                &[vk::WriteDescriptorSet::default()
                    .dst_set(self.set)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&images)],
                &[],
            );
            let formats = [vk::Format::R8_UNORM, vk::Format::R8G8_UNORM];
            for index in 0..2 {
                self.views[index] =
                    device.create_image_view(&view(targets[index], formats[index]), None)?;
                let attachments = [self.views[index]];
                self.framebuffers[index] = device.create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(self.pipelines.passes[index])
                        .attachments(&attachments)
                        .width(extents[index].width)
                        .height(extents[index].height)
                        .layers(1),
                    None,
                )?;
            }
        }
        Ok(())
    }

    /// # Safety
    ///
    /// `commands` must be recording, outside of a pass, for the queue of the
    /// renderer, and this value must outlive them.
    unsafe fn record(&self, commands: vk::CommandBuffer) {
        let Pipelines {
            device,
            layout,
            passes,
            pipelines,
            ..
        } = &*self.pipelines;
        // Another owner's image keeps its contents whatever layout is named
        // here, because the transfer of ownership defines them.
        let barrier = vk::ImageMemoryBarrier::default()
            .dst_access_mask(vk::AccessFlags::SHADER_READ)
            .old_layout(if self.source.owner == RENDERER_QUEUE_FAMILY {
                vk::ImageLayout::GENERAL
            } else {
                vk::ImageLayout::UNDEFINED
            })
            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .src_queue_family_index(self.source.owner)
            .dst_queue_family_index(RENDERER_QUEUE_FAMILY)
            .image(self.source.image)
            .subresource_range(COLOR);
        // SAFETY: the caller's promise. The passes draw three vertices that
        // no buffer holds, inside the framebuffer they were made with.
        unsafe {
            device.cmd_pipeline_barrier(
                commands,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
            device.cmd_bind_descriptor_sets(
                commands,
                vk::PipelineBindPoint::GRAPHICS,
                *layout,
                0,
                &[self.set],
                &[],
            );
            for (index, extent) in self.extents().into_iter().enumerate() {
                let area = vk::Rect2D::default().extent(extent);
                let viewport = vk::Viewport {
                    width: extent.width as f32,
                    height: extent.height as f32,
                    max_depth: 1.,
                    ..Default::default()
                };
                device.cmd_begin_render_pass(
                    commands,
                    &vk::RenderPassBeginInfo::default()
                        .render_pass(passes[index])
                        .framebuffer(self.framebuffers[index])
                        .render_area(area),
                    vk::SubpassContents::INLINE,
                );
                device.cmd_bind_pipeline(
                    commands,
                    vk::PipelineBindPoint::GRAPHICS,
                    pipelines[index],
                );
                device.cmd_set_viewport(commands, 0, &[viewport]);
                device.cmd_set_scissor(commands, 0, &[area]);
                device.cmd_draw(commands, 3, 1, 0, 0);
                device.cmd_end_render_pass(commands);
            }
        }
    }
}

/// `wgpu` opens its one queue in this family.
pub(super) const RENDERER_QUEUE_FAMILY: u32 = 0;

impl Drop for Frame {
    fn drop(&mut self) {
        let device = &self.pipelines.device;
        // SAFETY: the handles are this value's own, or null, and the queue is
        // done with them. The set goes with its pool.
        unsafe {
            for framebuffer in self.framebuffers {
                device.destroy_framebuffer(framebuffer, None);
            }
            for view in self.views {
                device.destroy_image_view(view, None);
            }
            device.destroy_descriptor_pool(self.pool, None);
            device.destroy_image_view(self.source_view, None);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/ycbcr.rs"]
mod tests;

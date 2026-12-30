//! Frames an application makes itself, shown by [`Texture`] widgets: a wgpu
//! render pass on the renderer's own device, which no pixels leave, and YUV
//! pictures from memory, as software decoders and webcams hand them out. A new
//! frame repaints the texture without rebuilding a widget.
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicU32, Ordering},
};

use incular::{
    material::FilledButton,
    platform::PhysicalSize,
    prelude::*,
    wgpu::{GpuDevice, GpuTexture, GpuTextureSource, YuvLayout, YuvPlane, external_texture},
};
use ui::Ui;

const SHADER: &str = "
@group(0) @binding(0) var<uniform> time: vec4<f32>;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex fn vs_main(@builtin(vertex_index) index: u32) -> Out {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Out(vec4<f32>(uv * vec2<f32>(2., -2.) + vec2<f32>(-1., 1.), 0., 1.), uv);
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
    let p = input.uv * 6. - 3.;
    let t = time.x;
    let ring = sqrt(dot(p, p) + 0.4);
    let v = (sin(p.x + t) + sin(p.y * 1.3 - t * 0.7) + sin(ring * 2. - t * 1.6)) / 6. + 0.5;
    let deep = mix(vec3<f32>(0.07, 0.10, 0.32), vec3<f32>(0.20, 0.42, 0.95), smoothstep(0., 0.55, v));
    return vec4<f32>(mix(deep, vec3<f32>(0.62, 0.96, 0.86), smoothstep(0.5, 1., v)), 1.);
}
";

/// Draws the plasma whenever the renderer wants a new frame of it.
struct Plasma {
    /// Seconds, as the bits of an `f32`. The UI thread sets it.
    time: Arc<AtomicU32>,
    pass: Mutex<Option<PlasmaPass>>,
}

/// What belongs to one device. A new device gets a new one.
struct PlasmaPass {
    gpu: GpuDevice,
    pipeline: wgpu::RenderPipeline,
    time: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    target: Option<GpuTexture>,
}

impl PlasmaPass {
    fn new(gpu: &GpuDevice) -> Self {
        let device = gpu.device();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("plasma"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("plasma"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let time = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("plasma time"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("plasma"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: time.as_entire_binding(),
            }],
        });
        Self {
            gpu: gpu.clone(),
            pipeline,
            time,
            bindings,
            target: None,
        }
    }

    fn draw(&mut self, size: PhysicalSize, time: f32) -> Option<GpuTexture> {
        if self.target.as_ref().is_none_or(|old| old.size() != size) {
            let created = self.gpu.create_texture(&wgpu::TextureDescriptor {
                label: Some("plasma"),
                size: wgpu::Extent3d {
                    width: size.width,
                    height: size.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            match created {
                Ok(texture) => self.target = Some(texture),
                Err(error) => {
                    eprintln!("no plasma: {error}");
                    return None;
                }
            }
        }
        let target = self.target.clone()?;
        let view = target.texture().create_view(&Default::default());
        let (device, queue) = (self.gpu.device(), self.gpu.queue());
        let uniform: Vec<u8> = [time, 0., 0., 0.]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        queue.write_buffer(&self.time, 0, &uniform);
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("plasma"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations::default(),
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bindings, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
        Some(target)
    }
}

impl GpuTextureSource for Plasma {
    fn texture(&self, gpu: &GpuDevice, size: PhysicalSize) -> Option<GpuTexture> {
        let mut pass = self.pass.lock().unwrap_or_else(PoisonError::into_inner);
        if pass.as_ref().is_none_or(|pass| pass.gpu != *gpu) {
            *pass = Some(PlasmaPass::new(gpu));
        }
        let time = f32::from_bits(self.time.load(Ordering::Relaxed));
        pass.as_mut()?.draw(size, time)
    }

    fn release(&self, gpu: &GpuDevice) {
        self.pass
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take_if(|pass| pass.gpu == *gpu);
    }
}

/// Color bars that move a pixel per frame, written as I420: the brightness of
/// every pixel, then blue and red differences for every four.
#[derive(Default)]
struct Bars {
    shift: AtomicU32,
    texture: Mutex<Option<GpuTexture>>,
}

impl Bars {
    const SIZE: PhysicalSize = PhysicalSize::new(224, 126);
    /// White, yellow, cyan, green, magenta, red and blue in BT.709.
    const COLORS: [[u8; 3]; 7] = [
        [235, 128, 128],
        [219, 16, 138],
        [188, 154, 16],
        [173, 42, 26],
        [78, 214, 230],
        [63, 102, 240],
        [32, 240, 118],
    ];

    /// One of the three planes, a row like all the others.
    fn plane(channel: usize, width: u32, height: u32, shift: u32) -> Vec<u8> {
        let row: Vec<u8> = (0..width)
            .map(|x| Self::COLORS[((x + shift) % width * 7 / width) as usize][channel])
            .collect();
        row.repeat(height as usize)
    }
}

impl GpuTextureSource for Bars {
    fn texture(&self, gpu: &GpuDevice, _: PhysicalSize) -> Option<GpuTexture> {
        let mut kept = self.texture.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.as_ref().is_none_or(|texture| texture.gpu() != gpu) {
            *kept = gpu.create_yuv_texture(YuvLayout::I420, Self::SIZE).ok();
        }
        let texture = kept.clone()?;
        let PhysicalSize { width, height } = Self::SIZE;
        let shift = self.shift.fetch_add(1, Ordering::Relaxed) % width;
        let (half_width, half_height) = (width / 2, height / 2);
        let y = Self::plane(0, width, height, shift);
        let u = Self::plane(1, half_width, half_height, shift / 2);
        let v = Self::plane(2, half_width, half_height, shift / 2);
        let plane = |data, stride| YuvPlane { data, stride };
        texture
            .write_yuv(&[
                plane(&y, width),
                plane(&u, half_width),
                plane(&v, half_width),
            ])
            .ok()?;
        Some(texture)
    }

    fn release(&self, _: &GpuDevice) {
        *self.texture.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

const PLASMA: u64 = 1;
const BARS: u64 = 2;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

fn main() {
    let textures = TextureRegistry::new();
    let registration = textures.register(PLASMA).expect("a free texture ID");
    let time = Arc::new(AtomicU32::new(0));
    registration.set_external_texture(external_texture(Plasma {
        time: Arc::clone(&time),
        pass: Mutex::default(),
    }));
    let bars = textures.register(BARS).expect("a free texture ID");
    bars.set_external_texture(external_texture(Bars::default()));
    // Announces a frame per display frame. Nothing is rebuilt for it.
    let ticker = Ticker::new(move |elapsed| {
        time.store(elapsed.as_secs_f32().to_bits(), Ordering::Relaxed);
        registration.mark_frame_available();
        bars.mark_frame_available();
    });
    ticker.start();
    let frozen = Signal::new(false);

    let mut options = WindowOptions::new("External texture");
    options.initial_logical_size = Size::new(800.0, 740.0);
    let app = Application::new_with_options(options, move |cx| {
        // Held here because `main` returns while the page keeps running.
        let _ = &ticker;
        let ui = Ui::new(cx);
        let freeze = frozen.get();
        let toggle = frozen.clone();
        let plasma = AspectRatio::new(
            16.0 / 9.0,
            ClipRRect::new(8.0, Texture::new(PLASMA).freeze(freeze)),
        );
        let label = if freeze { "Resume" } else { "Freeze" };
        let state = if freeze {
            ui.tag("Frozen", ui.colors.on_surface_variant)
        } else {
            ui.tag("Live", ui::GREEN)
        };
        let page = ui.page(
            "External texture",
            "Your own wgpu render pass and YUV frames inside the widget tree.",
            [
                ui.section(
                    "Plasma",
                    "A shader on the renderer's own device, drawn once per display frame. \
                 No pixels pass through the CPU and no widget rebuilds.",
                    ui.stack([
                        plasma.into(),
                        Row::new([
                            FilledButton::new(label)
                                .on_click(move || toggle.update(|frozen| *frozen = !*frozen))
                                .into(),
                            state,
                        ])
                        .spacing(12.0)
                        .into(),
                    ]),
                ),
                ui.section(
                    "YUV frames",
                    "Color bars in the format of cameras and video decoders. The GPU \
                 converts them while it draws.",
                    AspectRatio::new(
                        16.0 / 9.0,
                        ClipRRect::new(8.0, Texture::new(BARS).freeze(freeze)),
                    ),
                ),
            ],
        );
        textures.scope(page)
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native external texture application");
}

//! The bind group layouts of every built-in pipeline, as plain data. The
//! renderer creates its wgpu layouts from these tables, and the build script
//! reads them to precompile DX12 shaders for exactly the registers wgpu
//! assigns them.

/// Fixed descriptor count, also used by the shader generator.
pub(crate) const IMAGE_VIEWS: usize = 8;

/// Binding of the slot table: the clip group on WGPU, and a register of its
/// own on Direct3D 11, which binds no second group and whose Shader Model 5
/// has no register spaces.
pub(crate) const SLOT_TABLE_BINDING: u32 = 13;

/// What a layout binds at one binding index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BindingKind {
    /// A filterable 2D float texture.
    FloatTexture,
    /// A non-filterable 2D float texture, read with `textureLoad`.
    UnfilterableTexture,
    /// A 2D unsigned-integer texture.
    #[cfg_attr(incular_d3d11, expect(dead_code, reason = "only soft clips bind it"))]
    UintTexture,
    /// A filtering sampler.
    Sampler,
    /// A uniform buffer.
    Uniform,
    /// A uniform buffer of at least this many bytes. Bind groups are checked
    /// against that, so WGPU does not check and allocate for every draw.
    SizedUniform(u64),
    /// The clip state, a uniform buffer bound with a dynamic offset.
    #[cfg_attr(incular_d3d11, expect(dead_code, reason = "only soft clips bind it"))]
    ClipState,
    /// An effect pass's parameters, a uniform buffer bound with a dynamic
    /// offset into a ring.
    EffectParams,
    /// The vertex stage's motion slot table, a uniform buffer.
    #[cfg_attr(incular_d3d11, expect(dead_code, reason = "only soft clips bind it"))]
    SlotTable,
    /// Non-filtering vertex reads for additional draw matrices.
    #[cfg_attr(
        incular_d3d11,
        expect(dead_code, reason = "D3D11 uses the larger constant buffer")
    )]
    SlotPage,
}

impl BindingKind {
    /// Whether the vertex stage binds it; every other binding is visible to
    /// the fragment stage only. Metal numbers each stage's slots separately.
    pub(crate) const fn vertex_visible(self) -> bool {
        matches!(self, Self::SlotTable | Self::SlotPage)
    }
}

/// A layout's bindings, in increasing binding order.
pub(crate) type Layout = &'static [(u32, BindingKind)];

/// Which shared bind-group layout the pipeline binds at `@group(0)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResourceSet {
    None,
    GlyphAtlas,
    Images,
    /// The planes of a YUV frame, a paint's color filter, and the
    /// conversions to RGB.
    YuvImages,
    Gradients,
    Composite,
    BlurUniforms,
    ColorMatrixUniforms,
    DestinationBlend,
    /// The source level of a raw image mip pass.
    #[cfg_attr(
        incular_d3d11,
        expect(dead_code, reason = "only wgpu builds image mips")
    )]
    RawImageMip,
}

use BindingKind::*;

const SAMPLED: Layout = &[(0, FloatTexture), (1, Sampler)];

impl ResourceSet {
    /// The group-0 bindings, or `None` when the pipeline binds no group 0.
    pub(crate) const fn layout(self) -> Option<Layout> {
        Some(match self {
            Self::None => return None,
            Self::GlyphAtlas | Self::Images | Self::Gradients | Self::Composite => SAMPLED,
            Self::YuvImages => &[
                (0, FloatTexture),
                (1, Sampler),
                (2, SizedUniform(112)),
                (3, FloatTexture),
                (4, FloatTexture),
                (5, SizedUniform(576)),
            ],
            Self::BlurUniforms => &[(0, FloatTexture), (1, Sampler), (2, EffectParams)],
            Self::ColorMatrixUniforms => &[(0, FloatTexture), (1, Sampler), (2, Uniform)],
            Self::DestinationBlend => &[(0, FloatTexture), (1, FloatTexture), (2, Sampler)],
            Self::RawImageMip => &[(0, UnfilterableTexture)],
        })
    }
}

/// Group 1 of pipelines that apply rounded soft clips: the clip coverage
/// mask, the clip state and the slot table.
#[cfg(not(incular_d3d11))]
pub(crate) const SOFT_CLIP: Layout = &[
    (0, UintTexture),
    (1, ClipState),
    (12, SlotPage),
    (SLOT_TABLE_BINDING, SlotTable),
];

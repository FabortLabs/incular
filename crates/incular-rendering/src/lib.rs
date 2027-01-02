//! Renderer-neutral scene, canvas, display-list, and compositor primitives.

mod atlas;
mod backdrop;
mod canvas_clip_bounds;
mod color_space;
mod composition_callbacks;
mod compositor;
mod debug_paint;
mod display_list;
mod effects;
mod external_texture;
mod geometry;
mod glyphs;
mod gradients;
mod image_filter_config;
mod image_filter_stage;
#[doc(hidden)]
pub use image_filter_stage::{create_image_filter_stage, update_image_filter_stage};
mod paint;
mod painting_context;
mod paths;
mod picture_capture;
mod rsuperellipse;
mod selection;
mod slots;
mod vertices;
mod viewport_constraints;
pub use vertices::{VertexMode, Vertices, VerticesError};

pub use atlas::{AtlasSprite, RSTransform, RawAtlasError};
pub use backdrop::{
    BackdropCaptures, BackdropEffect, BackdropSample, backdrop_filter_is_active,
    backdrop_image_filter_executable, backdrop_matrix_sampling,
};
pub use color_space::{premultiplied_working_rgba, working_rgba};
pub use composition_callbacks::{
    CompositionCallbackAlreadyRemoved, CompositionCallbackSubscription,
    FlutterCompositionCallbackRemover,
};
pub use compositor::ProjectivePieces;
pub use compositor::{
    Annotation, AnnotationEntry, AnnotationSearchOptions, CompositorDiagnostics,
    FlattenedAnnotation, FlattenedPicture, FollowerLayer, LayerAnchor, LayerClipGeometry,
    LayerDebugCreator, LayerId, LayerImageScene, LayerKind, LayerLink, LayerTree, PREFETCH_MARGIN,
    PublisherIdentity, flutter_layer_opacity, normalize_opacity, opacity_is_transparent,
    resolve_follower_target, resolve_linked_follower_world_transform,
};
pub use debug_paint::{DEBUG_SLIVER_GUIDE_COLOR, debug_paint_padding, debug_paint_sliver_guides};
pub use display_list::{
    BackdropKey, BlurSampleBounds, Canvas, CanvasImagePaint, CanvasLayerPaint, ClipCoverage,
    ClipIsolation, ClipOp, DisplayList, ImageSampling, PaintCommand, PathCoverageBlend,
    PictureCacheHints, PictureRef, PointMode, PrefetchPicture, SceneRevision, SurfacePartitionId,
    UnbalancedCanvas, expand_pictures,
};
pub use effects::{
    BlendMode, BlurProfile, ColorFilter, ColorFilterStage, ColorMatrix, DropShadowEffect, Effect,
    EffectChain, GaussianBlur, ImageFilter, ImageFilterTarget, Morphology, MorphologyOp,
    UnsupportedImageFilter, blend_premultiplied, blur_bounds, blur_margin, drop_shadow_bounds,
    gaussian_kernel_weights, linear_to_srgb, normalize_sigma, premultiplied_shadow_sample,
    srgb_to_linear,
};
pub use external_texture::{ExternalTexture, ExternalTextureBackend, ExternalTextureFrame};
pub use geometry::{CornerRadii, RRect, RSuperellipse};
pub use glyphs::{GlyphPosition, GlyphRun};
pub use gradients::{
    Brush, FilterQuality, GradientId, GradientStop, GradientStops, GradientStopsError,
    LinearGradient, RadialGradient, Shader, SweepGradient, TileMode, linear_gradient_t,
    radial_gradient_t, sample_gradient_stops, sweep_gradient_t, two_point_conical_gradient_t,
};
pub use image_filter_config::{ImageFilterConfig, ImageFilterContext, SampledBlur};
pub use paint::{
    Border, Decoration, FillRule, LineCap, LineJoin, Paint, PaintStyle, Shadow, Stroke,
};
pub use painting_context::{InvalidPaintingContainer, PaintingContext};
pub use picture_capture::PictureCaptureError;
mod path_boolean;
pub use path_boolean::{PathBooleanError, PathOperation};
mod path_data;
pub use path_data::{PathDataError, SvgNumbers};
mod path_strokes;
pub use paths::{
    ArcToPointOptions, EllipticalRRectClip, Path, PathBuilder, PathId, PathMetric, PathMetrics,
    PathTangent,
};
pub use rsuperellipse::rounded_superellipse_contains;
pub use selection::{SelectionResult, SelectionUtils};
pub use slots::{
    SlotAnimation, SlotCurve, SlotEntry, SlotKind, SlotRevision, SlotTable, SlotTiming,
};
pub use viewport_constraints::{ViewportConstraintError, debug_check_has_bounded_axis};

// Double-precision geometry utilities; retained rendering still uses affine transforms.
pub use incular_core::{
    CylindricalOrientation, Matrix4, Point64, Rect64, TransformProperty, debug_describe_transform,
};

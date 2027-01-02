//! Draws commands into pixels on the CPU, for what a PDF cannot express.
//!
//! This is the slow and exact path for a part of a page, not a renderer for
//! windows: every effect gets a layer as large as the part.

use crate::{
    color::{filter_color, map_premultiplied, sample},
    geometry::{
        border_path, excluding, oval_path, raster_path, raster_transform, rect_path, rrect_brush,
        rrect_path,
    },
    scope::{Commands, end_of, expand, inside},
};
use incular_core::{Color, Matrix4, Offset, Point64, Rect, Size, Transform, time::Instant};
use incular_image::ImageHandle;
use incular_rendering::{
    BlendMode, Brush, ColorFilter, FillRule, GaussianBlur, ImageFilter, ImageSampling, LineCap,
    LineJoin, MorphologyOp, PaintCommand, Path, PathCoverageBlend, SlotKind, SlotTable, Stroke,
    TileMode, Vertices, blend_premultiplied, gaussian_kernel_weights, premultiplied_shadow_sample,
    premultiplied_working_rgba,
};
use incular_text::glyph_outline;
use std::{borrow::Cow, rc::Rc};
use tiny_skia::{FilterQuality, Mask, Paint, Pattern, Pixmap, PixmapPaint, Shader, SpreadMode};

type Clip = Option<Rc<Mask>>;

/// The moving and fading layers of a scene, held at one instant.
#[derive(Clone, Copy)]
pub(crate) struct Slots<'a> {
    pub table: Option<&'a SlotTable>,
    pub now: Instant,
}

impl Slots<'_> {
    pub(crate) fn placement(&self, slot: u32) -> Transform {
        self.table.map_or(Transform::IDENTITY, |table| {
            table.placement(slot, table.entry_at(slot, self.now))
        })
    }

    fn opacity(&self, slot: u32) -> f32 {
        self.table
            .map_or(1., |table| table.entry_at(slot, self.now).opacity)
    }

    /// What `slot` fades its group to, inside `outer`.
    pub(crate) fn fade(&self, slot: u32, outer: u32) -> f32 {
        let outer = self.opacity(outer);
        if outer > 0. {
            self.opacity(slot) / outer
        } else {
            0.
        }
    }
}

/// Commands of a picture, over those of the one before.
pub(crate) struct Drawing<'a> {
    pub commands: Cow<'a, Commands<'a>>,
    /// Leads from their coordinates to the pixels.
    pub transform: Transform,
    /// What can be seen of them, in pixels. `None` for all.
    pub seen: Option<Rect>,
    /// How far a filter of what is below them reaches, in pixels.
    pub reach: Option<Rect>,
    pub slots: Slots<'a>,
}

/// Draws `drawings` into `size` pixels, over `paper` or over nothing.
pub(crate) fn draw(drawings: &[Drawing], size: (u32, u32), paper: Option<Color>) -> Option<Pixmap> {
    let mut pixels = Pixmap::new(size.0, size.1)?;
    if let Some(Color {
        red,
        green,
        blue,
        alpha,
    }) = paper
    {
        pixels.fill(tiny_skia::Color::from_rgba8(red, green, blue, alpha));
    }
    for drawing in drawings {
        let mut artist = Artist {
            slots: drawing.slots,
            reach: drawing.reach,
            image_filter: None,
            image_opacity: 1.,
            clears_mark: false,
        };
        let clip = within(&pixels, &None, drawing.seen);
        artist.run(&mut pixels, &drawing.commands, drawing.transform, &clip);
    }
    if let Some(paper) = paper {
        // Where a command erased, the paper shows again.
        let all = rect_path(extent(&pixels));
        let paper = Brush::Solid(paper);
        let below = BlendMode::DstOver;
        let identity = Transform::IDENTITY;
        fill(
            &mut pixels,
            &all,
            identity,
            &paper,
            FillRule::NonZero,
            below,
            &None,
        );
    }
    Some(pixels)
}

struct Artist<'a> {
    slots: Slots<'a>,
    reach: Option<Rect>,
    image_filter: Option<ColorFilter>,
    image_opacity: f32,
    /// Glyphs that erase are drawn instead, to find where their shadow falls.
    clears_mark: bool,
}

const fn skia_blend(mode: BlendMode) -> tiny_skia::BlendMode {
    use tiny_skia::BlendMode as S;
    match mode {
        BlendMode::SrcOver => S::SourceOver,
        BlendMode::Src => S::Source,
        BlendMode::DstOver => S::DestinationOver,
        BlendMode::SrcIn => S::SourceIn,
        BlendMode::DstIn => S::DestinationIn,
        BlendMode::SrcOut => S::SourceOut,
        BlendMode::DstOut => S::DestinationOut,
        BlendMode::SrcAtop => S::SourceAtop,
        BlendMode::DstAtop => S::DestinationAtop,
        BlendMode::Xor => S::Xor,
        BlendMode::Plus => S::Plus,
        BlendMode::Multiply => S::Multiply,
        BlendMode::Screen => S::Screen,
        BlendMode::Overlay => S::Overlay,
        BlendMode::Darken => S::Darken,
        BlendMode::Lighten => S::Lighten,
        BlendMode::ColorDodge => S::ColorDodge,
        BlendMode::ColorBurn => S::ColorBurn,
        BlendMode::HardLight => S::HardLight,
        BlendMode::SoftLight => S::SoftLight,
        BlendMode::Difference => S::Difference,
        BlendMode::Exclusion => S::Exclusion,
        BlendMode::Modulate => S::Modulate,
        BlendMode::Hue => S::Hue,
        BlendMode::Saturation => S::Saturation,
        BlendMode::Color => S::Color,
        BlendMode::Luminosity => S::Luminosity,
        BlendMode::Clear => S::Clear,
        BlendMode::Dst => S::Destination,
    }
}

const fn coverage_blend(blend: PathCoverageBlend) -> BlendMode {
    match blend {
        PathCoverageBlend::SourceOver => BlendMode::SrcOver,
        PathCoverageBlend::DestinationOut => BlendMode::DstOut,
        PathCoverageBlend::DestinationIn => BlendMode::DstIn,
        PathCoverageBlend::Clear => BlendMode::Clear,
        PathCoverageBlend::DestinationOver => BlendMode::DstOver,
        PathCoverageBlend::Source => BlendMode::Src,
        PathCoverageBlend::SourceIn => BlendMode::SrcIn,
        PathCoverageBlend::SourceAtop => BlendMode::SrcAtop,
        PathCoverageBlend::DestinationAtop => BlendMode::DstAtop,
        PathCoverageBlend::Xor => BlendMode::Xor,
        PathCoverageBlend::SourceOut => BlendMode::SrcOut,
        PathCoverageBlend::Plus => BlendMode::Plus,
        PathCoverageBlend::Screen => BlendMode::Screen,
        PathCoverageBlend::Modulate => BlendMode::Modulate,
    }
}

fn skia_rule(rule: FillRule) -> tiny_skia::FillRule {
    match rule {
        FillRule::NonZero => tiny_skia::FillRule::Winding,
        FillRule::EvenOdd => tiny_skia::FillRule::EvenOdd,
    }
}

fn skia_stroke(stroke: Stroke) -> tiny_skia::Stroke {
    tiny_skia::Stroke {
        width: stroke.width,
        miter_limit: stroke.miter_limit,
        line_cap: match stroke.cap {
            LineCap::Butt => tiny_skia::LineCap::Butt,
            LineCap::Round => tiny_skia::LineCap::Round,
            LineCap::Square => tiny_skia::LineCap::Square,
        },
        line_join: match stroke.join {
            LineJoin::Miter => tiny_skia::LineJoin::Miter,
            LineJoin::Round => tiny_skia::LineJoin::Round,
            LineJoin::Bevel => tiny_skia::LineJoin::Bevel,
        },
        dash: None,
    }
}

const fn skia_quality(sampling: ImageSampling) -> FilterQuality {
    match sampling {
        ImageSampling::Nearest => FilterQuality::Nearest,
        ImageSampling::MatrixCubic => FilterQuality::Bicubic,
        _ => FilterQuality::Bilinear,
    }
}

/// Fills `pixels` with a brush whose coordinates `transform` leads from.
/// `corner` is where in the target the pixels start.
fn shade(pixels: &mut Pixmap, brush: &Brush, transform: Transform, corner: (f32, f32)) {
    let Some(inverse) = transform.inverse() else {
        return;
    };
    let width = pixels.width() as usize;
    for (index, pixel) in pixels
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let at = Offset::new(
            corner.0 + (index % width) as f32 + 0.5,
            corner.1 + (index / width) as f32 + 0.5,
        );
        if let Some([r, g, b, a]) = sample(brush, inverse.transform_point(at)) {
            *pixel = [r * a, g * a, b * a, a].map(|v| (v.clamp(0., 1.) * 255.).round() as u8);
        }
    }
}

/// A decoded image as premultiplied pixels, with a color filter and opacity.
fn image_pixels(image: &ImageHandle, filter: Option<ColorFilter>, opacity: f32) -> Option<Pixmap> {
    let decoded = image.decoded();
    let mut pixels = Pixmap::new(decoded.width(), decoded.height())?;
    let source = decoded.pixels().as_chunks::<4>().0;
    for (pixel, source) in pixels
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(source)
    {
        let mut color = source.map(|channel| f32::from(channel) / 255.);
        color[3] *= opacity;
        if let Some(filter) = filter {
            color = filter.apply(color);
        }
        let [r, g, b, a] = color.map(|channel| channel.clamp(0., 1.));
        *pixel = [r * a, g * a, b * a, a].map(|channel| (channel * 255.).round() as u8);
    }
    Some(pixels)
}

/// `clip` narrowed to a box of pixels.
fn within(target: &Pixmap, clip: &Clip, seen: Option<Rect>) -> Clip {
    seen.map_or_else(
        || clip.clone(),
        |seen| {
            let path = rect_path(seen);
            narrow(target, clip, &path, FillRule::NonZero, Transform::IDENTITY)
        },
    )
}

impl Artist<'_> {
    fn run(&mut self, target: &mut Pixmap, commands: &Commands, root: Transform, outer: &Clip) {
        use PaintCommand as C;
        let mut transforms = vec![root];
        let mut clips = vec![outer.clone()];
        let mut slots = vec![0_u32];
        let mut fade = None;
        let mut index = 0;
        while let Some(&command) = commands.get(index) {
            let start = index;
            index += 1;
            let transform = *transforms.last().unwrap_or(&root);
            let clip = clips.last().cloned().flatten();
            match command {
                C::PushSurfacePartition { .. } | C::PopSurfacePartition => {}
                C::Picture { picture } => {
                    self.run(target, &expand(picture.display_list()), transform, &clip);
                }
                C::PushTransform { transform: local } => transforms.push(transform.then(*local)),
                C::PopTransform => {
                    transforms.pop();
                }
                C::PushSlot { slot, kind } => {
                    let outer = *slots.last().unwrap_or(&0);
                    match kind {
                        SlotKind::Translation => {
                            let moved = self
                                .slots
                                .placement(outer)
                                .inverse_translation()
                                .then(self.slots.placement(*slot));
                            transforms.push(transform.then(moved));
                        }
                        SlotKind::Opacity => {
                            transforms.push(transform);
                            fade = Some(self.slots.fade(*slot, outer));
                        }
                    }
                    slots.push(*slot);
                }
                C::PopSlot => {
                    transforms.pop();
                    slots.pop();
                }
                C::PushClip { rect } => {
                    clips.push(narrow(
                        target,
                        &clip,
                        &rect_path(*rect),
                        FillRule::NonZero,
                        transform,
                    ));
                }
                C::PushClipRectDifference { rect, .. } => {
                    // The whole target, in the coordinates of the hole.
                    let all = transform
                        .inverse()
                        .map_or(*rect, |inverse| inverse.transform_rect_bbox(extent(target)));
                    let path = excluding(all, *rect);
                    clips.push(narrow(target, &clip, &path, FillRule::EvenOdd, transform));
                }
                C::PushClipRRect { rrect, .. } => {
                    let path = rrect_path(*rrect);
                    clips.push(narrow(target, &clip, &path, FillRule::NonZero, transform));
                }
                C::PushClipOval {
                    rect,
                    clip_transform,
                    ..
                } => {
                    let placed = clip_transform
                        .as_deref()
                        .map_or(transform, |clip| transform.then(*clip));
                    let path = oval_path(*rect);
                    clips.push(narrow(target, &clip, &path, FillRule::NonZero, placed));
                }
                C::PushClipPath {
                    path, fill_rule, ..
                } => clips.push(narrow(target, &clip, path, *fill_rule, transform)),
                C::PopClip => {
                    clips.pop();
                }
                C::PopOpacity | C::PopEffect => {}
                C::PushOpacity { .. }
                | C::PushCanvasLayer { .. }
                | C::PushCanvasFilterLayer { .. }
                | C::PushBlur { .. }
                | C::PushMorphology { .. }
                | C::PushViewportStretch { .. }
                | C::PushDropShadow { .. }
                | C::PushColorFilter { .. }
                | C::PushImageColorFilter { .. }
                | C::PushImageOpacity { .. }
                | C::PushBlend { .. }
                | C::PushShaderMask { .. }
                | C::PushBackdropFilter { .. }
                | C::PushMatrixFilter { .. }
                | C::PushProjectiveTransform { .. } => {
                    let end = end_of(commands, start);
                    index = end + 1;
                    let content = inside(commands, start, end);
                    self.group(target, command, content, transform, &clip, fade.take());
                }
                _ => self.leaf(target, command, transform, &clip),
            }
        }
    }

    /// Runs `content` on a layer of its own.
    fn layer(&mut self, target: &Pixmap, content: &Commands, transform: Transform) -> Pixmap {
        let mut layer = Pixmap::new(target.width(), target.height())
            .expect("a layer is as large as its target");
        self.run(&mut layer, content, transform, &None);
        layer
    }

    fn group(
        &mut self,
        target: &mut Pixmap,
        command: &PaintCommand,
        content: &Commands,
        transform: Transform,
        clip: &Clip,
        fade: Option<f32>,
    ) {
        use PaintCommand as C;
        let over = BlendMode::SrcOver;
        match command {
            C::PushOpacity { alpha, .. } => {
                let layer = self.layer(target, content, transform);
                compose(target, &layer, fade.unwrap_or(*alpha), over, clip);
            }
            C::PushCanvasFilterLayer { .. } => {
                unreachable!("PDF validates unsupported image-filter layers before drawing")
            }
            C::PushCanvasLayer { bounds, paint } => {
                let clip = &bounds.map_or_else(
                    || clip.clone(),
                    |rect| narrow(target, clip, &rect_path(rect), FillRule::NonZero, transform),
                );
                let mut layer = self.layer(target, content, transform);
                if let Some(filter) = paint.color_filter {
                    map_premultiplied(layer.data_mut(), |[r, g, b, a]| {
                        filter.apply([r, g, b, a * paint.opacity])
                    });
                    compose(target, &layer, 1., paint.blend_mode, clip);
                } else {
                    compose(target, &layer, paint.opacity, paint.blend_mode, clip);
                }
            }
            C::PushBlur {
                blur,
                tile_mode,
                sample_bounds,
                placement,
                bounds,
                ..
            } => {
                let layer = self.layer(target, content, transform);
                let sigma = placement
                    .as_deref()
                    .map_or(transform, |placement| transform.then(*placement));
                let sigma = placed_sigma(*blur, sigma);
                let (area, tile_mode) = match (sample_bounds, tile_mode) {
                    (Some(sample), _) => (
                        transform
                            .then(*sample.stage)
                            .transform_rect_bbox(sample.rect),
                        TileMode::Clamp,
                    ),
                    (None, TileMode::Decal) => (extent(target), TileMode::Decal),
                    (None, mode) => (transform.transform_rect_bbox(*bounds), *mode),
                };
                let blurred = blurred(&layer, sigma, area, tile_mode);
                compose(target, &blurred, 1., over, clip);
            }
            C::PushMorphology {
                filter,
                stage,
                projection,
                ..
            } => {
                let placed = projection
                    .as_deref()
                    .map_or(transform, |projection| transform.then(*projection));
                let layer = self.layer(target, content, placed);
                let radii = filter.mapped_radii(placed.then(**stage));
                compose(target, &morphed(&layer, filter.op, radii), 1., over, clip);
            }
            // A stretch is a passing answer to a drag, not part of a page.
            C::PushViewportStretch { projection, .. } => {
                self.run(target, content, transform.then(**projection), clip);
            }
            C::PushDropShadow { shadow, .. } => {
                let marks = std::mem::replace(&mut self.clears_mark, shadow.glyph_clear_mask);
                let source = self.layer(target, content, transform);
                self.clears_mark = marks;
                let sigma = placed_sigma(shadow.blur(), transform);
                let mut cast = blurred(&source, sigma, extent(target), TileMode::Decal);
                for pixel in cast.data_mut().as_chunks_mut::<4>().0 {
                    let color =
                        premultiplied_shadow_sample(shadow.color, f32::from(pixel[3]) / 255.);
                    *pixel = color.map(|channel| (channel * 255.).round() as u8);
                }
                let offset = transform.transform_vector(shadow.offset);
                let mask = clip.as_deref();
                target.draw_pixmap(
                    0,
                    0,
                    cast.as_ref(),
                    &PixmapPaint {
                        quality: FilterQuality::Bilinear,
                        ..PixmapPaint::default()
                    },
                    tiny_skia::Transform::from_translate(offset.x, offset.y),
                    mask,
                );
                if !shadow.shadow_only {
                    self.run(target, content, transform, clip);
                }
            }
            C::PushColorFilter { filter, .. } => {
                let mut layer = self.layer(target, content, transform);
                map_premultiplied(layer.data_mut(), |color| filter.apply(color));
                compose(target, &layer, 1., over, clip);
            }
            C::PushImageColorFilter { filter } => {
                let outer = self.image_filter;
                self.image_filter = Some(outer.map_or(**filter, |outer| filter.then(outer)));
                self.run(target, content, transform, clip);
                self.image_filter = outer;
            }
            C::PushImageOpacity { alpha } => {
                let outer = self.image_opacity;
                self.image_opacity *= alpha.clamp(0., 1.);
                self.run(target, content, transform, clip);
                self.image_opacity = outer;
            }
            C::PushBlend { mode, .. } => {
                let layer = self.layer(target, content, transform);
                compose(target, &layer, 1., *mode, clip);
            }
            C::PushShaderMask {
                shader,
                blend_mode,
                mask_size,
                mask_transform,
                ..
            } => {
                let mut layer = self.layer(target, content, transform);
                let mask = rect_path(Rect::from_origin_size(Offset::ZERO, *mask_size));
                let placed = transform.then(**mask_transform);
                fill(
                    &mut layer,
                    &mask,
                    placed,
                    shader,
                    FillRule::NonZero,
                    *blend_mode,
                    &None,
                );
                compose(target, &layer, 1., over, clip);
            }
            C::PushBackdropFilter {
                effect,
                blend_mode,
                enabled,
                stage,
                ..
            } => {
                if effect.is_active(*enabled) {
                    let placed = stage
                        .as_deref()
                        .map_or(transform, |stage| transform.then(*stage));
                    let filter = effect.image_filter.as_deref().cloned().unwrap_or_else(|| {
                        match effect.matrix {
                            Some(matrix) => ImageFilter::matrix(matrix),
                            None => effect.blur.into(),
                        }
                    });
                    let backdrop = filtered(target.clone(), &filter, placed);
                    // It takes the place of what it was made from.
                    let mode = if *blend_mode == over {
                        BlendMode::Src
                    } else {
                        *blend_mode
                    };
                    let clip = within(target, clip, self.reach);
                    compose(target, &backdrop, 1., mode, &clip);
                }
                self.run(target, content, transform, clip);
            }
            C::PushMatrixFilter { matrix, stage, .. } => {
                if let Some(back) = stage.inverse() {
                    let placed = transform.then(**stage).then(**matrix).then(back);
                    let layer = self.layer(target, content, placed);
                    compose(target, &layer, 1., over, clip);
                }
            }
            C::PushProjectiveTransform { matrix, .. } => {
                if let Some(affine) = matrix.affine_xy_plane() {
                    self.run(target, content, transform.then(affine), clip);
                } else {
                    let layer = self.layer(target, content, transform);
                    let projected = projected(&layer, **matrix, transform);
                    compose(target, &projected, 1., over, clip);
                }
            }
            _ => {}
        }
    }

    fn leaf(
        &mut self,
        target: &mut Pixmap,
        command: &PaintCommand,
        transform: Transform,
        clip: &Clip,
    ) {
        use PaintCommand as C;
        let over = BlendMode::SrcOver;
        let non_zero = FillRule::NonZero;
        match command {
            C::Rect { rect, color }
            | C::CanvasRect { rect, color }
            | C::HardEdgeRect { rect, color }
            | C::ClipBacking {
                bounds: rect,
                color,
            } => {
                let brush = Brush::Solid(*color);
                fill(
                    target,
                    &rect_path(*rect),
                    transform,
                    &brush,
                    non_zero,
                    over,
                    clip,
                );
            }
            C::CanvasColor { color, blend_mode } => {
                let all = rect_path(extent(target));
                let brush = Brush::Solid(*color);
                fill(
                    target,
                    &all,
                    Transform::IDENTITY,
                    &brush,
                    non_zero,
                    *blend_mode,
                    clip,
                );
            }
            C::CanvasShader {
                brush,
                filter,
                blend_mode,
            } => {
                let Some(mut pixels) = Pixmap::new(target.width(), target.height()) else {
                    return;
                };
                shade(&mut pixels, brush, transform, (0., 0.));
                if let Some(filter) = filter {
                    map_premultiplied(pixels.data_mut(), |color| filter.apply(color));
                }
                compose(target, &pixels, 1., *blend_mode, clip);
            }
            C::RRect { rrect, brush } => {
                let brush = rrect_brush(brush, *rrect);
                fill(
                    target,
                    &rrect_path(*rrect),
                    transform,
                    &brush,
                    non_zero,
                    over,
                    clip,
                );
            }
            C::Border { rrect, border } => {
                let path = border_path(*rrect, border.width);
                let brush = Brush::Solid(border.color);
                fill(
                    target,
                    &path,
                    transform,
                    &brush,
                    FillRule::EvenOdd,
                    over,
                    clip,
                );
            }
            C::FillPath {
                path,
                brush,
                fill_rule,
            }
            | C::HardEdgePath {
                path,
                brush,
                fill_rule,
                stroke: None,
            } => fill(target, path, transform, brush, *fill_rule, over, clip),
            C::StrokePath {
                path,
                brush,
                stroke,
            }
            | C::HardEdgePath {
                path,
                brush,
                stroke: Some(stroke),
                ..
            } => draw_stroke(target, path, transform, brush, *stroke, over, clip),
            C::FilteredPath {
                path,
                brush,
                filter,
                fill_rule,
                stroke,
                blend,
                ..
            } => {
                let mode = coverage_blend(*blend);
                if let Brush::Solid(color) = brush {
                    let brush = Brush::Solid(filter_color(**filter, *color));
                    match stroke {
                        Some(stroke) => {
                            draw_stroke(target, path, transform, &brush, *stroke, mode, clip);
                        }
                        None => fill(target, path, transform, &brush, *fill_rule, mode, clip),
                    }
                    return;
                }
                let Some(mut layer) = Pixmap::new(target.width(), target.height()) else {
                    return;
                };
                match stroke {
                    Some(stroke) => {
                        draw_stroke(&mut layer, path, transform, brush, *stroke, over, &None);
                    }
                    None => fill(&mut layer, path, transform, brush, *fill_rule, over, &None),
                }
                map_premultiplied(layer.data_mut(), |color| filter.apply(color));
                compose(target, &layer, 1., mode, clip);
            }
            C::Image {
                image,
                source,
                destination,
                sampling,
                opacity,
                ..
            } => {
                let opacity = opacity * self.image_opacity;
                if let Some(pixels) = image_pixels(image, self.image_filter, opacity) {
                    let quality = skia_quality(*sampling);
                    draw_image(
                        target,
                        &pixels,
                        *source,
                        *destination,
                        quality,
                        transform,
                        clip,
                    );
                }
            }
            C::TintedAtlasSprite {
                image,
                source,
                destination,
                sampling,
                opacity,
                color,
                mode,
            } => {
                if let Some(mut pixels) = image_pixels(image, None, 1.) {
                    tint(&mut pixels, *color, *mode, *opacity);
                    let quality = skia_quality(*sampling);
                    draw_image(
                        target,
                        &pixels,
                        *source,
                        *destination,
                        quality,
                        transform,
                        clip,
                    );
                }
            }
            C::LayerImage { image, destination } => {
                let placed = transform.then(fit(image.logical_size(), *destination));
                let table = self.slots.table.take();
                self.run(target, &expand(image.display_list()), placed, clip);
                self.slots.table = table;
            }
            C::GlyphRun { run, color } => {
                if let Some(path) = glyph_outline(run, 0..run.glyphs.len()) {
                    let brush = Brush::Solid(*color);
                    fill(target, &path, transform, &brush, non_zero, over, clip);
                }
            }
            C::ClearGlyphRun { run } => {
                if let Some(path) = glyph_outline(run, 0..run.glyphs.len()) {
                    let mode = if self.clears_mark {
                        BlendMode::SrcOver
                    } else {
                        BlendMode::DstOut
                    };
                    let brush = Brush::Solid(Color::BLACK);
                    fill(target, &path, transform, &brush, non_zero, mode, clip);
                }
            }
            C::SolidVertices { vertices, color } => {
                let color = premultiplied_working_rgba(*color);
                mesh(target, vertices, transform, clip, |_, _| color);
            }
            C::ColoredVertices { vertices, opacity } => {
                let opacity = f32::from(*opacity) / 255.;
                mesh(target, vertices, transform, clip, |_, color| {
                    color.map(|channel| channel * opacity)
                });
            }
            C::GradientVertices {
                vertices,
                shader,
                color_blend,
                opacity,
            } => {
                let opacity = f32::from(*opacity) / 255.;
                mesh(target, vertices, transform, clip, |texture, color| {
                    let [r, g, b, a] = sample(shader, texture).unwrap_or_default();
                    let shader = [r * a, g * a, b * a, a];
                    let mixed = if vertices.colors().is_some() {
                        blend_premultiplied(*color_blend, shader, color)
                    } else {
                        shader
                    };
                    mixed.map(|channel| channel * opacity)
                });
            }
            // Frames that live on the GPU cannot be read here.
            _ => {}
        }
    }
}

/// Mixes an atlas sprite's pixels with its color.
fn tint(pixels: &mut Pixmap, color: Color, mode: BlendMode, opacity: f32) {
    let destination = premultiplied_working_rgba(color);
    for pixel in pixels.data_mut().as_chunks_mut::<4>().0 {
        let source = pixel.map(|channel| f32::from(channel) / 255.);
        *pixel = blend_premultiplied(mode, source, destination)
            .map(|channel| (channel * opacity * 255.).round() as u8);
    }
}

/// Places something of `size` in `destination`.
pub(crate) fn fit(size: Size, destination: Rect) -> Transform {
    Transform::translation(destination.origin).then(Transform::scale_non_uniform(
        destination.size.width / size.width.max(f32::MIN_POSITIVE),
        destination.size.height / size.height.max(f32::MIN_POSITIVE),
    ))
}

fn extent(target: &Pixmap) -> Rect {
    Rect::from_origin_size(
        Offset::ZERO,
        Size::new(target.width() as f32, target.height() as f32),
    )
}

fn narrow(target: &Pixmap, clip: &Clip, path: &Path, rule: FillRule, transform: Transform) -> Clip {
    let empty = || Mask::new(target.width(), target.height());
    let Some(path) = raster_path(path, transform) else {
        // Nothing lies inside an empty shape.
        return empty().map(Rc::new);
    };
    let identity = tiny_skia::Transform::identity();
    let mask = match clip {
        Some(clip) => {
            let mut mask = Mask::clone(clip);
            mask.intersect_path(&path, skia_rule(rule), true, identity);
            Some(mask)
        }
        None => empty().map(|mut mask| {
            mask.fill_path(&path, skia_rule(rule), true, identity);
            mask
        }),
    };
    mask.map(Rc::new)
}

fn compose(target: &mut Pixmap, layer: &Pixmap, opacity: f32, mode: BlendMode, clip: &Clip) {
    target.draw_pixmap(
        0,
        0,
        layer.as_ref(),
        &PixmapPaint {
            opacity: opacity.clamp(0., 1.),
            blend_mode: skia_blend(mode),
            quality: FilterQuality::Nearest,
        },
        tiny_skia::Transform::identity(),
        clip.as_deref(),
    );
}

fn fill(
    target: &mut Pixmap,
    path: &Path,
    transform: Transform,
    brush: &Brush,
    rule: FillRule,
    mode: BlendMode,
    clip: &Clip,
) {
    if let Some(path) = raster_path(path, transform) {
        fill_placed(target, &path, transform, brush, rule, mode, clip);
    }
}

/// Fills a path that is in the target's pixels already. `transform` is that
/// of the brush.
fn fill_placed(
    target: &mut Pixmap,
    path: &tiny_skia::Path,
    transform: Transform,
    brush: &Brush,
    rule: FillRule,
    mode: BlendMode,
    clip: &Clip,
) {
    let mut paint = Paint {
        blend_mode: skia_blend(mode),
        ..Paint::default()
    };
    let shaded;
    if let Brush::Solid(color) = brush {
        paint.set_color_rgba8(color.red, color.green, color.blue, color.alpha);
    } else {
        let bounds = path.bounds();
        let left = bounds.left().floor().max(0.);
        let top = bounds.top().floor().max(0.);
        let width = bounds.right().ceil().min(target.width() as f32) - left;
        let height = bounds.bottom().ceil().min(target.height() as f32) - top;
        let Some(mut pixels) = Pixmap::new(width.max(0.) as u32, height.max(0.) as u32) else {
            return;
        };
        shade(&mut pixels, brush, transform, (left, top));
        shaded = pixels;
        paint.shader = Pattern::new(
            shaded.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Nearest,
            1.,
            tiny_skia::Transform::from_translate(left, top),
        );
    }
    target.fill_path(
        path,
        &paint,
        skia_rule(rule),
        tiny_skia::Transform::identity(),
        clip.as_deref(),
    );
}

fn draw_stroke(
    target: &mut Pixmap,
    path: &Path,
    transform: Transform,
    brush: &Brush,
    stroke: Stroke,
    mode: BlendMode,
    clip: &Clip,
) {
    let outline = raster_path(path, Transform::IDENTITY)
        .and_then(|path| path.stroke(&skia_stroke(stroke), transform.magnification_bound()))
        .and_then(|outline| outline.transform(raster_transform(transform)));
    if let Some(outline) = outline {
        fill_placed(
            target,
            &outline,
            transform,
            brush,
            FillRule::NonZero,
            mode,
            clip,
        );
    }
}

fn draw_image(
    target: &mut Pixmap,
    pixels: &Pixmap,
    source: Rect,
    destination: Rect,
    quality: FilterQuality,
    transform: Transform,
    clip: &Clip,
) {
    let placed =
        fit(source.size, destination).then(Transform::translation(Offset::ZERO - source.origin));
    let Some(path) = raster_path(&rect_path(destination), Transform::IDENTITY) else {
        return;
    };
    let shader: Shader = Pattern::new(
        pixels.as_ref(),
        SpreadMode::Pad,
        quality,
        1.,
        raster_transform(placed),
    );
    target.fill_path(
        &path,
        &Paint {
            shader,
            ..Paint::default()
        },
        tiny_skia::FillRule::Winding,
        raster_transform(transform),
        clip.as_deref(),
    );
}

/// The deviation along each of the target's axes of a blur in coordinates
/// that `transform` leads from.
fn placed_sigma(blur: GaussianBlur, transform: Transform) -> Offset {
    let x = transform.transform_vector(Offset::new(blur.sigma_x, 0.));
    let y = transform.transform_vector(Offset::new(0., blur.sigma_y));
    Offset::new(x.x.hypot(y.x), x.y.hypot(y.y))
}

/// One pass of a separable filter: `lines` lines of `length` pixels, with
/// `at` leading from a line and a position to a pixel.
fn along_lines(
    pixels: &mut Pixmap,
    vertical: bool,
    mut pass: impl FnMut(&[[u8; 4]], &mut [[u8; 4]]),
) {
    let (width, height) = (pixels.width() as usize, pixels.height() as usize);
    let (length, lines) = if vertical {
        (height, width)
    } else {
        (width, height)
    };
    let data = pixels.data_mut().as_chunks_mut::<4>().0;
    let mut source = vec![[0; 4]; length];
    let mut result = vec![[0; 4]; length];
    for line in 0..lines {
        let at = |position: usize| {
            if vertical {
                position * width + line
            } else {
                line * width + position
            }
        };
        for (position, pixel) in source.iter_mut().enumerate() {
            *pixel = data[at(position)];
        }
        pass(&source, &mut result);
        for (position, pixel) in result.iter().enumerate() {
            data[at(position)] = *pixel;
        }
    }
}

/// `source` through a Gaussian. Outside `area` it has the pixels that
/// `tile_mode` says. An area smaller than the target is all that is drawn.
fn blurred(source: &Pixmap, sigma: Offset, area: Rect, tile_mode: TileMode) -> Pixmap {
    let mut pixels = source.clone();
    let end = area.origin + Offset::new(area.size.width, area.size.height);
    for (vertical, sigma, from, to) in [
        (false, sigma.x, area.origin.x, end.x),
        (true, sigma.y, area.origin.y, end.y),
    ] {
        let weights = gaussian_kernel_weights(sigma);
        let radius = (weights.len() / 2) as i64;
        let (from, to) = (from.round() as i64, to.round() as i64);
        along_lines(&mut pixels, vertical, |line, result| {
            // Most of a page is blank, and a blank line stays blank.
            let Some(first) = line.iter().position(|pixel| *pixel != [0; 4]) else {
                result.fill([0; 4]);
                return;
            };
            let near = if tile_mode == TileMode::Decal {
                let last = line.iter().rposition(|pixel| *pixel != [0; 4]);
                first as i64 - radius..=last.unwrap_or(first) as i64 + radius
            } else {
                0..=line.len() as i64
            };
            let from = from.clamp(0, line.len() as i64);
            let span = to.clamp(from, line.len() as i64) - from;
            for (position, pixel) in result.iter_mut().enumerate() {
                let at = position as i64 - from;
                if !(0..span).contains(&at) || !near.contains(&(position as i64)) {
                    *pixel = [0; 4];
                    continue;
                }
                let mut sum = [0.; 4];
                for (weight, offset) in weights.iter().zip(-radius..) {
                    let Some(sampled) = tiled(at + offset, span, tile_mode) else {
                        continue;
                    };
                    let color = line[(from + sampled) as usize];
                    for (sum, channel) in sum.iter_mut().zip(color) {
                        *sum += weight * f32::from(channel);
                    }
                }
                *pixel = sum.map(|channel| channel.round().clamp(0., 255.) as u8);
            }
        });
    }
    pixels
}

fn tiled(at: i64, span: i64, mode: TileMode) -> Option<i64> {
    match mode {
        TileMode::Clamp => Some(at.clamp(0, span - 1)),
        TileMode::Repeated => Some(at.rem_euclid(span)),
        TileMode::Mirror => {
            let at = at.rem_euclid(2 * span);
            Some(if at < span { at } else { 2 * span - 1 - at })
        }
        TileMode::Decal => (0..span).contains(&at).then_some(at),
    }
}

/// The largest or smallest value of each channel around each pixel.
fn morphed(source: &Pixmap, op: MorphologyOp, radii: Offset) -> Pixmap {
    let mut pixels = source.clone();
    for (vertical, radius) in [(false, radii.x), (true, radii.y)] {
        let radius = radius.round().max(0.) as usize;
        if radius == 0 {
            continue;
        }
        along_lines(&mut pixels, vertical, |line, result| {
            if line.iter().all(|pixel| *pixel == [0; 4]) {
                result.fill([0; 4]);
                return;
            }
            for (position, pixel) in result.iter_mut().enumerate() {
                let near =
                    &line[position.saturating_sub(radius)..(position + radius + 1).min(line.len())];
                *pixel = std::array::from_fn(|channel| {
                    let values = near.iter().map(|pixel| pixel[channel]);
                    match op {
                        MorphologyOp::Dilate => values.max(),
                        MorphologyOp::Erode => values.min(),
                    }
                    .unwrap_or(0)
                });
            }
        });
    }
    pixels
}

/// `pixels` through each stage of an image filter whose coordinates
/// `transform` leads from.
fn filtered(mut pixels: Pixmap, filter: &ImageFilter, transform: Transform) -> Pixmap {
    for stage in filter.stages() {
        pixels = match stage {
            ImageFilter::Blur(blur) => {
                let area = extent(&pixels);
                blurred(
                    &pixels,
                    placed_sigma(blur, transform),
                    area,
                    TileMode::Clamp,
                )
            }
            ImageFilter::SampledBlur(sampled) => {
                let sigma = placed_sigma(sampled.blur, transform);
                match sampled.bounds {
                    Some(bounds) => {
                        let area = transform.transform_rect_bbox(bounds);
                        blurred(&pixels, sigma, area, TileMode::Clamp)
                    }
                    None => blurred(&pixels, sigma, extent(&pixels), sampled.tile_mode),
                }
            }
            ImageFilter::Dilate { radius_x, radius_y } => {
                let radii = placed_sigma(GaussianBlur::new(radius_x, radius_y), transform);
                morphed(&pixels, MorphologyOp::Dilate, radii)
            }
            ImageFilter::Erode { radius_x, radius_y } => {
                let radii = placed_sigma(GaussianBlur::new(radius_x, radius_y), transform);
                morphed(&pixels, MorphologyOp::Erode, radii)
            }
            ImageFilter::Color(filter) => {
                map_premultiplied(pixels.data_mut(), |color| filter.apply(color));
                pixels
            }
            stage => {
                let moved = stage.matrix_parts().and_then(|(matrix, _)| {
                    let placed = transform.then(matrix).then(transform.inverse()?);
                    let mut moved = Pixmap::new(pixels.width(), pixels.height())?;
                    moved.draw_pixmap(
                        0,
                        0,
                        pixels.as_ref(),
                        &PixmapPaint {
                            quality: FilterQuality::Bilinear,
                            ..PixmapPaint::default()
                        },
                        raster_transform(placed),
                        None,
                    );
                    Some(moved)
                });
                moved.unwrap_or(pixels)
            }
        };
    }
    pixels
}

/// A flat layer seen through a perspective matrix in the coordinates that
/// `transform` leads from.
fn projected(layer: &Pixmap, matrix: Matrix4, transform: Transform) -> Pixmap {
    let mut result = layer.clone();
    result.fill(tiny_skia::Color::TRANSPARENT);
    let (Some(inverse), Some(back)) = (matrix.inverse_xy_plane(), transform.inverse()) else {
        return result;
    };
    let width = layer.width() as usize;
    let source = layer.data().as_chunks::<4>().0;
    let texel = |x: i64, y: i64| {
        let inside = (0..i64::from(layer.width())).contains(&x)
            && (0..i64::from(layer.height())).contains(&y);
        if inside {
            source[y as usize * width + x as usize].map(f32::from)
        } else {
            [0.; 4]
        }
    };
    for (index, pixel) in result
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let at = back.transform_point(Offset::new(
            (index % width) as f32 + 0.5,
            (index / width) as f32 + 0.5,
        ));
        let flat = inverse.transform_point(Point64::new(f64::from(at.x), f64::from(at.y)));
        // The part of the plane behind the viewer has no picture.
        let &[_, _, _, wx, _, _, _, wy, .., w] = matrix.columns();
        if wx * flat.x + wy * flat.y + w <= 0. || !flat.x.is_finite() || !flat.y.is_finite() {
            continue;
        }
        let at = transform.transform_point(Offset::new(flat.x as f32, flat.y as f32))
            - Offset::new(0.5, 0.5);
        let (x, y) = (at.x.floor(), at.y.floor());
        let (fx, fy) = (at.x - x, at.y - y);
        let (x, y) = (x as i64, y as i64);
        let corners = [
            (texel(x, y), (1. - fx) * (1. - fy)),
            (texel(x + 1, y), fx * (1. - fy)),
            (texel(x, y + 1), (1. - fx) * fy),
            (texel(x + 1, y + 1), fx * fy),
        ];
        *pixel = std::array::from_fn(|channel| {
            let sum: f32 = corners
                .iter()
                .map(|(color, weight)| color[channel] * weight)
                .sum();
            sum.round() as u8
        });
    }
    result
}

/// Draws triangles with a premultiplied color for each pixel, made from its
/// texture coordinate and its interpolated vertex color.
fn mesh(
    target: &mut Pixmap,
    vertices: &Vertices,
    transform: Transform,
    clip: &Clip,
    color: impl Fn(Offset, [f32; 4]) -> [f32; 4],
) {
    let Some(mut layer) = Pixmap::new(target.width(), target.height()) else {
        return;
    };
    let (width, height) = (layer.width() as usize, layer.height() as usize);
    let texture = vertices
        .texture_coordinates()
        .unwrap_or(vertices.positions());
    let data = layer.data_mut().as_chunks_mut::<4>().0;
    for triangle in vertices.triangle_indices().as_chunks::<3>().0 {
        let corners = triangle.map(|corner| corner as usize);
        let [a, b, c] =
            corners.map(|corner| transform.transform_point(vertices.positions()[corner]));
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area == 0. || !area.is_finite() {
            continue;
        }
        let colors = corners.map(|corner| {
            vertices
                .colors()
                .map_or([0.; 4], |colors| premultiplied_working_rgba(colors[corner]))
        });
        let texture = corners.map(|corner| texture[corner]);
        let span = |values: [f32; 3], limit: usize| {
            let low = values.iter().copied().fold(f32::INFINITY, f32::min);
            let high = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            (low.floor().max(0.) as usize)..(high.ceil().max(0.) as usize).min(limit)
        };
        for y in span([a.y, b.y, c.y], height) {
            for x in span([a.x, b.x, c.x], width) {
                let at = Offset::new(x as f32 + 0.5, y as f32 + 0.5);
                let share = |from: Offset, to: Offset| {
                    ((to.x - from.x) * (at.y - from.y) - (to.y - from.y) * (at.x - from.x)) / area
                };
                let shares = [share(b, c), share(c, a), share(a, b)];
                if shares.iter().any(|share| *share < 0.) {
                    continue;
                }
                let mix = |values: [f32; 3]| -> f32 {
                    values
                        .iter()
                        .zip(shares)
                        .map(|(value, share)| value * share)
                        .sum()
                };
                let source = color(
                    Offset::new(mix(texture.map(|at| at.x)), mix(texture.map(|at| at.y))),
                    std::array::from_fn(|channel| mix(colors.map(|color| color[channel]))),
                );
                let pixel = &mut data[y * width + x];
                let below = pixel.map(|channel| f32::from(channel) / 255.);
                *pixel = blend_premultiplied(BlendMode::SrcOver, source, below)
                    .map(|channel| (channel * 255.).round() as u8);
            }
        }
    }
    compose(target, &layer, 1., BlendMode::SrcOver, clip);
}

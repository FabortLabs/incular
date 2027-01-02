//! Writes paint commands to a page.
//!
//! Commands are drawn as the PDF objects that mean the same. A group that has
//! none is drawn by [`crate::picture`] and placed as an image.

use crate::{
    color::{filter_color, is_affine, opacity, pdf_color, unit},
    font::Fonts,
    geometry::{
        border_path, excluding, inflated, is_empty, oval_path, pdf_path, pdf_transform, rect_path,
        rrect_brush, rrect_path,
    },
    picture::{self, Drawing, Slots, fit},
    scope::{
        Commands, end_of, expand, filters_by_color, inside, needs_backdrop, pdf_blend,
        reads_backdrop,
    },
};
use incular_core::{Color, Offset, Rect, Size, Transform, time};
use incular_image::{ImageHandle, ImageId};
use incular_rendering::{
    BlendMode, Brush, CanvasLayerPaint, ColorFilter, DisplayList, FillRule, GlyphPosition,
    GlyphRun, GradientStops, ImageSampling, LineCap, LineJoin, PaintCommand, Path, SlotKind,
    Stroke, TileMode, Vertices, blur_margin,
};
use incular_text::glyph_outline;
use krilla::{
    geom::{Point, Size as PdfSize},
    image::Image,
    mask::{Mask, MaskType},
    num::NormalizedF32,
    paint as pdf,
    surface::Surface,
    text::{GlyphId, KrillaGlyph},
};
use std::{collections::HashMap, sync::Arc};

/// Pixels of a picture for each logical pixel: 300 to the inch.
const PICTURE_SCALE: f32 = 300. / 96.;
/// A blur of this many picture pixels hides that there are fewer of them.
const BLUR_PIXELS: f32 = 8.;
/// The most pixels in one picture, 64 MB of them.
const MAX_PICTURE_PIXELS: f32 = 16_000_000.;

/// What pages of one document share.
#[derive(Default)]
pub(crate) struct Resources {
    fonts: Fonts,
    /// Each image is written once for each size it is reduced to.
    images: HashMap<(ImageId, u32), Image>,
}

/// One drawing on a page: where it goes and what can be seen of it.
pub(crate) struct Part {
    pub list: DisplayList,
    pub at: Offset,
    pub size: Size,
    pub seen: Rect,
}

impl Part {
    /// Its box on the page. A filter of what lies below it reaches no
    /// further, or a block would blur the whole page.
    fn block(&self) -> Rect {
        Rect::from_origin_size(self.at, self.size)
    }
}

/// Writes `part` to `surface`, which has the parts `below` already.
pub(crate) fn draw(surface: &mut Surface, resources: &mut Resources, part: &Part, below: &[Part]) {
    let now = time::Instant::now();
    let mut writer = Writer {
        surface,
        resources,
        slots: Slots {
            table: part.list.slot_table(),
            now,
        },
        page: part.seen,
        block: part.block(),
        below,
        clips: Vec::new(),
        placed: None,
        filters: Vec::new(),
        image_filter: None,
        image_opacity: 1.,
    };
    writer.run(&expand(&part.list), Transform::translation(part.at), true);
    writer.settle();
}

struct Writer<'a, 's> {
    surface: &'a mut Surface<'s>,
    resources: &'a mut Resources,
    slots: Slots<'a>,
    page: Rect,
    block: Rect,
    /// What the page has already, for pictures that include it.
    below: &'a [Part],
    /// The box around what each open clip leaves of the page.
    clips: Vec<Rect>,
    /// The transform that the surface has now. Draws that follow each other
    /// mostly share it.
    placed: Option<Transform>,
    /// Filters over everything drawn now, the outermost first.
    filters: Vec<ColorFilter>,
    image_filter: Option<ColorFilter>,
    image_opacity: f32,
}

impl Writer<'_, '_> {
    /// Draws a group. `on_paper` says that nothing but the page and its
    /// earlier parts lies below it.
    fn run(&mut self, commands: &Commands, root: Transform, on_paper: bool) {
        use PaintCommand as C;
        // The surface cannot give back what is below a command. On paper a
        // picture can include it; elsewhere it would be drawn twice.
        if !on_paper && reads_backdrop(commands) {
            self.picture(commands, root, self.page, None);
            return;
        }
        let mut transforms = vec![root];
        let mut slots = vec![0_u32];
        let mut clips = 0;
        let mut fade = None;
        let mut index = 0;
        while let Some(&command) = commands.get(index) {
            let start = index;
            index += 1;
            let transform = *transforms.last().unwrap_or(&root);
            if needs_backdrop(command) {
                index = match command {
                    C::CanvasColor { .. }
                    | C::CanvasShader { .. }
                    | C::FilteredPath { .. }
                    | C::ClearGlyphRun { .. } => index,
                    _ => end_of(commands, start) + 1,
                };
                let upto = &commands[..index.min(commands.len())];
                let area = self.seen(command, transform);
                self.picture(upto, root, area, Some(Color::WHITE));
                continue;
            }
            match command {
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
                    self.clip(&rect_path(*rect), FillRule::NonZero, transform);
                    clips += 1;
                }
                C::PushClipRectDifference { rect, .. } => {
                    let all = transform
                        .inverse()
                        .map_or(*rect, |inverse| inverse.transform_rect_bbox(self.page));
                    self.clip(&excluding(all, *rect), FillRule::EvenOdd, transform);
                    clips += 1;
                }
                C::PushClipRRect { rrect, .. } => {
                    self.clip(&rrect_path(*rrect), FillRule::NonZero, transform);
                    clips += 1;
                }
                C::PushClipOval {
                    rect,
                    clip_transform,
                    ..
                } => {
                    let placed = clip_transform
                        .as_deref()
                        .map_or(transform, |clip| transform.then(*clip));
                    self.clip(&oval_path(*rect), FillRule::NonZero, placed);
                    clips += 1;
                }
                C::PushClipPath {
                    path, fill_rule, ..
                } => {
                    self.clip(path, *fill_rule, transform);
                    clips += 1;
                }
                C::PopClip => {
                    if clips > 0 {
                        clips -= 1;
                        self.unclip();
                    }
                }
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
                    let group = &commands[start..index.min(commands.len())];
                    self.group(group, inside(commands, start, end), transform, fade.take());
                }
                _ => self.leaf(command, transform),
            }
        }
        for _ in 0..clips {
            self.unclip();
        }
    }

    /// Draws the group whose first command opens it and whose commands
    /// between are `content`.
    fn group(
        &mut self,
        group: &Commands,
        content: &Commands,
        transform: Transform,
        fade: Option<f32>,
    ) {
        use PaintCommand as C;
        let Some(&command) = group.first() else {
            return;
        };
        match command {
            C::PushOpacity { alpha, .. } => {
                let alpha = fade.unwrap_or(*alpha);
                if alpha > 0. {
                    self.isolated(content, transform, alpha, BlendMode::SrcOver);
                }
            }
            C::PushCanvasFilterLayer { .. } => {
                unreachable!("PDF validates unsupported image-filter layers before drawing")
            }
            C::PushCanvasLayer { bounds, paint } => {
                if let Some(bounds) = bounds {
                    self.clip(&rect_path(*bounds), FillRule::NonZero, transform);
                }
                match paint.color_filter {
                    Some(filter) if !(is_affine(filter) && filters_by_color(content)) => {
                        let plain = C::PushCanvasLayer {
                            bounds: None,
                            paint: Arc::new(CanvasLayerPaint {
                                blend_mode: BlendMode::SrcOver,
                                ..**paint
                            }),
                        };
                        let mut layer = group.to_vec();
                        layer[0] = &plain;
                        if paint.blend_mode != BlendMode::Dst {
                            self.blended(pdf_blend(paint.blend_mode), |writer| {
                                writer.picture(&layer, transform, writer.page, None);
                            });
                        }
                    }
                    filter => {
                        self.filters.extend(filter);
                        self.isolated(content, transform, paint.opacity, paint.blend_mode);
                        self.filters
                            .truncate(self.filters.len() - usize::from(filter.is_some()));
                    }
                }
                if bounds.is_some() {
                    self.unclip();
                }
            }
            C::PushDropShadow { layer, shadow, .. } => {
                if !shadow.shadow_only {
                    let only = C::PushDropShadow {
                        layer: *layer,
                        shadow: shadow.shadow_only(true),
                        generation: 0,
                        bounds: Rect::default(),
                    };
                    let mut cast = group.to_vec();
                    cast[0] = &only;
                    self.picture(&cast, transform, self.seen(command, transform), None);
                    self.run(content, transform, false);
                } else {
                    self.picture(group, transform, self.seen(command, transform), None);
                }
            }
            C::PushColorFilter { filter, .. }
                if is_affine(**filter) && filters_by_color(content) =>
            {
                self.filters.push(**filter);
                self.run(content, transform, false);
                self.filters.pop();
            }
            C::PushImageColorFilter { filter } => {
                let outer = self.image_filter;
                self.image_filter = Some(outer.map_or(**filter, |outer| filter.then(outer)));
                self.run(content, transform, false);
                self.image_filter = outer;
            }
            C::PushImageOpacity { alpha } => {
                let outer = self.image_opacity;
                self.image_opacity *= alpha.clamp(0., 1.);
                self.run(content, transform, false);
                self.image_opacity = outer;
            }
            C::PushBlend { mode, .. } => self.isolated(content, transform, 1., *mode),
            C::PushShaderMask {
                shader,
                blend_mode: BlendMode::DstIn,
                mask_size,
                mask_transform,
                ..
            } => {
                let area = Rect::from_origin_size(Offset::ZERO, *mask_size);
                let placed = transform.then(**mask_transform);
                match native_brush(shader) {
                    Some(paint) => self.masked(content, transform, area, placed, paint),
                    None => self.picture(group, transform, self.seen(command, transform), None),
                }
            }
            // The filter does nothing, or it would have needed the backdrop.
            C::PushBackdropFilter { .. } => self.run(content, transform, false),
            // A stretch is a passing answer to a drag, not part of a page.
            C::PushViewportStretch { projection, .. } => {
                self.run(content, transform.then(**projection), false);
            }
            // Shapes need no resampling to be drawn at another size.
            C::PushMatrixFilter { matrix, stage, .. } => {
                if let Some(back) = stage.inverse() {
                    let placed = transform.then(**stage).then(**matrix).then(back);
                    self.run(content, placed, false);
                }
            }
            C::PushProjectiveTransform { matrix, .. } if matrix.affine_xy_plane().is_some() => {
                let affine = matrix.affine_xy_plane().unwrap_or_default();
                self.run(content, transform.then(affine), false);
            }
            _ => self.picture(group, transform, self.seen(command, transform), None),
        }
    }

    fn leaf(&mut self, command: &PaintCommand, transform: Transform) {
        use PaintCommand as C;
        let non_zero = FillRule::NonZero;
        match command {
            C::Rect { rect, color }
            | C::CanvasRect { rect, color }
            | C::HardEdgeRect { rect, color }
            | C::ClipBacking {
                bounds: rect,
                color,
            } => self.fill(
                &rect_path(*rect),
                transform,
                &Brush::Solid(*color),
                non_zero,
            ),
            C::CanvasColor { color, blend_mode } => {
                if *blend_mode != BlendMode::Dst {
                    self.blended(pdf_blend(*blend_mode), |writer| {
                        let brush = Brush::Solid(*color);
                        let page = rect_path(writer.page);
                        writer.fill(&page, Transform::IDENTITY, &brush, non_zero);
                    });
                }
            }
            C::CanvasShader {
                brush,
                filter,
                blend_mode,
            } => {
                let known = filter.as_deref().is_none_or(|filter| is_affine(*filter));
                let area = transform
                    .inverse()
                    .map(|inverse| inverse.transform_rect_bbox(self.page));
                match area {
                    Some(area) if known => self.blended(pdf_blend(*blend_mode), |writer| {
                        writer.filters.extend(filter.as_deref());
                        writer.fill(&rect_path(area), transform, brush, non_zero);
                        writer
                            .filters
                            .truncate(writer.filters.len() - usize::from(filter.is_some()));
                    }),
                    _ => self.blended(pdf_blend(*blend_mode), |writer| {
                        let plain = C::CanvasShader {
                            brush: brush.clone(),
                            filter: filter.clone(),
                            blend_mode: BlendMode::SrcOver,
                        };
                        writer.picture(&[&plain], transform, writer.page, None);
                    }),
                }
            }
            C::RRect { rrect, brush } => {
                let brush = rrect_brush(brush, *rrect);
                self.fill(&rrect_path(*rrect), transform, &brush, non_zero);
            }
            C::Border { rrect, border } => {
                let path = border_path(*rrect, border.width);
                let brush = Brush::Solid(border.color);
                self.fill(&path, transform, &brush, FillRule::EvenOdd);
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
            } => self.fill(path, transform, brush, *fill_rule),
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
            } => self.stroke(path, transform, brush, *stroke),
            C::FilteredPath {
                path,
                brush,
                filter,
                fill_rule,
                stroke,
                ..
            } => {
                let brush = match brush {
                    Brush::Solid(color) => Brush::Solid(filter_color(**filter, *color)),
                    brush if is_affine(**filter) => recolored(brush, &[**filter]),
                    _ => {
                        self.picture(&[command], transform, self.seen(command, transform), None);
                        return;
                    }
                };
                match stroke {
                    Some(stroke) => self.stroke(path, transform, &brush, *stroke),
                    None => self.fill(path, transform, &brush, *fill_rule),
                }
            }
            C::Image {
                image,
                source,
                destination,
                sampling,
                opacity,
                ..
            } => self.image(
                image,
                *source,
                *destination,
                *sampling,
                opacity * self.image_opacity,
                transform,
            ),
            C::TintedAtlasSprite { .. } => {
                self.picture(&[command], transform, self.seen(command, transform), None);
            }
            C::LayerImage { image, destination } => {
                let placed = transform.then(fit(image.logical_size(), *destination));
                let slots = self.slots;
                self.slots.table = None;
                self.clip(&rect_path(*destination), FillRule::NonZero, transform);
                self.run(&expand(image.display_list()), placed, false);
                self.unclip();
                self.slots = slots;
            }
            C::GlyphRun { run, color } => self.text(run, *color, transform),
            C::SolidVertices { vertices, color } => {
                let brush = Brush::Solid(*color);
                self.fill(&triangles(vertices), transform, &brush, non_zero);
            }
            C::ColoredVertices { .. } | C::GradientVertices { .. } => {
                self.picture(&[command], transform, self.seen(command, transform), None);
            }
            // Frames that live on the GPU cannot be read here.
            _ => {}
        }
    }

    /// Gives the surface `transform` for the next draw. Says whether the draw
    /// can be seen at all.
    fn place(&mut self, transform: Transform) -> bool {
        if self.placed == Some(transform) {
            return true;
        }
        self.settle();
        if !transform.has_drawable_area() || !transform.to_kurbo().is_finite() {
            return false;
        }
        self.surface.push_transform(&pdf_transform(transform));
        self.placed = Some(transform);
        true
    }

    /// Takes the transform off again, before clips and groups open or close.
    fn settle(&mut self) {
        if self.placed.take().is_some() {
            self.surface.pop();
        }
    }

    fn pop(&mut self) {
        self.settle();
        self.surface.pop();
    }

    fn clip(&mut self, path: &Path, rule: FillRule, transform: Transform) {
        self.settle();
        let visible = path
            .bounds()
            .map(|bounds| transform.transform_rect_bbox(bounds))
            .and_then(|bounds| bounds.intersection(self.visible()));
        self.clips.push(visible.unwrap_or_default());
        // Nothing lies inside an empty shape.
        let path = pdf_path(path, transform).or_else(|| {
            let nowhere = Rect::from_origin_size(Offset::new(-2., -2.), Size::new(1., 1.));
            pdf_path(&rect_path(nowhere), Transform::IDENTITY)
        });
        if let Some(path) = path {
            self.surface.push_clip_path(&path, &pdf_rule(rule));
        } else {
            self.surface.push_isolated();
        }
    }

    fn unclip(&mut self) {
        self.pop();
        self.clips.pop();
    }

    /// The part of the page that the open clips leave.
    fn visible(&self) -> Rect {
        self.clips.last().copied().unwrap_or(self.page)
    }

    fn blended(&mut self, mode: Option<krilla::blend::BlendMode>, draw: impl FnOnce(&mut Self)) {
        let mode = mode.filter(|mode| *mode != krilla::blend::BlendMode::Normal);
        if let Some(mode) = mode {
            self.settle();
            self.surface.push_blend_mode(mode);
        }
        draw(self);
        if mode.is_some() {
            self.pop();
        }
    }

    /// Draws `content` as one object that then fades and blends.
    fn isolated(&mut self, content: &Commands, transform: Transform, alpha: f32, mode: BlendMode) {
        if mode == BlendMode::Dst {
            return;
        }
        self.blended(pdf_blend(mode), |writer| {
            writer.settle();
            if alpha < 1. {
                writer.surface.push_opacity(unit(alpha));
            } else {
                writer.surface.push_isolated();
            }
            writer.run(content, transform, false);
            writer.pop();
        });
    }

    /// Draws `content` where `paint`, drawn over `area`, is opaque.
    fn masked(
        &mut self,
        content: &Commands,
        transform: Transform,
        area: Rect,
        placed: Transform,
        paint: pdf::Paint,
    ) {
        self.settle();
        let Some(path) = pdf_path(&rect_path(area), Transform::IDENTITY) else {
            return;
        };
        let mut builder = self.surface.stream_builder();
        {
            let mut mask = builder.surface();
            mask.push_transform(&pdf_transform(placed));
            mask.set_fill(Some(pdf::Fill {
                paint,
                ..pdf::Fill::default()
            }));
            mask.draw_path(&path);
            mask.pop();
            mask.finish();
        }
        let mask = Mask::new(builder.finish(), MaskType::Alpha);
        self.surface.push_mask(mask);
        self.run(content, transform, false);
        self.pop();
    }

    /// Whether something in `bounds` can be seen. A block that goes on over
    /// several pages is written to each, and only its part belongs there.
    fn shows(&self, bounds: Rect, transform: Transform) -> bool {
        transform
            .transform_rect_bbox(bounds)
            .intersection(self.visible())
            .is_some_and(|seen| !is_empty(seen))
    }

    fn fill(&mut self, path: &Path, transform: Transform, brush: &Brush, rule: FillRule) {
        // A pixel more, for shapes as thin as a line.
        let bounds = inflated(path.bounds().unwrap_or_default(), Offset::new(1., 1.));
        if !self.shows(bounds, transform) {
            return;
        }
        let brush = recolored(brush, &self.filters);
        let Some((paint, opacity)) = paint(&brush) else {
            self.clip(path, rule, transform);
            self.shaded(path, &brush, transform);
            self.unclip();
            return;
        };
        let Some(path) = pdf_path(path, Transform::IDENTITY) else {
            return;
        };
        if self.place(transform) {
            self.surface.set_stroke(None);
            self.surface.set_fill(Some(pdf::Fill {
                paint,
                opacity,
                rule: pdf_rule(rule),
            }));
            self.surface.draw_path(&path);
        }
    }

    /// Paints a brush that PDF does not have over the box around `path`.
    fn shaded(&mut self, path: &Path, brush: &Brush, transform: Transform) {
        let command = PaintCommand::CanvasShader {
            brush: brush.clone(),
            filter: None,
            blend_mode: BlendMode::SrcOver,
        };
        let area = transform.transform_rect_bbox(path.bounds().unwrap_or_default());
        // The brush has been through the filters already.
        let filters = std::mem::take(&mut self.filters);
        self.picture(&[&command], transform, area, None);
        self.filters = filters;
    }

    fn stroke(&mut self, path: &Path, transform: Transform, brush: &Brush, stroke: Stroke) {
        if !self.shows(stroked(path, Some(stroke)), transform) {
            return;
        }
        let brush = recolored(brush, &self.filters);
        let Some((paint, opacity)) = paint(&brush) else {
            let command = PaintCommand::StrokePath {
                path: Arc::new(path.clone()),
                brush,
                stroke,
            };
            let filters = std::mem::take(&mut self.filters);
            self.picture(&[&command], transform, self.seen(&command, transform), None);
            self.filters = filters;
            return;
        };
        let Some(path) = pdf_path(path, Transform::IDENTITY) else {
            return;
        };
        if self.place(transform) {
            self.surface.set_fill(None);
            self.surface.set_stroke(Some(pdf::Stroke {
                paint,
                opacity,
                width: stroke.width,
                miter_limit: stroke.miter_limit.max(1.),
                line_cap: match stroke.cap {
                    LineCap::Butt => pdf::LineCap::Butt,
                    LineCap::Round => pdf::LineCap::Round,
                    LineCap::Square => pdf::LineCap::Square,
                },
                line_join: match stroke.join {
                    LineJoin::Miter => pdf::LineJoin::Miter,
                    LineJoin::Round => pdf::LineJoin::Round,
                    LineJoin::Bevel => pdf::LineJoin::Bevel,
                },
                dash: None,
            }));
            self.surface.draw_path(&path);
        }
    }

    fn text(&mut self, run: &GlyphRun, color: Color, transform: Transform) {
        // A tiny size would divide by nearly nothing below.
        if run.glyphs.is_empty() || run.font_size < 0.01 {
            return;
        }
        let Some(font) = self.resources.fonts.get(&run.font) else {
            return;
        };
        // A bit less than the line, which mostly ends where the next begins.
        let (ascent, descent) = (0.9 * font.ascent, 0.9 * font.descent);
        let seen = run.glyphs.iter().filter(|glyph| {
            let left = glyph.offset.x - run.font_size / 2.;
            let top = -glyph.offset.y - ascent * run.font_size;
            let size = Size::new(
                glyph.advance.abs() + run.font_size,
                ((ascent + descent) * run.font_size).max(0.),
            );
            let bounds = Rect::from_origin_size(run.origin + Offset::new(left, top), size);
            self.shows(bounds, transform)
        });
        let glyphs: Vec<GlyphPosition> = seen.cloned().collect();
        let Some(embedded) = font.font.clone() else {
            let run = GlyphRun {
                glyphs: glyphs.into(),
                ..run.clone()
            };
            if let Some(path) = glyph_outline(&run, 0..run.glyphs.len()) {
                self.fill(&path, transform, &Brush::Solid(color), FillRule::NonZero);
            }
            return;
        };
        if glyphs.is_empty() {
            return;
        }
        let color = self
            .filters
            .iter()
            .rev()
            .fold(color, |color, filter| filter_color(*filter, color));
        if !self.place(transform) {
            return;
        }
        let mut text = String::new();
        let mut pen = 0.;
        let glyphs: Vec<KrillaGlyph> = glyphs
            .iter()
            .map(|glyph| {
                let start = text.len();
                text.push_str(font.characters(glyph.id));
                let x_offset = (glyph.offset.x - pen) / run.font_size;
                pen += glyph.advance;
                KrillaGlyph::new(
                    GlyphId::new(u32::from(glyph.id)),
                    glyph.advance / run.font_size,
                    x_offset,
                    glyph.offset.y / run.font_size,
                    0.,
                    start..text.len(),
                    None,
                )
            })
            .collect();
        self.surface.set_stroke(None);
        self.surface.set_fill(Some(pdf::Fill {
            paint: pdf_color(color).into(),
            opacity: opacity(color),
            rule: pdf::FillRule::NonZero,
        }));
        self.surface.draw_glyphs(
            Point::from_xy(run.origin.x, run.origin.y),
            &glyphs,
            embedded,
            &text,
            run.font_size,
            false,
        );
    }

    fn image(
        &mut self,
        image: &ImageHandle,
        source: Rect,
        destination: Rect,
        sampling: ImageSampling,
        alpha: f32,
        transform: Transform,
    ) {
        if is_empty(source) || alpha <= 0. || !self.shows(destination, transform) {
            return;
        }
        let decoded = image.decoded();
        let placed = fit(source.size, destination);
        // Paper shows no more than so many pixels to the inch.
        let to_page = transform.then(placed);
        let density = [Offset::new(1., 0.), Offset::new(0., 1.)]
            .map(|side| to_page.transform_vector(side))
            .map(|side| side.x.hypot(side.y))
            .into_iter()
            .fold(0., f32::max)
            * PICTURE_SCALE;
        let reduce = if sampling == ImageSampling::Nearest || density <= 0. {
            1
        } else {
            ((1. / density).floor() as u32).clamp(1, 64)
        };
        let filters: Vec<_> = self
            .image_filter
            .into_iter()
            .chain(self.filters.iter().rev().copied())
            .collect();
        let written = if filters.is_empty() {
            self.resources
                .images
                .entry((image.id(), reduce))
                .or_insert_with(|| encoded(image, reduce, &filters))
                .clone()
        } else {
            encoded(image, reduce, &filters)
        };
        let full = Size::new(decoded.width() as f32, decoded.height() as f32);
        let Some(size) = PdfSize::from_wh(full.width, full.height) else {
            return;
        };
        let cropped = source != Rect::from_origin_size(Offset::ZERO, full);
        if cropped {
            self.clip(&rect_path(destination), FillRule::NonZero, transform);
        }
        self.settle();
        self.surface.push_opacity(unit(alpha));
        let placed = placed.then(Transform::translation(Offset::ZERO - source.origin));
        if self.place(transform.then(placed)) {
            self.surface.draw_image(written, size);
        }
        self.pop();
        if cropped {
            self.unclip();
        }
    }

    /// Draws `commands` into an image and places it. `area` is all that they
    /// can change, in the coordinates of the page.
    fn picture(
        &mut self,
        commands: &Commands,
        transform: Transform,
        area: Rect,
        paper: Option<Color>,
    ) {
        let Some(area) = area
            .intersection(self.visible())
            .filter(|area| !is_empty(*area))
        else {
            return;
        };
        let mut scale = picture_scale(commands);
        let pixels = area.size.width * area.size.height * scale * scale;
        if pixels > MAX_PICTURE_PIXELS {
            scale *= (MAX_PICTURE_PIXELS / pixels).sqrt();
        }
        let size = (
            (area.size.width * scale).ceil().max(1.) as u32,
            (area.size.height * scale).ceil().max(1.) as u32,
        );
        let to_pixels =
            Transform::scale(scale).then(Transform::translation(Offset::ZERO - area.origin));
        let mut drawings = Vec::new();
        let mut reach = None;
        if paper.is_some() {
            reach = Some(to_pixels.transform_rect_bbox(self.block));
            drawings.extend(self.below.iter().map(|part| Drawing {
                commands: expand(&part.list).into(),
                transform: to_pixels.then(Transform::translation(part.at)),
                seen: Some(to_pixels.transform_rect_bbox(part.seen)),
                reach: Some(to_pixels.transform_rect_bbox(part.block())),
                slots: Slots {
                    table: part.list.slot_table(),
                    now: self.slots.now,
                },
            }));
        }
        drawings.push(Drawing {
            commands: commands.into(),
            transform: to_pixels.then(transform),
            seen: None,
            reach,
            slots: self.slots,
        });
        let Some(mut pixels) = picture::draw(&drawings, size, paper) else {
            return;
        };
        for filter in self.filters.iter().rev() {
            crate::color::map_premultiplied(pixels.data_mut(), |color| filter.apply(color));
        }
        if pixels.data().iter().all(|byte| *byte == 0) {
            return;
        }
        let image = straight_image(&pixels);
        let placed = Transform::translation(area.origin).then(Transform::scale(1. / scale));
        if let Some(size) = PdfSize::from_wh(size.0 as f32, size.1 as f32)
            && self.place(placed)
        {
            self.surface.draw_image(image, size);
        }
    }

    /// The part of the page that `command`, with its group, can change.
    fn seen(&self, command: &PaintCommand, transform: Transform) -> Rect {
        use PaintCommand as C;
        let spread = |bounds: Rect, x: f32, y: f32| {
            inflated(
                bounds,
                Offset::new(blur_margin(x) + 1., blur_margin(y) + 1.),
            )
        };
        let bounds = match command {
            C::PushBlur {
                blur,
                bounds,
                placement,
                ..
            } => {
                let sigma = blur.sigma_x.max(blur.sigma_y)
                    * placement
                        .as_deref()
                        .map_or(1., |placement| placement.magnification_bound());
                spread(*bounds, sigma, sigma)
            }
            C::PushDropShadow { shadow, bounds, .. } => incular_rendering::drop_shadow_bounds(
                spread(*bounds, 0., 0.),
                shadow.offset,
                shadow.sigma_x,
                shadow.sigma_y,
            ),
            C::PushColorFilter { bounds, .. }
            | C::PushShaderMask { bounds, .. }
            | C::PushBlend { bounds, .. } => spread(*bounds, 0., 0.),
            C::PushProjectiveTransform {
                projected_bounds, ..
            } => spread(*projected_bounds, 0., 0.),
            C::FilteredPath { path, stroke, .. } => stroked(path, *stroke),
            C::StrokePath { path, stroke, .. } => stroked(path, Some(*stroke)),
            C::ColoredVertices { vertices, .. } | C::GradientVertices { vertices, .. } => {
                spread(vertices.bounds(), 0., 0.)
            }
            C::TintedAtlasSprite { destination, .. } => spread(*destination, 0., 0.),
            C::PushCanvasLayer {
                bounds: Some(bounds),
                ..
            } => spread(*bounds, 0., 0.),
            C::ClearGlyphRun { run } => {
                let path = glyph_outline(run, 0..run.glyphs.len());
                spread(
                    path.and_then(|path| path.bounds()).unwrap_or_default(),
                    0.,
                    0.,
                )
            }
            C::PushBackdropFilter { .. } => return self.block,
            // These can change all that the clip lets be seen.
            _ => return self.page,
        };
        transform.transform_rect_bbox(bounds)
    }
}

fn stroked(path: &Path, stroke: Option<Stroke>) -> Rect {
    // A miter reaches as far as its limit allows.
    let reach = stroke.map_or(0., |stroke| {
        stroke.width / 2. * stroke.miter_limit.max(std::f32::consts::SQRT_2)
    });
    inflated(
        path.bounds().unwrap_or_default(),
        Offset::new(reach + 1., reach + 1.),
    )
}

/// Pixels for each logical pixel of a picture of `commands`. What is only a
/// blur needs few.
fn picture_scale(commands: &Commands) -> f32 {
    let sigma = match commands.first() {
        Some(PaintCommand::PushBlur { blur, .. }) => blur.sigma_x.min(blur.sigma_y),
        Some(PaintCommand::PushDropShadow { shadow, .. }) if shadow.shadow_only => {
            shadow.sigma_x.min(shadow.sigma_y)
        }
        _ => 0.,
    };
    if sigma > 0. {
        (BLUR_PIXELS / sigma).clamp(0.25, PICTURE_SCALE)
    } else {
        PICTURE_SCALE
    }
}

const fn pdf_rule(rule: FillRule) -> pdf::FillRule {
    match rule {
        FillRule::NonZero => pdf::FillRule::NonZero,
        FillRule::EvenOdd => pdf::FillRule::EvenOdd,
    }
}

/// The triangles as one shape, so that no seams show between them.
fn triangles(vertices: &Vertices) -> Path {
    let mut builder = Path::builder();
    for triangle in vertices.triangle_indices().as_chunks::<3>().0 {
        let [a, mut b, mut c] = triangle.map(|corner| vertices.positions()[corner as usize]);
        // All the same way round, or overlaps would cancel out.
        if (b.x - a.x) * (c.y - a.y) < (b.y - a.y) * (c.x - a.x) {
            std::mem::swap(&mut b, &mut c);
        }
        builder.add_polygon(&[a, b, c], true);
    }
    builder.build()
}

/// `brush` through `filters`, the outermost first.
fn recolored(brush: &Brush, filters: &[ColorFilter]) -> Brush {
    if filters.is_empty() {
        return brush.clone();
    }
    let color = |color: Color| {
        filters
            .iter()
            .rev()
            .fold(color, |color, filter| filter_color(*filter, color))
    };
    let stops = |stops: &GradientStops| {
        let stops = stops.as_slice().iter().map(|stop| {
            let mut stop = *stop;
            stop.color = color(stop.color);
            stop
        });
        GradientStops::new(stops.collect())
    };
    let mut brush = brush.clone();
    match &mut brush {
        Brush::Solid(solid) => *solid = color(*solid),
        Brush::LinearGradient(gradient) => {
            let gradient = Arc::make_mut(gradient);
            gradient.stops = stops(&gradient.stops);
        }
        Brush::RadialGradient(gradient) => {
            let gradient = Arc::make_mut(gradient);
            gradient.stops = stops(&gradient.stops);
        }
        Brush::SweepGradient(gradient) => {
            let gradient = Arc::make_mut(gradient);
            gradient.stops = stops(&gradient.stops);
        }
    }
    brush
}

/// A brush as PDF has it, with its opacity. `None` where it has none.
fn paint(brush: &Brush) -> Option<(pdf::Paint, NormalizedF32)> {
    match brush {
        Brush::Solid(color) => Some((pdf_color(*color).into(), opacity(*color))),
        brush => native_brush(brush).map(|paint| (paint, NormalizedF32::ONE)),
    }
}

fn native_brush(brush: &Brush) -> Option<pdf::Paint> {
    let stops = |stops: &GradientStops| -> Vec<pdf::Stop> {
        stops
            .as_slice()
            .iter()
            .map(|stop| pdf::Stop {
                offset: unit(stop.offset),
                color: pdf_color(stop.color).into(),
                opacity: opacity(stop.color),
            })
            .collect()
    };
    let transform = krilla::geom::Transform::identity();
    match brush {
        // As a mask, where only the opacity counts.
        Brush::Solid(color) => (color.alpha == u8::MAX).then(|| pdf_color(*color).into()),
        Brush::LinearGradient(gradient) if gradient.start != gradient.end => {
            let spread_method = match gradient.tile_mode {
                TileMode::Clamp => pdf::SpreadMethod::Pad,
                TileMode::Repeated => pdf::SpreadMethod::Repeat,
                TileMode::Mirror => pdf::SpreadMethod::Reflect,
                TileMode::Decal => return None,
            };
            Some(
                pdf::LinearGradient {
                    x1: gradient.start.x,
                    y1: gradient.start.y,
                    x2: gradient.end.x,
                    y2: gradient.end.y,
                    transform,
                    spread_method,
                    stops: stops(&gradient.stops),
                    anti_alias: true,
                }
                .into(),
            )
        }
        Brush::RadialGradient(gradient)
            if gradient.tile_mode == TileMode::Clamp
                && gradient.radius > 0.
                && !gradient.is_focal() =>
        {
            Some(
                pdf::RadialGradient {
                    fx: gradient.center.x,
                    fy: gradient.center.y,
                    fr: 0.,
                    cx: gradient.center.x,
                    cy: gradient.center.y,
                    cr: gradient.radius,
                    transform,
                    spread_method: pdf::SpreadMethod::Pad,
                    stops: stops(&gradient.stops),
                    anti_alias: true,
                }
                .into(),
            )
        }
        // PDF has no sweep. The writer would imitate one with a program that
        // several viewers do not run.
        _ => None,
    }
}

/// An image reduced by a whole factor, through `filters`, the first first.
fn encoded(image: &ImageHandle, reduce: u32, filters: &[ColorFilter]) -> Image {
    let decoded = image.decoded();
    let (width, height) = (decoded.width(), decoded.height());
    let source = decoded.pixels().as_chunks::<4>().0;
    let (out_width, out_height) = (width.div_ceil(reduce), height.div_ceil(reduce));
    let mut data = Vec::with_capacity(out_width as usize * out_height as usize * 4);
    for y in 0..out_height {
        for x in 0..out_width {
            let mut color = if reduce == 1 {
                source[(y * width + x) as usize]
            } else {
                average(source, (width, height), (x * reduce, y * reduce), reduce)
            };
            if !filters.is_empty() {
                let straight = color.map(|channel| f32::from(channel) / 255.);
                color = filters
                    .iter()
                    .fold(straight, |color, filter| filter.apply(color))
                    .map(|channel| (channel.clamp(0., 1.) * 255.).round() as u8);
            }
            data.extend(color);
        }
    }
    Image::from_rgba8(data, out_width, out_height)
}

/// The mean color of a square of pixels, by how opaque each is.
fn average(source: &[[u8; 4]], size: (u32, u32), corner: (u32, u32), side: u32) -> [u8; 4] {
    let mut sum = [0_u64; 3];
    let (mut alpha, mut count) = (0_u64, 0_u64);
    for y in corner.1..(corner.1 + side).min(size.1) {
        for x in corner.0..(corner.0 + side).min(size.0) {
            let [r, g, b, a] = source[(y * size.0 + x) as usize].map(u64::from);
            for (sum, channel) in sum.iter_mut().zip([r, g, b]) {
                *sum += channel * a;
            }
            alpha += a;
            count += 1;
        }
    }
    let [r, g, b] = sum.map(|sum| (sum / alpha.max(1)) as u8);
    [r, g, b, (alpha / count.max(1)) as u8]
}

fn straight_image(pixels: &tiny_skia::Pixmap) -> Image {
    let data = pixels
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    Image::from_rgba8(data, pixels.width(), pixels.height())
}

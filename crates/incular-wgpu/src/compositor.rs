use super::prelude::*;
use super::*;

/// Tracks whether an active backdrop has a finite receiving clip in this
/// command scope. A difference clip can remove pixels, not bound them.
#[derive(Default)]
struct BackdropClipScope {
    depth: usize,
    first_finite: Option<usize>,
}

impl BackdropClipScope {
    fn has_open_backdrop(&mut self, command: &PaintCommand) -> bool {
        match command {
            PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipOval { .. }
            | PaintCommand::PushClipPath { .. } => {
                self.depth += 1;
                self.first_finite.get_or_insert(self.depth);
            }
            PaintCommand::PushClipRectDifference { .. } => self.depth += 1,
            PaintCommand::PopClip => {
                if self.first_finite == Some(self.depth) {
                    self.first_finite = None;
                }
                self.depth = self.depth.saturating_sub(1);
            }
            PaintCommand::PushBackdropFilter {
                blur,
                enabled,
                matrix,
                image_filter,
                ..
            } => {
                return self.first_finite.is_none()
                    && incular_painting::backdrop_stage_is_active(
                        *blur,
                        *enabled,
                        matrix.as_deref().copied(),
                        image_filter.as_deref(),
                    );
            }
            _ => {}
        }
        false
    }
}

pub(crate) fn find_opacity_end(
    commands: &[PaintCommand],
    start: usize,
) -> Result<(usize, bool), RendererError> {
    let mut depth = 0_usize;
    let mut backdrop_scope = BackdropClipScope::default();
    let mut needs_target_bounds = false;
    for (index, command) in commands.iter().enumerate().skip(start) {
        match command {
            PaintCommand::PushOpacity { .. } => depth += 1,
            PaintCommand::PopOpacity => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok((index, needs_target_bounds));
                }
            }
            _ if !needs_target_bounds => {
                needs_target_bounds = backdrop_scope.has_open_backdrop(command);
            }
            _ => {}
        }
    }
    Err(RendererError::UnbalancedClipStack)
}

pub(crate) fn find_clip_end(
    commands: &[PaintCommand],
    start: usize,
) -> Result<usize, RendererError> {
    let mut depth: usize = 0;
    for (index, command) in commands.iter().enumerate().skip(start) {
        match command {
            PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRectDifference { .. }
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipOval { .. }
            | PaintCommand::PushClipPath { .. } => depth += 1,
            PaintCommand::PopClip => {
                depth = depth
                    .checked_sub(1)
                    .ok_or(RendererError::UnbalancedClipStack)?;
                if depth == 0 {
                    return Ok(index);
                }
            }
            _ => {}
        }
    }
    Err(RendererError::UnbalancedClipStack)
}

/// Whether a single source can be faded in its own draw instead of
/// allocating an isolated opacity target. A backdrop with no painted
/// child needs this path to see the already-painted destination.
pub(crate) fn opacity_folds_into_content(commands: &[PaintCommand]) -> bool {
    let mut sources = 0_usize;
    let mut backdrop_open = false;
    // The backdrop arm skips ahead by index, so it needs one flat slice.
    // Shared pictures are expanded only when the list holds any.
    let expanded: Vec<PaintCommand>;
    let commands = if commands
        .iter()
        .any(|command| matches!(command, PaintCommand::Picture { .. }))
    {
        expanded = incular_rendering::expand_pictures(commands)
            .cloned()
            .collect();
        &expanded[..]
    } else {
        commands
    };
    let mut index = 0;
    while let Some(command) = commands.get(index) {
        match command {
            PaintCommand::Image { .. } | PaintCommand::TintedAtlasSprite { .. } => sources += 1,
            PaintCommand::PushBackdropFilter {
                enabled,
                blend_mode,
                blur,
                matrix,
                image_filter,
                ..
            } if !backdrop_open
                && *blend_mode != BlendMode::SrcOver
                && crate::diagnostics::supports_backdrop_blend(*blend_mode)
                && incular_painting::backdrop_stage_is_active(
                    *blur,
                    *enabled,
                    matrix.as_deref().copied(),
                    image_filter.as_deref(),
                ) =>
            {
                // Its child and the filtered backdrop already form a single
                // isolated result. Opacity belongs to that restore, not an
                // extra layer with a different destination.
                let Ok(end) = find_effect_end(commands, index) else {
                    return false;
                };
                index = end;
                sources += 1;
            }
            PaintCommand::PushBackdropFilter {
                enabled: true,
                blend_mode: incular_painting::BlendMode::SrcOver,
                ..
            } if !backdrop_open => {
                backdrop_open = true;
                sources += 1;
            }
            PaintCommand::PopEffect if backdrop_open => backdrop_open = false,
            PaintCommand::PushTransform { .. }
            | PaintCommand::PopTransform
            | PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRectDifference { .. }
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipOval { .. }
            | PaintCommand::PushClipPath { .. }
            | PaintCommand::PopClip
            | PaintCommand::PushOpacity { .. }
            | PaintCommand::PopOpacity => {}
            _ => return false,
        }
        if sources > 1 {
            return false;
        }
        index += 1;
    }
    sources == 1 && !backdrop_open
}

pub(crate) fn find_effect_end(
    commands: &[PaintCommand],
    start: usize,
) -> Result<usize, RendererError> {
    let mut depth = 0_usize;
    for (index, command) in commands.iter().enumerate().skip(start) {
        match command {
            PaintCommand::PushBlur { .. }
            | PaintCommand::PushMorphology { .. }
            | PaintCommand::PushViewportStretch { .. }
            | PaintCommand::PushDropShadow { .. }
            | PaintCommand::PushColorFilter { .. }
            | PaintCommand::PushImageColorFilter { .. }
            | PaintCommand::PushImageOpacity { .. }
            | PaintCommand::PushCanvasLayer { .. }
            | PaintCommand::PushBlend { .. }
            | PaintCommand::PushShaderMask { .. }
            | PaintCommand::PushBackdropFilter { .. }
            | PaintCommand::PushMatrixFilter { .. }
            | PaintCommand::PushProjectiveTransform { .. } => depth += 1,
            PaintCommand::PopEffect => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok(index);
                }
            }
            _ => {}
        }
    }
    Err(RendererError::UnbalancedClipStack)
}
pub(crate) fn commands_have_effects(commands: &[PaintCommand]) -> bool {
    incular_rendering::expand_pictures(commands).any(|command| {
        matches!(
            command,
            PaintCommand::PushOpacity { .. }
                | PaintCommand::PushCanvasLayer { .. }
                | PaintCommand::PushBlur { .. }
                | PaintCommand::PushMorphology { .. }
                | PaintCommand::PushViewportStretch { .. }
                | PaintCommand::PushDropShadow { .. }
                | PaintCommand::PushColorFilter { .. }
                | PaintCommand::PushBlend { .. }
                | PaintCommand::PushShaderMask { .. }
                | PaintCommand::PushBackdropFilter { .. }
                | PaintCommand::PushMatrixFilter { .. }
                | PaintCommand::PushProjectiveTransform { .. }
        ) || matches!(command, PaintCommand::CanvasColor { color, blend_mode }
            if canvas_color_needs_layer(*color, *blend_mode))
            || matches!(command, PaintCommand::CanvasShader { filter, blend_mode, .. }
                if filter.is_some() || *blend_mode != BlendMode::SrcOver)
    })
}

pub(crate) fn canvas_color_needs_layer(color: Color, blend_mode: BlendMode) -> bool {
    !matches!(blend_mode, BlendMode::SrcOver | BlendMode::Dst)
        && !(blend_mode == BlendMode::Src && color.alpha == u8::MAX)
}

/// Whether painting `commands` reads what is already painted: a blend
/// mode that samples the destination, or an active backdrop filter.
pub(crate) fn commands_have_destination_blend(commands: &[PaintCommand]) -> bool {
    incular_rendering::expand_pictures(commands).any(|command| match command {
        PaintCommand::PushBlend { mode, .. } => mode.requires_destination_read(),
        // Source and Clear may still read the destination under a soft clip.
        PaintCommand::CanvasColor { color, blend_mode } => {
            canvas_color_needs_layer(*color, *blend_mode)
        }
        PaintCommand::CanvasShader { blend_mode, .. } => *blend_mode != BlendMode::SrcOver,
        PaintCommand::PushBackdropFilter {
            blur,
            enabled,
            matrix,
            image_filter,
            ..
        } => incular_painting::backdrop_stage_is_active(
            *blur,
            *enabled,
            matrix.as_deref().copied(),
            image_filter.as_deref(),
        ),
        _ => false,
    })
}

/// Whether a lowered batch must run on the destination-reading path.
pub(crate) fn batch_reads_destination(batch: &DrawBatch) -> bool {
    match batch {
        // A fractional clip interpolates the blended result against the
        // old destination. Multiplying just the source cannot express that
        // for fixed-function modes such as Source or Clear.
        DrawBatch::Blend {
            mode,
            clip,
            instance,
            ..
        } => {
            mode.requires_destination_read()
                || clip.soft_index() != 0
                || instance.options[3] == PRECISE_OPACITY_RESTORE
        }
        DrawBatch::Backdrop { .. } => true,
        _ => false,
    }
}

pub(crate) fn add_composition_bounds(bounds: &mut Option<Rect>, candidate: Rect) {
    if !candidate.origin.x.is_finite()
        || !candidate.origin.y.is_finite()
        || !candidate.size.width.is_finite()
        || !candidate.size.height.is_finite()
        || candidate.size.width <= 0.
        || candidate.size.height <= 0.
    {
        return;
    }
    *bounds = Some(match bounds.take() {
        Some(current) => {
            let left = current.origin.x.min(candidate.origin.x);
            let top = current.origin.y.min(candidate.origin.y);
            let right = (current.origin.x + current.size.width)
                .max(candidate.origin.x + candidate.size.width);
            let bottom = (current.origin.y + current.size.height)
                .max(candidate.origin.y + candidate.size.height);
            Rect::from_origin_size(
                Offset::new(left, top),
                Size::new(right - left, bottom - top),
            )
        }
        None => candidate,
    });
}

fn outset(rect: Rect, by: Offset) -> Rect {
    Rect::from_origin_size(
        rect.origin - by,
        Size {
            width: rect.size.width + by.x * 2.,
            height: rect.size.height + by.y * 2.,
        },
    )
}

pub(crate) fn uniform_outset(rect: Rect, by: f32) -> Rect {
    outset(rect, Offset::new(by, by))
}

/// Outward displacement performed by the path vertex shader. Ordinary
/// meshes move along their transformed contour miter; hairline meshes
/// instead carry a miter already normalized in device space.
fn path_fringe_reach(transform: Transform, scale: f32) -> Offset {
    let ([a, b, c, d], _) = physical_affine(transform, scale);
    let normalized_area = (a * d - b * c).abs().max(1e-12).sqrt();
    let reach = 0.5 * crate::geometry::MAX_FRINGE_MITER / (normalized_area * scale);
    Offset::new(a.hypot(c) * reach, b.hypot(d) * reach)
}

fn path_composition_bounds(
    path: &Path,
    stroke: Option<Stroke>,
    transform: Transform,
    scale: f32,
) -> Option<Rect> {
    let mut local = path.tight_bounds()?;
    if let Some(stroke) = stroke {
        if !stroke.width.is_finite() || stroke.width < 0. {
            return None;
        }
        let half_width_reach =
            0.5 * stroke_reach_factor(stroke.cap, stroke.join, stroke.miter_limit);
        if stroke.width == 0. {
            transform.inverse()?;
            let device_reach = half_width_reach + 0.5 * crate::geometry::MAX_FRINGE_MITER;
            return Some(uniform_outset(
                transform.transform_rect_bbox(local),
                device_reach / scale,
            ));
        }
        local = uniform_outset(local, half_width_reach * stroke.width);
    }
    Some(outset(
        transform.transform_rect_bbox(local),
        path_fringe_reach(transform, scale),
    ))
}

/// Conservative clip bounds for deciding how much of a transparent
/// destination to keep. Exact clip masks still run in wgpu lowering.
#[derive(Clone, Copy)]
enum SceneClip {
    Open,
    Empty,
    Finite(Rect),
}

impl SceneClip {
    fn push(self, command: &PaintCommand, transform: Transform) -> Option<Self> {
        let bounds = match command {
            PaintCommand::PushClip { rect } => transform.try_transform_rect_bbox(*rect),
            PaintCommand::PushClipRRect { rrect, .. } => {
                transform.try_transform_rect_bbox(rrect.rect)
            }
            PaintCommand::PushClipOval {
                rect,
                clip_transform,
                ..
            } => clip_transform
                .map_or(transform, |clip| transform.then(clip))
                .try_transform_rect_bbox(*rect),
            PaintCommand::PushClipPath { path, .. } => path
                .bounds()
                .and_then(|rect| transform.try_transform_rect_bbox(rect)),
            PaintCommand::PushClipRectDifference { .. } => return Some(self),
            _ => return None,
        };
        let bounds = bounds.filter(|rect| rect.size.width > 0. && rect.size.height > 0.);
        Some(match (self, bounds) {
            (Self::Empty, _) | (_, None) => Self::Empty,
            (Self::Open, Some(bounds)) => Self::Finite(bounds),
            (Self::Finite(previous), Some(bounds)) => {
                intersect_rect(previous, bounds).map_or(Self::Empty, Self::Finite)
            }
        })
    }
}

/// Computes a conservative logical scene scope for destination promotion. It
/// deliberately includes every visible command (and expanded blur/shadow
/// bounds), so presenting a tight target cannot omit content outside a small
/// blend group. The ordinary direct path still uses the complete surface.
pub(crate) fn display_list_composition_bounds(
    commands: &[PaintCommand],
    scale: f32,
) -> Option<Rect> {
    composition_bounds(commands, scale, false)
}

fn composition_bounds(
    commands: &[PaintCommand],
    scale: f32,
    track_backdrop_clips: bool,
) -> Option<Rect> {
    let mut transforms = vec![Transform::IDENTITY];
    let mut clips = Vec::new();
    let mut bounds = None;
    for command in incular_rendering::expand_pictures(commands) {
        let transform = *transforms.last().expect("root transform");
        if track_backdrop_clips {
            if matches!(command, PaintCommand::PopClip) {
                clips.pop();
            } else if let Some(clip) = clips
                .last()
                .copied()
                .unwrap_or(SceneClip::Open)
                .push(command, transform)
            {
                clips.push(clip);
            }
        }
        match command {
            // `expand_pictures` yields each shared picture's commands.
            PaintCommand::Picture { .. } => {}
            PaintCommand::CanvasColor { .. } | PaintCommand::CanvasShader { .. } => return None,
            PaintCommand::Rect { rect, .. } | PaintCommand::CanvasRect { rect, .. } => {
                let world = transform.transform_rect_bbox(*rect);
                let candidate = if !transform.is_translation() {
                    outset(world, path_fringe_reach(transform, scale))
                } else if !device_pixel_aligned(world, scale) {
                    uniform_outset(world, 1. / scale)
                } else {
                    world
                };
                add_composition_bounds(&mut bounds, candidate);
            }
            PaintCommand::Image {
                destination,
                is_anti_alias,
                ..
            } => {
                let world = transform.transform_rect_bbox(*destination);
                let bounds_with_coverage = if *is_anti_alias {
                    uniform_outset(world, 1. / scale)
                } else {
                    world
                };
                add_composition_bounds(&mut bounds, bounds_with_coverage);
            }
            PaintCommand::ClipBacking { bounds: local, .. } => {
                let world = transform.transform_rect_bbox(*local);
                add_composition_bounds(&mut bounds, uniform_outset(world, 1. / scale));
            }
            PaintCommand::HardEdgeRect { rect, .. }
            | PaintCommand::TintedAtlasSprite {
                destination: rect, ..
            }
            | PaintCommand::LayerImage {
                destination: rect, ..
            } => add_composition_bounds(&mut bounds, transform.transform_rect_bbox(*rect)),
            PaintCommand::RRect { rrect, .. } | PaintCommand::Border { rrect, .. } => {
                // The analytic quad extends one pixel along each transformed
                // basis vector, at most two pixels along a world axis.
                let world = transform.transform_rect_bbox(rrect.rect);
                add_composition_bounds(&mut bounds, uniform_outset(world, 2. / scale));
            }
            PaintCommand::SolidVertices { vertices, .. }
            | PaintCommand::ColoredVertices { vertices, .. }
            | PaintCommand::GradientVertices { vertices, .. } => {
                add_composition_bounds(
                    &mut bounds,
                    transform.transform_rect_bbox(vertices.bounds()),
                );
            }
            PaintCommand::FillPath { path, .. } => {
                if let Some(candidate) = path_composition_bounds(path, None, transform, scale) {
                    add_composition_bounds(&mut bounds, candidate);
                }
            }
            PaintCommand::StrokePath { path, stroke, .. } => {
                if let Some(candidate) =
                    path_composition_bounds(path, Some(*stroke), transform, scale)
                {
                    add_composition_bounds(&mut bounds, candidate);
                }
            }
            PaintCommand::HardEdgePath { path, stroke, .. }
            | PaintCommand::FilteredPath { path, stroke, .. } => {
                if let Some(candidate) = path_composition_bounds(path, *stroke, transform, scale) {
                    add_composition_bounds(&mut bounds, candidate);
                }
            }
            PaintCommand::GlyphRun { run, .. } | PaintCommand::ClearGlyphRun { run } => {
                if let Some((left, top, right, bottom)) = run
                    .glyphs
                    .iter()
                    .map(|glyph| {
                        let x = run.origin.x + glyph.offset.x;
                        let y = run.origin.y - glyph.offset.y;
                        let end = x + glyph.advance;
                        (x.min(end), y, x.max(end), y)
                    })
                    .reduce(|(left, top, right, bottom), (l, t, r, b)| {
                        (left.min(l), top.min(t), right.max(r), bottom.max(b))
                    })
                {
                    let pens = Rect::from_origin_size(
                        Offset::new(left, top),
                        Size::new(right - left, bottom - top),
                    );
                    let pad = run.font_size.abs() * 2. + 1. / scale;
                    let candidate = transform.transform_rect_bbox(uniform_outset(pens, pad));
                    add_composition_bounds(&mut bounds, candidate);
                }
            }
            // Effect bounds emitted by LayerTree are already in the current
            // world coordinate space. Expand only the effects that can paint
            // outside their source rectangle.
            PaintCommand::PushOpacity { bounds: rect, .. }
            | PaintCommand::PushColorFilter { bounds: rect, .. }
            | PaintCommand::PushBlend { bounds: rect, .. } => {
                add_composition_bounds(&mut bounds, *rect);
            }
            PaintCommand::PushBlur {
                bounds: rect, blur, placement, ..
            } => {
                let blur = placement.as_deref().map_or(*blur, |p| blur.projected_support(*p));
                add_composition_bounds(&mut bounds, blur_bounds(*rect, blur.sigma_x, blur.sigma_y))
            }
            PaintCommand::PushMorphology {
                filter,
                stage,
                projection,
                bounds: rect,
                ..
            } => {
                let bounds_in_grid = filter.visual_bounds(*rect, *stage);
                let candidate = projection
                    .as_ref()
                    .and_then(|p| p.try_transform_rect_bbox(bounds_in_grid))
                    .unwrap_or(bounds_in_grid);
                add_composition_bounds(&mut bounds, candidate);
            }
            PaintCommand::PushViewportStretch {
                bounds: rect,
                projection,
                ..
            } => {
                if let Some(candidate) = projection.try_transform_rect_bbox(*rect) {
                    add_composition_bounds(&mut bounds, candidate);
                }
            }
            PaintCommand::PushDropShadow {
                bounds: rect,
                shadow,
                ..
            } => add_composition_bounds(
                &mut bounds,
                drop_shadow_bounds(*rect, shadow.offset, shadow.sigma_x, shadow.sigma_y),
            ),
            PaintCommand::PushShaderMask { bounds: rect, .. } => {
                add_composition_bounds(&mut bounds, *rect);
            }
            PaintCommand::PushMatrixFilter {
                filtered_bounds, ..
            } => add_composition_bounds(&mut bounds, *filtered_bounds),
            PaintCommand::PushProjectiveTransform {
                projected_bounds, ..
            } => add_composition_bounds(&mut bounds, *projected_bounds),
            PaintCommand::PushBackdropFilter {
                bounds: rect,
                blur,
                enabled,
                matrix,
                image_filter,
                ..
            } => {
                let rect = if track_backdrop_clips
                    && incular_painting::backdrop_stage_is_active(
                        *blur,
                        *enabled,
                        matrix.as_deref().copied(),
                        image_filter.as_deref(),
                    ) {
                    // A filter can write the whole receiving clip even where
                    // it has no child picture or previous opaque paint.
                    match clips.last().copied().unwrap_or(SceneClip::Open) {
                        SceneClip::Open => return None,
                        SceneClip::Empty => continue,
                        SceneClip::Finite(receiving) => receiving,
                    }
                } else {
                    *rect
                };
                let candidate = if *enabled {
                    let (sigma_x, sigma_y) = image_filter
                        .as_deref()
                        .map_or((blur.sigma_x, blur.sigma_y), backdrop_filter_blur_reach);
                    blur_bounds(rect, sigma_x, sigma_y)
                } else {
                    rect
                };
                add_composition_bounds(&mut bounds, candidate);
            }
            PaintCommand::PushCanvasLayer { paint, .. }
                if paint
                    .color_filter
                    .is_some_and(|filter| filter.apply([0.; 4])[3] > 0.) =>
            {
                return None;
            }
            PaintCommand::PushCanvasLayer {
                bounds: Some(rect), ..
            } => {
                add_composition_bounds(&mut bounds, transform.transform_rect_bbox(*rect));
            }
            PaintCommand::PushCanvasLayer { bounds: None, .. } => {}
            PaintCommand::PushTransform { transform: local } => {
                transforms.push(transform.then(*local));
            }
            PaintCommand::PopTransform => {
                if transforms.len() > 1 {
                    transforms.pop();
                }
            }
            PaintCommand::PushClip { .. }
            | PaintCommand::PushClipRectDifference { .. }
            | PaintCommand::PushSurfacePartition { .. }
            | PaintCommand::PopSurfacePartition
            // Frames that move slots never promote a destination group.
            | PaintCommand::PushSlot { .. }
            | PaintCommand::PopSlot
            | PaintCommand::PushClipRRect { .. }
            | PaintCommand::PushClipOval { .. }
            | PaintCommand::PushClipPath { .. }
            | PaintCommand::PopClip
            | PaintCommand::PopOpacity
            | PaintCommand::PushImageColorFilter { .. }
            | PaintCommand::PushImageOpacity { .. }
            | PaintCommand::PopEffect => {}
        }
    }
    bounds
}

pub(crate) fn destination_composition_scope(
    list: &DisplayList,
    scale: f32,
    surface_width: u32,
    surface_height: u32,
) -> (Offset, u32, u32) {
    let full = Rect::from_origin_size(
        Offset::ZERO,
        Size::new(surface_width as f32 / scale, surface_height as f32 / scale),
    );
    let commands = list.commands();
    let track_backdrop_clips = commands
        .iter()
        .any(|op| matches!(op, PaintCommand::PushBackdropFilter { enabled: true, .. }));
    let scope = composition_bounds(commands, scale, track_backdrop_clips)
        .and_then(|bounds| intersect_rect(bounds, full))
        .unwrap_or(full);
    let left = (scope.origin.x * scale).floor().max(0.) as u32;
    let top = (scope.origin.y * scale).floor().max(0.) as u32;
    let right = ((scope.origin.x + scope.size.width) * scale)
        .ceil()
        .min(surface_width as f32) as u32;
    let bottom = ((scope.origin.y + scope.size.height) * scale)
        .ceil()
        .min(surface_height as f32) as u32;
    if right <= left || bottom <= top {
        return (Offset::ZERO, surface_width.max(1), surface_height.max(1));
    }
    (
        Offset::new(left as f32 / scale, top as f32 / scale),
        right - left,
        bottom - top,
    )
}

pub(crate) fn translated_rect(rect: Rect, offset: Offset) -> Rect {
    Rect::from_origin_size(rect.origin + offset, rect.size)
}
pub(crate) fn intersect_rect(a: Rect, b: Rect) -> Option<Rect> {
    let left = a.origin.x.max(b.origin.x);
    let top = a.origin.y.max(b.origin.y);
    let right = (a.origin.x + a.size.width).min(b.origin.x + b.size.width);
    let bottom = (a.origin.y + a.size.height).min(b.origin.y + b.size.height);
    (right > left && bottom > top).then(|| {
        Rect::from_origin_size(
            Offset::new(left, top),
            Size::new(right - left, bottom - top),
        )
    })
}
/// The scissor rectangle `clip` leaves of a `width` x `height` target, as
/// `[x, y, width, height]` in device pixels; `None` when it shows no pixel.
pub(crate) fn scissor_rect(
    clip: ClipState,
    width: u32,
    height: u32,
    scale: f32,
) -> Option<[u32; 4]> {
    let clip = match clip {
        ClipState::Rect(clip) => clip,
        ClipState::Stencil {
            rect: Some(clip), ..
        } => clip,
        ClipState::Empty => return None,
        ClipState::Unbounded | ClipState::Stencil { rect: None, .. } => {
            return Some([0, 0, width, height]);
        }
    };
    let x0 = (clip.rect.origin.x * scale).floor().max(0.) as u32;
    let y0 = (clip.rect.origin.y * scale).floor().max(0.) as u32;
    let x1 = ((clip.rect.origin.x + clip.rect.size.width) * scale)
        .ceil()
        .max(0.) as u32;
    let y1 = ((clip.rect.origin.y + clip.rect.size.height) * scale)
        .ceil()
        .max(0.) as u32;
    let x0 = x0.min(width);
    let y0 = y0.min(height);
    let scissor_width = x1.min(width).saturating_sub(x0);
    let scissor_height = y1.min(height).saturating_sub(y0);
    if scissor_width == 0 || scissor_height == 0 {
        return None;
    }
    Some([x0, y0, scissor_width, scissor_height])
}
pub(crate) fn normalized_scale(scale: f64) -> f32 {
    if scale.is_finite() && scale > 0. {
        scale as f32
    } else {
        1.
    }
}
pub(crate) fn physical_debug_size(bounds: Rect, scale: f32) -> (u32, u32) {
    (
        (bounds.size.width.max(0.) * scale).ceil() as u32,
        (bounds.size.height.max(0.) * scale).ceil() as u32,
    )
}
pub(crate) fn us_since(started: incular_core::time::Instant) -> u32 {
    started.elapsed().as_micros().try_into().unwrap_or(u32::MAX)
}
pub(crate) fn clamp_i16(value: i32) -> i16 {
    value.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

/// The blur reach of a general backdrop filter: the sigmas of its blur
/// stages summed per axis, a conservative bound for a chain.
pub(crate) fn backdrop_filter_blur_reach(filter: &incular_painting::ImageFilter) -> (f32, f32) {
    filter
        .stages()
        .iter()
        .fold((0., 0.), |(x, y), stage| match stage {
            incular_painting::ImageFilter::Blur(blur) => (x + blur.sigma_x, y + blur.sigma_y),
            _ => (x, y),
        })
}

#[cfg(test)]
pub(crate) fn destination_hairline_fixture(path: Arc<Path>, transform: Transform) -> DisplayList {
    let mut line = DisplayList::new();
    let line_bounds = path.tight_bounds().expect("line bounds");
    line.push(PaintCommand::StrokePath {
        path,
        brush: Brush::Solid(Color::WHITE),
        stroke: Stroke {
            width: 0.,
            ..Stroke::default()
        },
    });

    let blend_rect = Rect::from_origin_size(Offset::new(4., 4.), Size::new(4., 4.));
    let mut square = DisplayList::new();
    square.push(PaintCommand::Rect {
        rect: blend_rect,
        color: Color::WHITE,
    });
    let mut tree = incular_rendering::LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let transformed = tree.create_transform(transform);
    let line_picture = tree.create_picture(line, line_bounds);
    let blend = tree.create_blend(BlendMode::Multiply);
    let blend_picture = tree.create_picture(square, blend_rect);
    tree.set_children(transformed, vec![line_picture]);
    tree.set_children(blend, vec![blend_picture]);
    tree.set_children(root, vec![transformed, blend]);
    tree.set_root(root);
    tree.flatten()
}

#[cfg(test)]
mod destination_scope_tests {
    use super::*;

    #[test]
    fn active_backdrop_uses_the_full_target_only_without_a_finite_clip() {
        let marker = Rect::from_origin_size(Offset::new(8., 12.), Size::new(4., 5.));
        let small = (marker.origin, 4, 5);
        let full = (Offset::ZERO, 40, 32);
        let layer = incular_painting::LayerId::canvas_group(0);
        let new_backdrop = |enabled| PaintCommand::PushBackdropFilter {
            layer,
            blur: GaussianBlur::uniform(1.),
            blend_mode: BlendMode::Src,
            enabled,
            stage: None,
            matrix: None,
            image_filter: None,
            backdrop_key: None,
            generation: 0,
            bounds: marker,
        };
        for (before, after, enabled, expected) in [
            (vec![], vec![], true, full),
            (vec![], vec![], false, small),
            (
                vec![PaintCommand::PushClip { rect: marker }],
                vec![PaintCommand::PopClip],
                false,
                small,
            ),
            (
                vec![PaintCommand::PushClipRectDifference {
                    rect: marker,
                    is_anti_alias: false,
                }],
                vec![PaintCommand::PopClip],
                true,
                full,
            ),
            (
                vec![
                    PaintCommand::PushClip { rect: marker },
                    PaintCommand::PopClip,
                ],
                vec![],
                true,
                full,
            ),
        ] {
            let mut list = DisplayList::new();
            list.push(PaintCommand::PushOpacity {
                layer,
                alpha: 0.5,
                generation: 0,
                bounds: marker,
            });
            for op in before {
                list.push(op);
            }
            list.push(new_backdrop(enabled));
            list.push(PaintCommand::PopEffect);
            for op in after {
                list.push(op);
            }
            list.push(PaintCommand::PopOpacity);
            assert_eq!(
                find_opacity_end(list.commands(), 0).unwrap().1,
                expected == full
            );
            assert_eq!(destination_composition_scope(&list, 1., 40, 32), expected);
        }
        let mut clipped = DisplayList::new();
        clipped.push(PaintCommand::PushClip { rect: marker });
        clipped.push(new_backdrop(true));
        clipped.push(PaintCommand::PopEffect);
        clipped.push(PaintCommand::PopClip);
        let (origin, width, height) = destination_composition_scope(&clipped, 1., 40, 32);
        assert_ne!((origin, width, height), full);
        assert!(width >= 4 && height >= 5);
    }

    #[test]
    fn backdrop_receiving_bounds_intersect_transformed_clips_and_unwind() {
        let rect = |x, y, w, h| Rect::from_origin_size(Offset::new(x, y), Size::new(w, h));
        let stage = PaintCommand::PushBackdropFilter {
            layer: incular_painting::LayerId::canvas_group(0),
            blur: GaussianBlur::uniform(0.),
            blend_mode: BlendMode::SrcOver,
            enabled: true,
            stage: None,
            matrix: None,
            image_filter: Some(Arc::new(incular_painting::ImageFilter::color(
                incular_painting::ColorFilter::mode(Color::WHITE, BlendMode::Src).unwrap(),
            ))),
            backdrop_key: None,
            generation: 0,
            bounds: rect(0., 0., 0., 0.),
        };
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushClip {
            rect: rect(3., 3., 10., 10.),
        });
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(5., 6.)),
        });
        list.push(PaintCommand::PushClipOval {
            rect: rect(0., 0., 10., 7.),
            coverage: incular_painting::ClipCoverage::AntiAlias,
            isolation: None,
            clip_transform: Some(Transform::translation(Offset::new(2., -2.))),
        });
        list.push(PaintCommand::PushClipRectDifference {
            rect: rect(3., 1., 2., 2.),
            is_anti_alias: false,
        });
        list.push(stage.clone());
        list.push(PaintCommand::PopEffect);
        list.push(PaintCommand::PopClip);
        list.push(PaintCommand::PopClip);
        list.push(PaintCommand::PopTransform);
        list.push(PaintCommand::PopClip);
        assert_eq!(
            destination_composition_scope(&list, 1., 40, 32),
            (Offset::new(7., 4.), 6, 7)
        );

        list.push(stage);
        list.push(PaintCommand::PopEffect);
        assert_eq!(
            destination_composition_scope(&list, 1., 40, 32),
            (Offset::ZERO, 40, 32)
        );
    }

    #[test]
    fn transparent_destination_scope_keeps_a_scaled_hairline_outside_a_blend_group() {
        let mut path = Path::builder();
        path.move_to(Offset::new(8., 8.))
            .line_to(Offset::new(24., 8.));
        let list = destination_hairline_fixture(Arc::new(path.build()), Transform::scale(2.));

        assert!(commands_have_destination_blend(list.commands()));
        for scale in [1., 2.] {
            let side = (64. * scale) as u32;
            let (origin, width, height) = destination_composition_scope(&list, scale, side, side);
            assert_eq!(origin, Offset::new(4., 4.));
            assert_eq!(
                (width, height),
                ((44. * scale + 4.) as u32, (12. * scale + 4.) as u32)
            );
        }
    }

    #[test]
    fn destination_scope_uses_nested_affines_in_draw_order_and_restores_after_pop() {
        let positioned = Transform::translation(Offset::new(30., 20.));
        let rotated_and_scaled = Transform::from_coefficients([0., 2., -3., 0., 0., 0.]);
        let rect = |x, y, w, h| PaintCommand::HardEdgeRect {
            rect: Rect::from_origin_size(Offset::new(x, y), Size::new(w, h)),
            color: Color::WHITE,
        };
        let commands = [
            PaintCommand::PushTransform {
                transform: positioned,
            },
            PaintCommand::PushTransform {
                transform: rotated_and_scaled,
            },
            // (1..5, 2..7) maps to (9..24, 22..30).
            rect(1., 2., 4., 5.),
            PaintCommand::PopTransform,
            PaintCommand::PopTransform,
            rect(35., 2., 2., 2.),
        ];
        assert_eq!(
            display_list_composition_bounds(&commands, 1.),
            Some(Rect::from_origin_size(
                Offset::new(9., 2.),
                Size::new(28., 28.)
            ))
        );
    }
}

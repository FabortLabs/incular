//! Save-layer image filters use the same placements and filter stages as an
//! ImageFiltered subtree. Only filtered Canvas restores construct this short
//! transient tree; no retained widget or default paint path is changed.
use super::incular_painting::{
    DisplayList, ImageFilter, LayerId, LayerTree, PaintCommand, create_image_filter_stage,
};
use crate::RendererError;
use incular_core::{Color, Rect, Transform};

pub(super) fn colors_transparent(filter: &ImageFilter) -> bool {
    match filter {
        ImageFilter::Color(filter) => filter.apply([0.; 4])[3] > 0.,
        ImageFilter::Compose { outer, inner } => {
            colors_transparent(inner) || colors_transparent(outer)
        }
        _ => false,
    }
}

/// An ordinary analytic rectangle's exact geometric coverage fits the pixel
/// grid rounded around its bounds. Avoid adding a second logical fringe to
/// those sources: a different snapshot origin can change fractional GPU
/// interpolation by a byte. Other commands keep the conservative renderer
/// composition bounds (hairlines, paths, effect groups and shader floods).
pub(super) fn source_bounds(commands: &[PaintCommand], scale: f32) -> Option<Rect> {
    let mut exact = None;
    for command in commands {
        let rect = match command {
            PaintCommand::Rect { rect, .. }
            | PaintCommand::CanvasRect { rect, .. }
            | PaintCommand::HardEdgeRect { rect, .. } => *rect,
            _ => return crate::compositor::display_list_composition_bounds(commands, scale),
        };
        crate::compositor::add_composition_bounds(&mut exact, rect);
    }
    exact
}

pub(super) struct CanvasFilterScene {
    pub commands: Vec<PaintCommand>,
    pub bounds: Rect,
    pub isolates_source: bool,
}

/// The content is an opaque placeholder only while computing the stage tree.
/// Replace that picture before lowering; the actual commands, which can
/// contain other Canvas layers or retained pictures, keep their identities.
/// Generated stage IDs live in the renderer's per-submission scratch range.
pub(super) fn compile(
    commands: &[PaintCommand],
    filter: &ImageFilter,
    source_bounds: Rect,
    placement: Transform,
    scale: f32,
    mut allocate: impl FnMut() -> LayerId,
) -> Result<Option<CanvasFilterScene>, RendererError> {
    let mut tree = LayerTree::new();
    let mut marker = DisplayList::default();
    marker.push(PaintCommand::Rect {
        rect: source_bounds,
        color: Color::WHITE,
    });
    let mut child = tree.create_picture(marker, source_bounds);
    for stage in filter.stages() {
        let layer = create_image_filter_stage(&mut tree, &stage);
        tree.set_children(layer, [child]);
        child = layer;
    }
    let root = tree.create_transform(placement);
    tree.set_children(root, [child]);
    tree.set_root(root);
    let list = tree.flatten();
    let Some(bounds) = tree.scene_bounds() else {
        return Ok(None);
    };
    let mut lowered = Vec::with_capacity(list.commands().len() + commands.len());
    let mut replaced = false;
    let mut isolates_source = false;
    for command in list.commands() {
        if matches!(command, PaintCommand::Picture { .. }) {
            if replaced {
                return Err(RendererError::InvalidCanvasFilterSource);
            }
            replaced = true;
            lowered.extend_from_slice(commands);
            continue;
        }
        isolates_source |= match command {
            PaintCommand::PushBlur { blur, .. } => {
                blur.sigma_x > f32::EPSILON || blur.sigma_y > f32::EPSILON
            }
            PaintCommand::PushMorphology {
                filter,
                stage,
                projection,
                ..
            } => {
                let radii = filter.mapped_radii(**stage);
                projection.is_some()
                    || (radii.x * scale).round() > 0.
                    || (radii.y * scale).round() > 0.
            }
            PaintCommand::PushColorFilter { filter, .. } => !filter.is_identity(),
            PaintCommand::PushMatrixFilter { .. } => true,
            _ => false,
        };
        let mut command = command.clone();
        match &mut command {
            PaintCommand::PushBlur {
                layer, generation, ..
            }
            | PaintCommand::PushMorphology {
                layer, generation, ..
            }
            | PaintCommand::PushColorFilter {
                layer, generation, ..
            }
            | PaintCommand::PushMatrixFilter {
                layer, generation, ..
            } => {
                *layer = allocate();
                // Scratch IDs are retired after submission; never reuse a
                // filter's transient source across frames or another Canvas.
                *generation = 0;
            }
            _ => {}
        }
        lowered.push(command);
    }
    if !replaced {
        return Err(RendererError::InvalidCanvasFilterSource);
    }
    Ok(Some(CanvasFilterScene {
        commands: lowered,
        bounds,
        isolates_source,
    }))
}

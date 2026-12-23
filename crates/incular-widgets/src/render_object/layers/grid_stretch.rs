//! Sparse retained effects for automatic two-axis overscroll stretching.

use super::{
    Axis, Clip, CoreTransform, LayerAttachment, LayerId, LayerTree, Offset, Rc, Rect, RefCell,
    RenderLayers, Size, shape_clip_coverage,
};

#[derive(Clone, Copy, Debug)]
pub(crate) enum GridStretchPaint {
    Shader(Axis, f32),
    Matrix(CoreTransform),
}

#[derive(Debug)]
pub(super) enum ScrollStretchLayers {
    Single(LayerId),
    Grid(RefCell<GridStretchLayers>),
}

#[derive(Debug)]
pub(super) struct GridStretchLayers {
    /// A grid with Clip::None normally attaches its cells directly to root.
    /// An active effect needs a group, but the idle grid doesn't allocate one.
    pub(super) direct_content: Option<LayerId>,
    axes: [Option<GridStretchAxis>; 2],
    horizontal_glow: bool,
}

#[derive(Debug)]
struct GridStretchAxis {
    effect: LayerId,
    shader: bool,
    clip: Option<LayerId>,
}

impl GridStretchAxis {
    fn remove(self, compositor: &mut LayerTree) {
        if let Some(clip) = self.clip {
            compositor.remove(clip);
        }
        compositor.remove(self.effect);
    }
}

pub(super) fn attach_without_displacing(
    compositor: &mut LayerTree,
    parent: LayerId,
    child: LayerId,
) {
    let (_, existing) = compositor.layer(parent).expect("live grid layer");
    if !existing.contains(&child) {
        let mut together = existing.to_vec();
        together.push(child);
        compositor.set_children(parent, together);
    }
}

impl GridStretchLayers {
    pub(super) fn remove_owned(&mut self, compositor: &mut LayerTree) {
        for axis in std::mem::take(&mut self.axes).into_iter().flatten() {
            axis.remove(compositor);
        }
        if let Some(group) = self.direct_content.take() {
            compositor.remove(group);
        }
    }
}

impl RenderLayers {
    pub(super) fn single_scroll_stretch(&self) -> Option<LayerId> {
        match self.scroll_stretch.as_deref()? {
            ScrollStretchLayers::Single(layer) => Some(*layer),
            ScrollStretchLayers::Grid(_) => None,
        }
    }

    pub(super) fn grid_stretch(&self) -> Option<&RefCell<GridStretchLayers>> {
        match self.scroll_stretch.as_deref()? {
            ScrollStretchLayers::Grid(grid) => Some(grid),
            ScrollStretchLayers::Single(_) => None,
        }
    }

    pub(crate) fn grid_matrix_content_transform(
        &self,
        compositor: &LayerTree,
    ) -> Option<CoreTransform> {
        let grid = self.grid_stretch()?.borrow();
        let mut matrices = grid.axes.iter().rev().flatten().filter_map(|axis| {
            let (incular_rendering::LayerKind::Transform { transform, .. }, _) =
                compositor.layer(axis.effect)?
            else {
                return None;
            };
            Some(*transform)
        });
        let outer = matrices.next()?;
        Some(matrices.fold(outer, CoreTransform::then))
    }

    fn grid_content_stage(&self, grid: &GridStretchLayers) -> LayerId {
        match &self.attachment {
            LayerAttachment::Clip {
                clip,
                content,
                overflow_active,
                ..
            } => {
                if overflow_active.get().unwrap_or(true) {
                    *clip
                } else {
                    *content
                }
            }
            LayerAttachment::Direct => grid.direct_content.expect("active unclipped grid"),
            _ => unreachable!("a grid uses direct or clipped layer attachment"),
        }
    }

    pub(super) fn attach_grid_stretch(&self, compositor: &mut LayerTree, grid: &GridStretchLayers) {
        let mut parent = self.root;
        let stage = self.grid_content_stage(grid);
        // The inner horizontal glow is part of the content affected by
        // the outer vertical stretch. A vertical glow still paints on top.
        let inner_glow = self
            .picture
            .filter(|_| grid.horizontal_glow && grid.axes[1].is_some());
        let mut parents = Vec::with_capacity(4);
        // Flutter wraps the horizontal scrollable in the vertical one.
        for axis in grid.axes.iter().rev().flatten() {
            for layer in axis.clip.into_iter().chain(Some(axis.effect)) {
                // Attach a new stage before moving retained children to it:
                // leader links must not observe a spurious detachment.
                attach_without_displacing(compositor, parent, layer);
                parents.push((parent, layer));
                parent = layer;
            }
        }
        if parent != self.root {
            compositor.set_children(
                parent,
                std::iter::once(stage)
                    .chain(inner_glow)
                    .collect::<super::LayerList>(),
            );
        } else {
            attach_without_displacing(compositor, self.root, stage);
        }
        for &(parent, stage) in parents.iter().rev() {
            if parent != self.root {
                compositor.set_children(parent, [stage]);
            }
        }
        let top = parents.first().map_or(stage, |&(_, top)| top);
        compositor.set_children(
            self.root,
            std::iter::once(top)
                .chain(self.picture.filter(|picture| Some(*picture) != inner_glow))
                .chain(self.debug_foreground_picture())
                .collect::<super::LayerList>(),
        );
    }

    pub(crate) fn update_grid_stretch(
        &mut self,
        compositor: &mut LayerTree,
        size: Size,
        samples: [Option<(GridStretchPaint, Clip)>; 2],
        horizontal_glow: bool,
    ) -> bool {
        let empty = samples.iter().all(Option::is_none);
        if self.grid_stretch().is_none() {
            if empty {
                return false;
            }
            let direct_content = matches!(self.attachment, LayerAttachment::Direct).then(|| {
                let children = compositor.layer(self.root).expect("live grid root").1;
                let content: Vec<_> = children
                    .iter()
                    .copied()
                    .filter(|child| {
                        Some(*child) != self.picture
                            && Some(*child) != self.debug_foreground_picture()
                    })
                    .collect();
                let group = compositor.create_transform(CoreTransform::IDENTITY);
                attach_without_displacing(compositor, self.root, group);
                compositor.set_children(group, content);
                group
            });
            self.scroll_stretch = Some(Rc::new(ScrollStretchLayers::Grid(RefCell::new(
                GridStretchLayers {
                    direct_content,
                    axes: [None, None],
                    horizontal_glow,
                },
            ))));
        }
        let mut grid = self.grid_stretch().expect("initialized").borrow_mut();
        let mut changed = false;
        let mut reattach =
            std::mem::replace(&mut grid.horizontal_glow, horizontal_glow) != horizontal_glow;
        let mut retired = [None, None];
        let mut retired_clips = [None, None];
        for (index, (state, sample)) in grid.axes.iter_mut().zip(samples).enumerate() {
            let Some((paint, mode)) = sample else {
                retired[index] = state.take();
                reattach |= retired[index].is_some();
                continue;
            };
            let shader = matches!(paint, GridStretchPaint::Shader(..));
            if state.as_ref().is_none_or(|state| state.shader != shader) {
                let effect = match paint {
                    GridStretchPaint::Shader(axis, strength) => {
                        compositor.create_viewport_stretch(axis, strength)
                    }
                    GridStretchPaint::Matrix(transform) => compositor.create_transform(transform),
                };
                retired[index] = state.replace(GridStretchAxis {
                    effect,
                    shader,
                    clip: None,
                });
                reattach = true;
            }
            let state = state.as_mut().expect("live stretch");
            changed |= match paint {
                GridStretchPaint::Shader(axis, strength) => {
                    compositor.update_viewport_stretch(state.effect, axis, strength, size)
                }
                GridStretchPaint::Matrix(transform) => {
                    let transform_changed = compositor.update_transform(state.effect, transform);
                    let sampling_changed = compositor.update_transform_sampling(
                        state.effect,
                        Some(incular_rendering::FilterQuality::Medium.matrix_sampling()),
                    );
                    transform_changed || sampling_changed
                }
            };
            if mode == Clip::None {
                retired_clips[index] = state.clip.take();
                reattach |= retired_clips[index].is_some();
            } else {
                let rect = Rect::from_origin_size(Offset::ZERO, size);
                let coverage = shape_clip_coverage(mode);
                if let Some(clip) = state.clip {
                    changed |= compositor.update_clip(clip, rect);
                    changed |= compositor.update_clip_rect_coverage(clip, coverage);
                } else {
                    state.clip = Some(compositor.create_clip_rect_with_coverage(rect, coverage));
                    reattach = true;
                }
            }
        }
        if reattach {
            self.attach_grid_stretch(compositor, &grid);
        }
        for axis in retired.into_iter().flatten() {
            axis.remove(compositor);
        }
        for clip in retired_clips.into_iter().flatten() {
            compositor.remove(clip);
        }
        if empty {
            if let Some(group) = grid.direct_content.take() {
                let mut children = compositor
                    .layer(group)
                    .expect("live grid content")
                    .1
                    .to_vec();
                children.extend(self.picture);
                children.extend(self.debug_foreground_picture());
                compositor.set_children(self.root, children);
                compositor.remove(group);
            }
            drop(grid);
            self.scroll_stretch = None;
        }
        changed || reattach
    }
}

//! Isolated filter stages around one retained subtree, in source order.

use incular_rendering::{
    BlurProfile, GaussianBlur, ImageFilter, LayerId, LayerTree, Morphology, MorphologyOp, TileMode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StageKind {
    Blur,
    Matrix,
    Morphology,
    Color,
}

impl StageKind {
    fn of(filter: &ImageFilter) -> Self {
        match filter {
            ImageFilter::Blur(_) | ImageFilter::SampledBlur(_) => Self::Blur,
            ImageFilter::Matrix(_) | ImageFilter::SampledMatrix { .. } => Self::Matrix,
            ImageFilter::Dilate { .. } | ImageFilter::Erode { .. } => Self::Morphology,
            ImageFilter::Color(_) => Self::Color,
            ImageFilter::Compose { .. } => unreachable!("compositions are flattened"),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct ImageFilterLayers {
    stages: Vec<(StageKind, LayerId)>,
}

impl ImageFilterLayers {
    pub(super) fn inner(&self) -> Option<LayerId> {
        self.stages.first().map(|(_, layer)| *layer)
    }
    pub(super) fn outer(&self) -> Option<LayerId> {
        self.stages.last().map(|(_, layer)| *layer)
    }
    pub(super) fn ids(&self) -> impl Iterator<Item = LayerId> + '_ {
        self.stages.iter().map(|(_, layer)| *layer)
    }

    /// Keep compatible layer IDs, change only effect parameters where
    /// possible, and rebuild the chain around the same mounted content.
    pub(super) fn reconcile(
        &mut self,
        tree: &mut LayerTree,
        root: LayerId,
        filters: &[ImageFilter],
    ) {
        let keep = self
            .stages
            .iter()
            .zip(filters)
            .take_while(|((kind, _), filter)| *kind == StageKind::of(filter))
            .count();
        for ((_, layer), filter) in self.stages.iter().take(keep).zip(filters) {
            configure(tree, *layer, filter);
        }
        if keep == self.stages.len() && keep == filters.len() {
            return;
        }

        let content = tree
            .layer(self.inner().unwrap_or(root))
            .expect("retained filter source layer")
            .1
            .to_vec();
        let retired = self.stages.split_off(keep);
        for filter in &filters[keep..] {
            self.stages
                .push((StageKind::of(filter), create(tree, filter)));
        }
        self.attach(tree, root, &content);
        for (_, layer) in retired {
            tree.remove(layer);
        }
    }

    pub(super) fn attach(&self, tree: &mut LayerTree, root: LayerId, content: &[LayerId]) {
        let mut parent = root;
        for (_, stage) in self.stages.iter().rev() {
            tree.set_children(parent, [*stage]);
            parent = *stage;
        }
        tree.set_children(parent, content);
    }
}

fn morphology(filter: &ImageFilter) -> Morphology {
    match filter {
        ImageFilter::Dilate { radius_x, radius_y } => {
            Morphology::new(MorphologyOp::Dilate, *radius_x, *radius_y)
        }
        ImageFilter::Erode { radius_x, radius_y } => {
            Morphology::new(MorphologyOp::Erode, *radius_x, *radius_y)
        }
        _ => unreachable!("not a morphology filter"),
    }
}

fn blur_settings(
    filter: &ImageFilter,
) -> (
    GaussianBlur,
    BlurProfile,
    TileMode,
    Option<incular_core::Rect>,
) {
    match filter {
        ImageFilter::Blur(blur) => (*blur, BlurProfile::CoverageMask, TileMode::Decal, None),
        ImageFilter::SampledBlur(sampled) => (
            sampled.blur,
            if sampled.tile_mode == TileMode::Decal && sampled.bounds.is_none() {
                BlurProfile::CoverageMask
            } else {
                BlurProfile::Gaussian
            },
            sampled.tile_mode,
            sampled.bounds,
        ),
        _ => unreachable!("not a blur filter"),
    }
}

fn create(tree: &mut LayerTree, filter: &ImageFilter) -> LayerId {
    match filter {
        ImageFilter::Blur(_) | ImageFilter::SampledBlur(_) => {
            let (blur, profile, mode, bounds) = blur_settings(filter);
            let layer = tree.create_blur_with_profile(blur, profile);
            tree.update_blur_tile_mode(layer, mode);
            tree.update_blur_sample_bounds(layer, bounds);
            layer
        }
        ImageFilter::Matrix(_) | ImageFilter::SampledMatrix { .. } => {
            let (matrix, quality) = filter.matrix_parts().expect("image matrix");
            let layer = tree.create_transform(matrix);
            tree.update_transform_sampling(layer, Some(quality.matrix_sampling()));
            layer
        }
        ImageFilter::Dilate { .. } | ImageFilter::Erode { .. } => {
            tree.create_morphology(morphology(filter))
        }
        ImageFilter::Color(filter) => tree.create_color_filter(*filter),
        ImageFilter::Compose { .. } => unreachable!("compositions are flattened"),
    }
}

fn configure(tree: &mut LayerTree, layer: LayerId, filter: &ImageFilter) {
    match filter {
        ImageFilter::Blur(_) | ImageFilter::SampledBlur(_) => {
            let (blur, profile, mode, bounds) = blur_settings(filter);
            tree.update_blur(layer, blur);
            tree.update_blur_profile(layer, profile);
            tree.update_blur_tile_mode(layer, mode);
            tree.update_blur_sample_bounds(layer, bounds);
        }
        ImageFilter::Matrix(_) | ImageFilter::SampledMatrix { .. } => {
            let (matrix, quality) = filter.matrix_parts().expect("image matrix");
            tree.update_transform(layer, matrix);
            tree.update_transform_sampling(layer, Some(quality.matrix_sampling()));
        }
        ImageFilter::Dilate { .. } | ImageFilter::Erode { .. } => {
            tree.update_morphology(layer, morphology(filter));
        }
        ImageFilter::Color(filter) => {
            tree.update_color_filter(layer, *filter);
        }
        ImageFilter::Compose { .. } => unreachable!("compositions are flattened"),
    }
}

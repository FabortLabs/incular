//! Isolated filter stages around one retained subtree, in source order.

use incular_rendering::{
    ImageFilter, LayerId, LayerTree, create_image_filter_stage, update_image_filter_stage,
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
            update_image_filter_stage(tree, *layer, filter);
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
            self.stages.push((
                StageKind::of(filter),
                create_image_filter_stage(tree, filter),
            ));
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

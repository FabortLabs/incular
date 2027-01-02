//! One canonical retained image-filter stage mapping, shared by widgets and
//! isolated Canvas restores.
use crate::{
    BlurProfile, GaussianBlur, ImageFilter, LayerId, LayerTree, Morphology, MorphologyOp, TileMode,
};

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

/// Creates one already-flattened image-filter stage. The caller attaches
/// its content and owns the returned ID (retained or submission-local).
#[doc(hidden)]
pub fn create_image_filter_stage(tree: &mut LayerTree, filter: &ImageFilter) -> LayerId {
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

/// Changes the parameters of an existing compatible stage without remounting
/// its source. The caller has matched the stage kind first.
#[doc(hidden)]
pub fn update_image_filter_stage(tree: &mut LayerTree, layer: LayerId, filter: &ImageFilter) {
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

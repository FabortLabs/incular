use incular_core::{Matrix4, Offset, Point64, Rect, Size, Transform};

/// Splits one retained source between its primary projection and an
/// alternate projection clipped to a band. Both passes share source pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectivePieces {
    pub primary_clip: Rect,
    pub band: Rect,
    pub band_matrix: Matrix4,
}

/// The recorded subtree is already flattened through the affine ancestor.
/// Conjugate the local projection into that coordinate system rather than
/// moving its source, so texture rasterization and composition agree.
pub(super) fn in_scene_coordinates(world: Transform, local: Matrix4) -> Option<Matrix4> {
    fn embed(transform: Transform) -> Matrix4 {
        let [a, b, c, d, tx, ty] = transform.to_kurbo().as_coeffs();
        Matrix4::from_columns([a, b, 0., 0., c, d, 0., 0., 0., 0., 1., 0., tx, ty, 0., 1.])
    }
    Some(
        embed(world)
            .multiply(local)
            .multiply(embed(world.inverse()?)),
    )
}

/// Affine-only metadata (layer links and annotations) can follow a
/// constant positive W, but never describe a behind-camera plane.
pub(super) fn visible_affine(matrix: Matrix4) -> Option<Transform> {
    (matrix.columns()[15] > 0.)
        .then(|| matrix.affine_xy_plane())
        .flatten()
}

/// The source is a flat rectangle. If it crosses the camera horizon, the
/// finite enclosing clip is the conservative bound; four divided corners
/// cannot bound that image. A wholly behind-camera source is invisible.
pub(super) fn projected_bounds(matrix: Matrix4, source: Rect, limit: Option<Rect>) -> Option<Rect> {
    let offset = source.origin;
    let size = source.size;
    if ![offset.x, offset.y, size.width, size.height]
        .into_iter()
        .all(f32::is_finite)
        || size.width <= 0.
        || size.height <= 0.
    {
        return None;
    }
    let (x0, y0) = (f64::from(offset.x), f64::from(offset.y));
    let (x1, y1) = (x0 + f64::from(size.width), y0 + f64::from(size.height));
    let corners = [
        Point64::new(x0, y0),
        Point64::new(x1, y0),
        Point64::new(x0, y1),
        Point64::new(x1, y1),
    ];
    let m = matrix.columns();
    let weights = corners.map(|p| m[3] * p.x + m[7] * p.y + m[15]);
    if !weights.into_iter().all(f64::is_finite) || weights.into_iter().all(|w| w <= 0.) {
        return None;
    }
    if weights.into_iter().any(|w| w <= 0.) {
        return limit;
    }
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for point in corners.map(|p| matrix.transform_point(p)) {
        if !point.is_finite() {
            return limit;
        }
        bounds[0] = bounds[0].min(point.x);
        bounds[1] = bounds[1].min(point.y);
        bounds[2] = bounds[2].max(point.x);
        bounds[3] = bounds[3].max(point.y);
    }
    if let Some(limit) = limit {
        let x = f64::from(limit.origin.x);
        let y = f64::from(limit.origin.y);
        bounds[0] = bounds[0].max(x);
        bounds[1] = bounds[1].max(y);
        bounds[2] = bounds[2].min(x + f64::from(limit.size.width));
        bounds[3] = bounds[3].min(y + f64::from(limit.size.height));
    }
    let [left, top, right, bottom] = bounds;
    if left >= right || top >= bottom {
        return None;
    }
    // Keep an outward bound when the projected plane is converted to
    // the compositor's f32 logical grid.
    let down = |value: f64| {
        let rounded = value as f32;
        if f64::from(rounded) > value {
            rounded.next_down()
        } else {
            rounded
        }
    };
    let up = |value: f64| {
        let rounded = value as f32;
        if f64::from(rounded) < value {
            rounded.next_up()
        } else {
            rounded
        }
    };
    let origin = [down(left), down(top)];
    let extent = [
        up(right - f64::from(origin[0])),
        up(bottom - f64::from(origin[1])),
    ];
    if !origin.into_iter().chain(extent).all(f32::is_finite) {
        return limit;
    }
    Some(Rect::from_origin_size(
        Offset::new(origin[0], origin[1]),
        Size::new(extent[0], extent[1]),
    ))
}

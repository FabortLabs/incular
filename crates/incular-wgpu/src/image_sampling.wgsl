struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) opacity: f32,
    @location(2) @interpolate(flat) source_uv: vec4<f32>,
    @location(3) @interpolate(flat) options: u32,
    @location(4) @interpolate(flat) sampling: vec2<f32>,
    @location(5) destination_uv: vec2<f32>,
    // Affine inverse rows, axis-aligned bounds, or the first two scan vertices.
    @location(6) @interpolate(flat) coverage_geometry: vec4<f32>,
    @location(7) @interpolate(flat) scan_tail: vec4<f32>,
    @location(8) @interpolate(flat) scan_slopes: vec4<f32>,
    // Pixels for the antialiased scan; destination UV for hard edges.
    @location(9) @interpolate(flat) scan_margin: f32,
    @location(10) @interpolate(flat) sample_center: vec2<f32>,
    @location(11) @interpolate(flat) sample_inverse: vec4<f32>,
};
struct ImageScan {
    first: vec4<f32>,
    last: vec4<f32>,
    slopes: vec4<f32>,
    shape: u32,
    margin: f32,
};

// The same 16.16 slope ratios used by the CPU's prepared convex quads.
// Break up the short-edge product before shifting to stay in WGSL i32.
fn image_scan_ratio(n: i32, d: i32) -> i32 {
    if d >= 8 && d < 1024 {
        let reciprocal = (1 << 22) / d;
        return n * (reciprocal >> 6) + ((n * (reciprocal & 63)) >> 6);
    }
    return (n * 65536) / d;
}

fn image_device_point(local: vec2<f32>, affine: vec4<f32>, translation: vec2<f32>) -> vec2<f32> {
    return local.x * affine.xy + local.y * affine.zw + translation;
}

fn prepare_image_scan(rect: vec4<f32>, affine: vec4<f32>, translation: vec2<f32>,
    antialias: bool) -> ImageScan {
    var result: ImageScan;
    let diagonal = rect.xy + rect.zw;
    var corners = array<vec2<f32>, 4>(
        image_device_point(rect.xy, affine, translation),
        image_device_point(vec2(diagonal.x, rect.y), affine, translation),
        image_device_point(diagonal, affine, translation),
        image_device_point(vec2(rect.x, diagonal.y), affine, translation),
    );
    var lo = corners[0];
    var hi = corners[0];
    for (var i = 0u; i < 4u; i += 1u) {
        let point = corners[i];
        // Keep all fixed slope intermediates in range. The analytic
        // polygon fallback still supports larger affine rectangles.
        if !all(abs(point) <= vec2(16384.)) { return result; }
        lo = min(lo, point);
        hi = max(hi, point);
        if antialias {
            corners[i] = vec2(floor(point.x * 256.) / 256., floor(point.y * 4. + 0.5) * 0.25);
        } else {
            corners[i] = trunc(point * 64.) / 64.;
        }
    }
    let size = ceil(hi) - floor(lo);
    if any(size > vec2(480.)) { return result; }
    let winding = cross2(corners[1] - corners[0], corners[2] - corners[1]);
    if abs(winding) < 1. { return result; }
    if winding < 0. {
        corners = array<vec2<f32>, 4>(corners[3], corners[2], corners[1], corners[0]);
    }
    var has_diagonal = false;
    let mask_stride = (u32(size.x) + 3u) & ~3u;
    var shape = 4u | select(0u, 8u, size.x > 32. || mask_stride * u32(size.y) > 1024u);
    var drift = 0.;
    var slopes = vec4<f32>(0.);
    for (var i = 0u; i < 4u; i += 1u) {
        let edge = corners[(i + 1u) % 4u] - corners[i];
        let next = corners[(i + 2u) % 4u] - corners[(i + 1u) % 4u];
        if cross2(edge, next) < 1. { return result; }
        has_diagonal = has_diagonal || all(abs(edge) >= vec2(0.25));
        let delta = select(-edge, edge, edge.y > 0.);
        let dy = i32(delta.y * 64.);
        if dy == 0 { continue; }
        let dx = i32(floor(delta.x * 64.));
        if !antialias {
            slopes[i] = f32((dx * 65536) / dy) / 65536.;
            continue;
        }
        let slope = f32(image_scan_ratio(dx, dy)) / 65536.;
        slopes[i] = slope;
        if abs(slope) >= 1. / 16. {
            let expected = image_scan_ratio(dy, abs(dx)) >> 11;
            let guessed = i32(floor(32. / abs(slope)));
            let correction = expected - guessed;
            if abs(correction) > 1 { return result; }
            let code = select(0u, select(1u, 2u, correction > 0), correction != 0);
            shape |= code << (4u + i * 2u);
        }
        drift = max(drift, abs(delta.x - slope * delta.y));
    }
    if !has_diagonal || drift > 1. / 16. { return result; }
    return ImageScan(vec4(corners[0], corners[1]), vec4(corners[2], corners[3]),
        slopes, shape, drift + 1. / 32.);
}
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;
@vertex fn vs_main(
    @location(0) quad: vec2<f32>,
    @location(1) rect: vec4<f32>,
    @location(2) affine: vec4<f32>,
    @location(3) translation: vec4<f32>,
    @location(4) surface: vec4<f32>,
    @location(5) uv: vec4<f32>,
) -> Out {
    var out: Out;
    var options = u32(surface.w);
    var destination_uv = quad;
    var inverse = vec4<f32>(0.);
    let antialias = (options & 2u) != 0u;
    let non_axis_aligned = affine.y != 0. || affine.z != 0.;
    var scan: ImageScan;
    var determinant = 0.;
    if antialias || non_axis_aligned {
        determinant = affine.x * affine.w - affine.y * affine.z;
    }
    if non_axis_aligned && abs(determinant) > 0. && abs(determinant) < 3.4e38 {
        scan = prepare_image_scan(rect, affine, translation.xy, antialias);
    }
    if antialias || scan.shape != 0u {
        inverse = vec4<f32>(
            vec2<f32>(affine.w, -affine.z) / (determinant * rect.z),
            vec2<f32>(-affine.y, affine.x) / (determinant * rect.w),
        );
        // The hard scan can admit a center just beyond the ideal quad.
        // The antialiased scan also needs the entire pixel footprint.
        let cover = select(1. / 16., select(0.5, 0.75, scan.shape != 0u), antialias);
        let pad = cover * vec2<f32>(
            abs(inverse.x) + abs(inverse.y),
            abs(inverse.z) + abs(inverse.w),
        );
        destination_uv += (quad * 2. - vec2<f32>(1.)) * pad;
    }
    let local = rect.xy + destination_uv * rect.zw;
    let p = vec2<f32>(
        affine.x * local.x + affine.z * local.y + translation.x,
        affine.y * local.x + affine.w * local.y + translation.y,
    );
    var coverage_point = p;
    var sample_quad = select(quad, destination_uv, scan.shape != 0u && !antialias);
    var coverage_geometry = inverse;
    if affine.y == 0. && affine.z == 0. {
        let physical_scale = vec2<f32>(affine.x, affine.w);
        let physical_size = physical_scale * rect.zw;
        if all(abs(physical_size) > vec2<f32>(0.)) {
            if (options & 2u) == 0u {
                // Round covered pixels without moving the texture mapping.
                // In particular, an edge at x+.5 starts coverage at x+1.
                coverage_point = floor(p + vec2<f32>(0.5));
                sample_quad += (coverage_point - p) / physical_size;
                options |= 4u;
            } else {
                let first = physical_scale * rect.xy + translation.xy;
                let last = physical_scale * (rect.xy + rect.zw) + translation.xy;
                coverage_geometry = vec4<f32>(min(first, last), max(first, last));
                options |= 8u;
            }
        }
    }
    out.position = vec4<f32>(coverage_point.x / surface.x * 2. - 1., 1. - coverage_point.y / surface.y * 2., 0., 1.);
    out.uv = uv.xy + sample_quad * (uv.zw - uv.xy);
    out.opacity = 1. - surface.z;
    out.source_uv = uv;
    out.options = options | (scan.shape << 4u);
    out.sampling = translation.zw;
    out.destination_uv = destination_uv;
    out.coverage_geometry = select(coverage_geometry, scan.first, scan.shape != 0u);
    out.scan_tail = scan.last;
    out.scan_slopes = scan.slopes;
    out.scan_margin = scan.margin;
    if scan.shape != 0u && !antialias {
        // Endpoint and initial crossing truncation each move by less than
        // 1/64 px; the bounded 16.16 slope adds under 1/128 px of drift.
        // Only centers inside a conservative edge band need a row scan.
        let uv_pixel = max(abs(inverse.x) + abs(inverse.y), abs(inverse.z) + abs(inverse.w));
        out.scan_margin = uv_pixel * (1. / 16.);
    }
    out.sample_center = vec2(0.);
    if antialias || scan.shape != 0u {
        out.sample_center = image_device_point(rect.xy + rect.zw * 0.5, affine, translation.xy);
    }
    out.sample_inverse = inverse;
    return out;
}

// Intersect the unit device pixel with the four affine destination edges.
// Working around the fragment center avoids subtracting large target-space
// coordinates. Most fragments are wholly covered and bypass the polygon.
fn image_edge_coverage(point: vec2<f32>, inverse: vec4<f32>) -> f32 {
    let radius = 0.5 * vec2<f32>(
        abs(inverse.x) + abs(inverse.y),
        abs(inverse.z) + abs(inverse.w),
    );
    if all(point >= radius) && all(point <= vec2<f32>(1.) - radius) {
        return 1.;
    }
    if any(point + radius <= vec2<f32>(0.)) || any(point - radius >= vec2<f32>(1.)) {
        return 0.;
    }
    var polygon: array<vec2<f32>, 8>;
    polygon[0] = vec2<f32>(-0.5, -0.5);
    polygon[1] = vec2<f32>(0.5, -0.5);
    polygon[2] = vec2<f32>(0.5, 0.5);
    polygon[3] = vec2<f32>(-0.5, 0.5);
    var count = 4u;
    for (var edge = 0u; edge < 4u; edge += 1u) {
        var normal = select(inverse.xy, inverse.zw, edge >= 2u);
        var distance = select(point.x, point.y, edge >= 2u);
        if (edge & 1u) != 0u {
            normal = -normal;
            distance = 1. - distance;
        }
        if distance >= (abs(normal.x) + abs(normal.y)) * 0.5 {
            continue;
        }
        var next: array<vec2<f32>, 8>;
        var next_count = 0u;
        var previous = polygon[count - 1u];
        var previous_distance = dot(normal, previous) + distance;
        for (var i = 0u; i < count; i += 1u) {
            let current = polygon[i];
            let current_distance = dot(normal, current) + distance;
            if (previous_distance < 0. && current_distance > 0.)
                || (previous_distance > 0. && current_distance < 0.) {
                next[next_count] = mix(previous, current, previous_distance / (previous_distance - current_distance));
                next_count += 1u;
            }
            if current_distance >= 0. {
                next[next_count] = current;
                next_count += 1u;
            }
            previous = current;
            previous_distance = current_distance;
        }
        if next_count < 3u {
            return 0.;
        }
        polygon = next;
        count = next_count;
    }
    var twice_area = 0.;
    var previous = polygon[count - 1u];
    for (var i = 0u; i < count; i += 1u) {
        let current = polygon[i];
        twice_area += previous.x * current.y - previous.y * current.x;
        previous = current;
    }
    return clamp(twice_area * 0.5, 0., 1.);
}

fn cubic_image(uv: vec2<f32>) -> vec4<f32> {
    let dimensions = textureDimensions(image, 0);
    let centred = uv * vec2<f32>(dimensions) - vec2<f32>(0.5);
    let origin = vec2<i32>(floor(centred));
    let last = vec2<i32>(dimensions) - vec2<i32>(1);
    var sum = vec4<f32>(0.);
    for (var y = -1; y <= 2; y += 1) {
        let wy = mitchell(centred.y - f32(origin.y + y));
        for (var x = -1; x <= 2; x += 1) {
            let p = origin + vec2<i32>(x, y);
            let wx = mitchell(centred.x - f32(p.x));
            let rgba = textureLoad(image, clamp(p, vec2<i32>(0), last), 0);
            // CPU images use straight alpha, but resampling must not pull
            // color out of transparent pixels. Blend the taps premultiplied
            // and return straight color for the image pipeline's blend state.
            sum += vec4<f32>(rgba.rgb * rgba.a, rgba.a) * wx * wy;
        }
    }
    let alpha = clamp(sum.a, 0., 1.);
    if (alpha == 0.) {
        return vec4<f32>(0.);
    }
    return vec4<f32>(clamp(sum.rgb, vec3<f32>(0.), vec3<f32>(alpha)) / alpha, alpha);
}

fn linear_tap(coord: vec2<i32>, level: i32, straight_source: bool) -> vec4<f32> {
    let rgba = textureLoad(image, coord, level);
    return select(rgba, vec4<f32>(rgba.rgb * rgba.a, rgba.a), straight_source);
}

fn bilinear_mip(uv: vec2<f32>, level: i32, straight_source: bool) -> vec4<f32> {
    let size = textureDimensions(image, level);
    let centered = uv * vec2<f32>(size) - vec2<f32>(0.5);
    let origin = vec2<i32>(floor(centered));
    let last = vec2<i32>(size) - vec2<i32>(1);
    let a = clamp(origin, vec2<i32>(0), last);
    let b = clamp(origin + vec2<i32>(1), vec2<i32>(0), last);
    let t = fract(centered);
    return mix(
        mix(linear_tap(a, level, straight_source), linear_tap(vec2<i32>(b.x, a.y), level, straight_source), t.x),
        mix(linear_tap(vec2<i32>(a.x, b.y), level, straight_source), linear_tap(b, level, straight_source), t.x),
        t.y,
    );
}

fn mipmapped_image(uv: vec2<f32>, lod: f32) -> vec4<f32> {
    let last = i32(textureNumLevels(image)) - 1;
    let lower = min(i32(floor(lod)), last);
    let upper = min(lower + 1, last);
    var sum = bilinear_mip(uv, lower, false);
    let fraction = fract(lod);
    if lower != upper && fraction != 0. {
        sum = mix(sum, bilinear_mip(uv, upper, false), fraction);
    }
    if sum.a > 0. {
        return vec4<f32>(sum.rgb / sum.a, sum.a);
    }
    return vec4<f32>(0.);
}

// Hard coverage uses the rounded start/end of one horizontal row.
// X starts at the row's midpoint in 26.6, then advances in 16.16.
fn hard_image_scan(position: vec2<f32>, head: vec4<f32>, tail: vec4<f32>,
    slopes: vec4<f32>) -> f32 {
    let point = vec2<i32>(floor(position));
    var left = 2147483647;
    var right = -2147483647;
    let corners = array<vec2<f32>, 4>(head.xy, head.zw, tail.xy, tail.zw);
    for (var i = 0u; i < 4u; i += 1u) {
        let a = corners[i];
        let b = corners[(i + 1u) % 4u];
        let anchor = select(b, a, a.y < b.y);
        let top = i32(floor(anchor.y + 0.5));
        let bottom = i32(floor(max(a.y, b.y) + 0.5));
        if point.y < top || point.y >= bottom { continue; }
        let dy = (top << 6) + 32 - i32(anchor.y * 64.);
        let slope = i32(slopes[i] * 65536.);
        let step = (slope >> 16) * dy + (((slope & 65535) * dy) >> 16);
        let start = (i32(anchor.x * 64.) + step) << 10;
        let x = (start + slope * (point.y - top) + 32768) >> 16;
        left = min(left, x);
        right = max(right, x);
    }
    return select(0., 1., point.x >= left && point.x < right);
}

// Both texture pipelines use identical sampling and geometric coverage.
fn draw_color(input: Out) -> vec4<f32> {
    var uv = input.uv;
    var sample_point = input.destination_uv;
    if any(input.sample_inverse != vec4(0.)) {
        // Reconstruct UV relative to the unpadded device center, rather
        // than interpolating it across the expanded coverage quad. This
        // keeps an exact texel midpoint exact under either edge mode.
        let delta = input.position.xy - input.sample_center;
        let inv = input.sample_inverse;
        sample_point = vec2(0.5) + vec2(dot(delta, inv.xy), dot(delta, inv.zw));
    }
    var coverage = 1.;
    if (input.options & 2u) != 0u {
        if (input.options & 8u) != 0u {
            // A directly covered rectangle uses byte coverage on the
            // physical pixel grid. In particular, 3/4 is 192, not 191.
            let origin = input.position.xy - vec2<f32>(0.5);
            let bound = input.coverage_geometry;
            let extent = max(vec2<f32>(0.), min(origin + 1., bound.zw) - max(origin, bound.xy));
            let axis = floor(extent * 256. + 0.5);
            coverage = min(floor(axis.x * axis.y / 256.), 255.) / 255.;
        } else if (input.options >> 4u) != 0u {
            let head = input.coverage_geometry;
            let tail = input.scan_tail;
            let s = input.scan_slopes;
            let corners = ConvexScanVertices(head.xy, head.zw, tail.xy, tail.zw,
                vec2(0.), vec2(0.), vec2(0.), vec2(0.));
            let slopes = ConvexScanSlopes(s.x, s.y, s.z, s.w, 0., 0., 0., 0.);
            coverage = convex_pixel_coverage(input.position.xy, corners, input.options >> 4u,
                slopes, input.scan_margin);
        } else {
            coverage = image_edge_coverage(input.destination_uv, input.coverage_geometry);
        }
        let sample_uv = clamp(sample_point, vec2<f32>(0.), vec2<f32>(1.));
        uv = mix(input.source_uv.xy, input.source_uv.zw, sample_uv);
    } else if (input.options >> 4u) != 0u {
        uv = mix(input.source_uv.xy, input.source_uv.zw, sample_point);
        let margin = vec2(input.scan_margin);
        if any(input.destination_uv <= margin) || any(input.destination_uv >= vec2(1.) - margin) {
            coverage = hard_image_scan(input.position.xy, input.coverage_geometry, input.scan_tail,
                input.scan_slopes);
        }
    }
    if (input.options & 1u) != 0u {
        let texel = 1. / vec2<f32>(textureDimensions(image, 0));
        let inset = min(0.5 * texel, 0.5 * (input.source_uv.zw - input.source_uv.xy));
        uv = clamp(uv, input.source_uv.xy + inset, input.source_uv.zw - inset);
    }
    var color: vec4<f32>;
    if input.sampling.x == 3. {
        let sample = bilinear_mip(uv, 0, true);
        color = vec4<f32>(0.);
        if sample.a > 0. {
            color = vec4<f32>(sample.rgb / sample.a, sample.a);
        }
    } else if input.sampling.x > 1.5 {
        // Interpolate in float across the two UNorm levels. Native
        // trilinear samplers can round each bilinear result first.
        color = mipmapped_image(uv, input.sampling.y);
    } else if input.sampling.x > 0.5 {
        color = cubic_image(uv);
    } else if input.sampling.x < 0. {
        let size = textureDimensions(image, 0);
        // At an exact texel midpoint the pinned sampler picks the lower
        // texel. Make the choice independent of the hardware tie rule.
        let nearest = vec2<i32>(ceil(uv * vec2<f32>(size))) - vec2<i32>(1);
        color = textureLoad(image, clamp(nearest, vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1)), 0);
    } else {
        color = textureSampleLevel(image, image_sampler, uv, 0.);
    }
    return compose_image_sample(color, input.opacity, coverage);
}

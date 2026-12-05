struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) opacity: f32,
    @location(2) @interpolate(flat) source_uv: vec4<f32>,
    @location(3) @interpolate(flat) options: u32,
    @location(4) @interpolate(flat) sampling: vec2<f32>,
    @location(5) destination_uv: vec2<f32>,
    // Rows of the physical-pixel to destination-UV Jacobian.
    @location(6) @interpolate(flat) device_to_destination: vec4<f32>,
};
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;
@vertex fn vs_main(
    @location(0) quad: vec2<f32>,
    @location(1) rect: vec4<f32>,
    @location(2) affine: vec4<f32>,
    @location(3) instance_translation: vec4<f32>,
    @location(4) surface: vec4<f32>,
    @location(5) uv: vec4<f32>,
    @location(6) slot: u32,
) -> Out {
    var out: Out;
    let motion = slot_motion(slot);
    let translation = vec4<f32>(instance_translation.xy + motion.offset, instance_translation.zw);
    var options = u32(surface.w);
    var destination_uv = quad;
    var inverse = vec4<f32>(0.);
    if (options & 2u) != 0u {
        let determinant = affine.x * affine.w - affine.y * affine.z;
        inverse = vec4<f32>(
            vec2<f32>(affine.w, -affine.z) / (determinant * rect.z),
            vec2<f32>(-affine.y, affine.x) / (determinant * rect.w),
        );
        // Rasterize every center whose device pixel could touch the
        // original rectangle. The fragment clips that pixel exactly.
        let pad = 0.5 * vec2<f32>(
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
    var sample_quad = quad;
    if (options & 2u) == 0u && affine.y == 0. && affine.z == 0. {
        let physical_size = vec2<f32>(affine.x, affine.w) * rect.zw;
        if all(abs(physical_size) > vec2<f32>(0.)) {
            // Round covered pixels without moving the texture mapping.
            // In particular, an edge at x+.5 starts coverage at x+1.
            coverage_point = floor(p + vec2<f32>(0.5));
            sample_quad += (coverage_point - p) / physical_size;
            options |= 4u;
        }
    }
    out.position = vec4<f32>(coverage_point.x / surface.x * 2. - 1., 1. - coverage_point.y / surface.y * 2., 0., 1.);
    out.uv = uv.xy + sample_quad * (uv.zw - uv.xy);
    out.opacity = (1. - surface.z) * motion.opacity;
    out.source_uv = uv;
    out.options = options;
    out.sampling = translation.zw;
    out.destination_uv = destination_uv;
    out.device_to_destination = inverse;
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

fn bilinear_mip(uv: vec2<f32>, level: i32) -> vec4<f32> {
    let size = textureDimensions(image, level);
    let centered = uv * vec2<f32>(size) - vec2<f32>(0.5);
    let origin = vec2<i32>(floor(centered));
    let last = vec2<i32>(size) - vec2<i32>(1);
    let a = clamp(origin, vec2<i32>(0), last);
    let b = clamp(origin + vec2<i32>(1), vec2<i32>(0), last);
    let t = fract(centered);
    return mix(
        mix(textureLoad(image, a, level), textureLoad(image, vec2<i32>(b.x, a.y), level), t.x),
        mix(textureLoad(image, vec2<i32>(a.x, b.y), level), textureLoad(image, b, level), t.x),
        t.y,
    );
}

// The CPU clamps `lod` to the chain's highest level: WebGL2 cannot query
// the level count, and at the highest level the fraction is zero.
fn mipmapped_image(uv: vec2<f32>, lod: f32) -> vec4<f32> {
    let lower = i32(floor(lod));
    var sum = bilinear_mip(uv, lower);
    let fraction = fract(lod);
    if fraction != 0. {
        sum = mix(sum, bilinear_mip(uv, lower + 1), fraction);
    }
    if sum.a > 0. {
        return vec4<f32>(sum.rgb / sum.a, sum.a);
    }
    return vec4<f32>(0.);
}

// Both texture pipelines use identical sampling and geometric coverage.
fn draw_color(input: Out) -> vec4<f32> {
    var uv = input.uv;
    var coverage = 1.;
    if (input.options & 2u) != 0u {
        coverage = image_edge_coverage(input.destination_uv, input.device_to_destination);
        let sample_uv = clamp(input.destination_uv, vec2<f32>(0.), vec2<f32>(1.));
        uv = mix(input.source_uv.xy, input.source_uv.zw, sample_uv);
    }
    if (input.options & 1u) != 0u {
        let texel = 1. / vec2<f32>(textureDimensions(image, 0));
        let inset = min(0.5 * texel, 0.5 * (input.source_uv.zw - input.source_uv.xy));
        uv = clamp(uv, input.source_uv.xy + inset, input.source_uv.zw - inset);
    }
    var color: vec4<f32>;
    if input.sampling.x > 1.5 {
        // Interpolate in float across the two UNorm levels. Native
        // trilinear samplers can round each bilinear result first.
        color = mipmapped_image(uv, input.sampling.y);
    } else if input.sampling.x > 0.5 {
        color = cubic_image(uv);
    } else if input.sampling.x < 0. && (input.options & 4u) != 0u {
        let size = textureDimensions(image, 0);
        // Match the axis-aligned hard sampler's lower texel at an exact
        // midpoint, rather than inheriting a backend's nearest tie rule.
        let nearest = vec2<i32>(ceil(uv * vec2<f32>(size))) - vec2<i32>(1);
        color = textureLoad(image, clamp(nearest, vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1)), 0);
    } else {
        color = textureSampleLevel(image, image_sampler, uv, 0.);
    }
    return compose_image_sample(color, input.opacity, coverage);
}

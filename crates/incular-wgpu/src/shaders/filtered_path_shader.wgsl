@group(0) @binding(2) var<uniform> path_filter_params: ColorFilterParams;

fn filter_path_source(color: vec4<f32>) -> vec4<f32> {
    // Stage.w selects the alpha sent to the destination-out blend. It is
    // independent of the source filter's mode. The caller multiplies the
    // selected alpha by pixel coverage, so untouched destination survives.
    if (path_filter_params.stage.w == 2u || path_filter_params.stage.w == 4u) {
        return vec4<f32>(0., 0., 0., 1.);
    }
    let filtered = filter_color(vec4<f32>(color.rgb * color.a, color.a), path_filter_params);
    if (path_filter_params.stage.w == 1u || path_filter_params.stage.w == 7u) {
        return vec4<f32>(filtered.rgb, 1. - filtered.a);
    }
    return filtered;
}

fn filter_path_output(color: vec4<f32>, coverage: f32) -> vec4<f32> {
    let alpha = color.a * coverage;
    if (path_filter_params.stage.w == 6u) {
        // SrcIn and SrcOut RGB-only pass: alpha drives the destination coverage factor,
        // while RGB is already premultiplied by source alpha and coverage.
        return vec4<f32>(color.rgb * alpha, coverage);
    }
    if (path_filter_params.stage.w == 8u) {
        // DstAtop RGB-only pass: fixed DstAtop uses SrcAlpha to retain
        // the destination. Outside coverage, retain it regardless of As.
        return vec4<f32>(color.rgb * alpha, 1. - coverage + alpha);
    }
    if (path_filter_params.stage.w == 9u) {
        // Modulate multiplies the destination by this: by the premultiplied
        // source where covered, by one where not.
        return vec4<f32>(color.rgb * alpha, alpha) + (1. - coverage);
    }
    if (path_filter_params.stage.w == 10u) {
        // First of the two alpha-only passes of SrcOut. The second scales
        // the target by 1 - coverage + alpha.
        return vec4<f32>(0., 0., 0., alpha / max(1. - coverage + alpha, .000001));
    }
    // Fixed-function DstOver, Src, SrcAtop, Xor, Plus and Screen use weighted
    // premultiplied source. Coverage already includes the soft clip.
    if (path_filter_params.stage.w == 3u || path_filter_params.stage.w == 5u) {
        return vec4<f32>(color.rgb * alpha, alpha);
    }
    return vec4<f32>(color.rgb, alpha);
}

fn filter_path_coverage_is_raw() -> bool {
    // Both passes of Src must use identical geometry even when source
    // alpha would select a distinct output quantization convention.
    return path_filter_params.stage.w >= 4u;
}

#version 450
// Copies one plane of a frame. The sampler of `frame` carries a YCbCr
// conversion with the identity model: green is luma, blue Cb and red Cr.
layout(constant_id = 0) const bool CHROMA = false;
layout(set = 0, binding = 0) uniform sampler2D frame;
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 plane;
void main() {
    vec4 texel = textureLod(frame, uv, 0.0);
    plane = CHROMA ? vec4(texel.b, texel.r, 0.0, 1.0) : vec4(texel.g, 0.0, 0.0, 1.0);
}

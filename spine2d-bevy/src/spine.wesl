import bevy_sprite_render::mesh2d::functions::{get_world_from_local, mesh2d_position_local_to_clip};
import bevy_render::color_operations::{srgb_to_linear, linear_to_srgb};
@if(TONEMAP_IN_SHADER)
import bevy_sprite_render::mesh2d::view_bindings::view;
@if(TONEMAP_IN_SHADER)
import bevy_core_pipeline::tonemapping;
@if(OKLAB_OUTPUT)
import bevy_render::color_operations::linear_rgb_to_oklab;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(10) dark_color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(10) dark_color: vec4<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.position = mesh2d_position_local_to_clip(
        get_world_from_local(vertex.instance_index), vec4<f32>(vertex.position, 1.0));
    out.uv = vertex.uv;
    out.color = vertex.color;
    out.dark_color = vertex.dark_color;
    return out;
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0)
var page_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1)
var page_sampler: sampler;

struct PageSampling {
    image_is_srgb: u32,
    min_linear: u32,
    mag_linear: u32,
    mipmap_mode: u32,
    wrap_u: u32,
    wrap_v: u32,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(2)
var<uniform> sampling: PageSampling;

fn wrap_texel(texel: i32, size: i32, mode: u32) -> i32 {
    if (mode == 0u) {
        return clamp(texel, 0, size - 1);
    }
    if (mode == 1u) {
        return ((texel % size) + size) % size;
    }
    let period = 2 * size;
    let mirrored = ((texel % period) + period) % period;
    return min(mirrored, period - 1 - mirrored);
}

fn load_encoded(texel: vec2<i32>, size: vec2<i32>, level: i32) -> vec4<f32> {
    let wrapped = vec2(wrap_texel(texel.x, size.x, sampling.wrap_u),
                       wrap_texel(texel.y, size.y, sampling.wrap_v));
    let decoded = textureLoad(page_texture, wrapped, level);
    return vec4(linear_to_srgb(decoded.rgb), decoded.a);
}

fn sample_encoded_level(uv: vec2<f32>, level: i32, linear: bool) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(page_texture, level));
    let texel = uv * vec2<f32>(size);
    if (!linear) {
        return load_encoded(vec2<i32>(floor(texel)), size, level);
    }

    let centered = texel - vec2(0.5);
    let base = vec2<i32>(floor(centered));
    let weight = fract(centered);
    let top = mix(load_encoded(base, size, level),
                  load_encoded(base + vec2(1, 0), size, level), weight.x);
    let bottom = mix(load_encoded(base + vec2(0, 1), size, level),
                     load_encoded(base + vec2(1, 1), size, level), weight.x);
    return mix(top, bottom, weight.y);
}

fn sample_page(uv: vec2<f32>) -> vec4<f32> {
    if (sampling.image_is_srgb == 0u) {
        return textureSample(page_texture, page_sampler, uv);
    }

    // An sRGB view decodes each texel before hardware filtering. Recover the encoded
    // bytes per tap so interpolation uses the same domain as the atlas and its tints.
    let texel = uv * vec2<f32>(textureDimensions(page_texture));
    let footprint = max(length(dpdx(texel)), length(dpdy(texel)));
    if (footprint <= 1.0) {
        return sample_encoded_level(uv, 0, sampling.mag_linear != 0u);
    }
    let linear = sampling.min_linear != 0u;
    if (sampling.mipmap_mode == 0u) {
        return sample_encoded_level(uv, 0, linear);
    }
    let lod = min(log2(footprint), f32(textureNumLevels(page_texture) - 1u));
    if (sampling.mipmap_mode == 1u) {
        return sample_encoded_level(uv, i32(floor(lod + 0.5)), linear);
    }
    let base = sample_encoded_level(uv, i32(floor(lod)), linear);
    let weight = fract(lod);
    if (weight == 0.0) {
        return base;
    }
    return mix(base, sample_encoded_level(uv, i32(ceil(lod)), linear), weight);
}

@fragment
fn fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let tex = sample_page(input.uv);
    let alpha = tex.a * input.color.a;
    // All blend modes, including multiply and screen, must preserve the destination at zero alpha.
    // The early return also avoids division by zero in the PMA path.
    if (alpha <= 0.0) {
        return vec4<f32>(0.0);
    }

    var rgb_encoded = tex.rgb * input.color.rgb;
    @if(SPINE_PMA) {
        // Spine's renderer supplies alpha-associated vertex tints for PMA pages.
        let rgb_pma = rgb_encoded
            + ((tex.a - 1.0) * input.dark_color.a + 1.0 - tex.rgb) * input.dark_color.rgb;
        rgb_encoded = rgb_pma / alpha;
    }
    @if(!SPINE_PMA) {
        rgb_encoded += (vec3(1.0) - tex.rgb) * input.dark_color.rgb;
    }
    var color = vec4(srgb_to_linear(clamp(rgb_encoded, vec3(0.0), vec3(1.0))), alpha);
    @if(TONEMAP_IN_SHADER)
    color = tonemapping::tone_mapping(color, view.color_grading);
    @if(SRGB_OUTPUT)
    color = vec4(linear_to_srgb(color.rgb), color.a);
    @if(OKLAB_OUTPUT)
    color = vec4(linear_rgb_to_oklab(color.rgb), color.a);
    @if(SPINE_OUTPUT_PMA)
    color = vec4(color.rgb * color.a, color.a);
    return color;
}

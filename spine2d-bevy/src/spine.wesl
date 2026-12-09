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
@group(constants::MATERIAL_BIND_GROUP) @binding(2)
var<uniform> image_is_srgb: u32;

@fragment
fn fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(page_texture, page_sampler, input.uv);
    let alpha = tex.a * input.color.a;
    // All blend modes, including multiply and screen, must preserve the destination at zero alpha.
    // The early return also avoids division by zero in the PMA path.
    if (tex.a <= 0.0 || input.color.a <= 0.0) {
        return vec4<f32>(0.0);
    }

    var rgb = tex.rgb;
    var light = input.color.rgb;
    var dark = input.dark_color.rgb;
    @if(SPINE_PMA) {
        // Spine's PNG packer premultiplies encoded sRGB bytes. Sampling an sRGB view
        // already applies EOTF to (encoded_rgb * alpha). Recover straight linear color
        // as EOTF(clamp(OETF(sample.rgb) / alpha)). A linear image view containing linear
        // PMA data needs only the division. For filtered sRGB samples this operates on the
        // interpolated sample, since the GPU decodes the individual texels before filtering.
        if (image_is_srgb != 0u) {
            rgb = srgb_to_linear(clamp(linear_to_srgb(rgb) / tex.a, vec3(0.0), vec3(1.0)));
        } else {
            rgb = rgb / tex.a;
        }
        light = light / input.color.a;
        // SkeletonRenderer stores dark RGB * light alpha and dark.a = 1 for PMA;
        // straight dark tint uses dark.a = 0. With no dark tint, RGB is zero and a = 1.
        // Thus alpha denotes the PMA convention, while zero dark RGB disables the tint.
        if (input.dark_color.a > 0.0) {
            dark = dark / input.color.a;
        }
    }

    // Vertex tints originate from Spine's encoded color values. Apply the two-color
    // equation in linear space to straight RGB, then apply coverage for PMA output.
    light = srgb_to_linear(clamp(light, vec3(0.0), vec3(1.0)));
    dark = srgb_to_linear(clamp(dark, vec3(0.0), vec3(1.0)));
    var color = vec4(rgb * light + (vec3(1.0) - rgb) * dark, alpha);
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

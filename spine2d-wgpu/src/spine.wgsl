struct Globals {
    clip_from_world: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

override pma: bool = false;
override associate_alpha: bool = false;
override srgb_target: bool = false;

struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) light: vec4<f32>,
    @location(3) dark: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) light: vec4<f32>,
    @location(2) dark: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    return VertexOutput(
        globals.clip_from_world * vec4<f32>(input.position, 0.0, 1.0),
        input.uv,
        input.light,
        input.dark,
    );
}

fn srgb_to_linear(rgb: vec3<f32>) -> vec3<f32> {
    let high = pow(max((rgb + 0.055) / 1.055, vec3<f32>(0.0)), vec3<f32>(2.4));
    return select(high, rgb / 12.92, rgb <= vec3<f32>(0.04045));
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let texel = textureSample(tex, samp, input.uv);
    let alpha = texel.a * input.light.a;
    // Transparent texels contribute zero, including under Multiply and Screen.
    if texel.a <= 0.0 || alpha <= 0.0 {
        return vec4<f32>(0.0);
    }

    var rgb = texel.rgb * input.light.rgb;
    if pma {
        // Core supplies alpha-associated tints. Dark alpha is 1 for PMA, and one-color
        // vertices carry zero dark RGB. This is the Spine two-color fragment equation.
        rgb += ((texel.a - 1.0) * input.dark.a + 1.0 - texel.rgb) * input.dark.rgb;
        if srgb_target {
            rgb = srgb_to_linear(rgb / alpha) * alpha;
        }
    } else {
        rgb += (1.0 - texel.rgb) * input.dark.rgb * input.light.a;
        if srgb_target {
            rgb = srgb_to_linear(rgb);
        }
        // Multiply and Screen use color factors, so associate alpha before blending.
        if associate_alpha {
            rgb *= alpha;
        }
    }
    return vec4<f32>(rgb, alpha);
}

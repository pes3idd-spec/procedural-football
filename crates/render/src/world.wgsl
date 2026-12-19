struct Camera {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: Camera;

@group(1) @binding(0)
var shadow_map: texture_depth_2d;

@group(1) @binding(1)
var shadow_sampler: sampler_comparison;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) light_position: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    let world_position = vec4<f32>(input.position, 1.0);
    output.clip_position = camera.view_proj * world_position;
    output.world_position = input.position;
    output.normal = normalize(input.normal);
    output.color = input.color;
    output.light_position = camera.light_view_proj * world_position;
    return output;
}

@vertex
fn vs_shadow(input: VertexInput) -> @builtin(position) vec4<f32> {
    return camera.light_view_proj * vec4<f32>(input.position, 1.0);
}

fn shadow_visibility(light_position: vec4<f32>) -> f32 {
    if light_position.w <= 0.0 {
        return 1.0;
    }
    let light_ndc = light_position.xyz / light_position.w;
    let uv = vec2<f32>(light_ndc.x * 0.5 + 0.5, 0.5 - light_ndc.y * 0.5);
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || light_ndc.z < 0.0 || light_ndc.z > 1.0 {
        return 1.0;
    }
    let texel = vec2<f32>(1.0) / vec2<f32>(textureDimensions(shadow_map));
    let comparison_depth = clamp(light_ndc.z - 0.0015, 0.0, 1.0);
    var visibility = 0.0;
    for (var x = -1; x <= 1; x = x + 1) {
        for (var y = -1; y <= 1; y = y + 1) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel;
            let sample_uv = uv + offset;
            if any(sample_uv < vec2<f32>(0.0)) || any(sample_uv > vec2<f32>(1.0)) {
                visibility += 1.0;
            } else {
                visibility += textureSampleCompare(shadow_map, shadow_sampler, sample_uv, comparison_depth);
            }
        }
    }
    return mix(0.42, 1.0, visibility / 9.0);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let sun = normalize(vec3<f32>(-0.38, 0.84, 0.32));
    let diffuse = max(dot(normalize(input.normal), sun), 0.0);
    let lighting = 0.34 + diffuse * 0.66 * shadow_visibility(input.light_position);
    let lit = input.color.rgb * lighting;
    let distance_from_origin = length(input.world_position);
    let fog = smoothstep(105.0, 205.0, distance_from_origin) * 0.70;
    let sky = vec3<f32>(0.42, 0.64, 0.80);
    let mapped = mix(lit / (vec3<f32>(1.0) + lit), sky, fog);
    return vec4<f32>(pow(max(mapped, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)), input.color.a);
}

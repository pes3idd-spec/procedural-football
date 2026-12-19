struct Camera {
    view_proj: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: Camera;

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
};

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = camera.view_proj * vec4<f32>(input.position, 1.0);
    output.world_position = input.position;
    output.normal = normalize(input.normal);
    output.color = input.color;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let sun = normalize(vec3<f32>(-0.38, 0.84, 0.32));
    let diffuse = max(dot(normalize(input.normal), sun), 0.0);
    let lighting = 0.34 + diffuse * 0.66;
    let lit = input.color.rgb * lighting;
    let distance_from_origin = length(input.world_position);
    let fog = smoothstep(105.0, 205.0, distance_from_origin) * 0.70;
    let sky = vec3<f32>(0.42, 0.64, 0.80);
    let mapped = mix(lit / (vec3<f32>(1.0) + lit), sky, fog);
    return vec4<f32>(pow(max(mapped, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2)), input.color.a);
}

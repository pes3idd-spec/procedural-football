use std::sync::Arc;
use std::{fs::File, path::Path};

use crate::camera::FlyCamera;
use anim::{
    apply_two_bone_ik_pose, evaluate_global_transforms, locomotion_pose_into, short_kick_clip,
    Bone as AnimBone, Clip, FootLockState, Pose, Skeleton, SkinningPalette, Transform,
    TwoBoneChain,
};
use anyhow::{anyhow, Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Quat, Vec3};
use modelgen::{
    box_mesh, football_ball, football_pitch, regulation_goal, stadium_shell, GeneratedPlayer, Mesh,
    PitchConfig, PlayerColors, Vertex,
};
use sim::GoalNet;
use ui::{UiCanvas, UiVertex};
use wgpu::util::DeviceExt;
use winit::window::Window;

const SAMPLE_COUNT: u32 = 4;
const SHADOW_MAP_SIZE: u32 = 2048;
const KICK_TRANSITION_SECONDS: f32 = 0.12;
const KICK_CONTACT_IK_HALF_WINDOW_SECONDS: f32 = 0.08;
const KICK_CONTACT_ANKLE_BACK_OFFSET: f32 = 0.30;
const KICK_CONTACT_ANKLE_HEIGHT_ABOVE_BALL: f32 = 0.11;
const PLAYER_BONE_COUNT: usize = 22;
const KICK_LAYER_MASK: [f32; PLAYER_BONE_COUNT] = [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0,
];
const WORLD_ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4];
const UI_ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4];

fn kick_blend_weight(time: f32, duration: f32) -> f32 {
    if !time.is_finite() || !duration.is_finite() || duration <= 0.0 {
        return 0.0;
    }
    let fade = (time / KICK_TRANSITION_SECONDS)
        .clamp(0.0, 1.0)
        .min(((duration - time) / KICK_TRANSITION_SECONDS).clamp(0.0, 1.0));
    fade * fade * (3.0 - 2.0 * fade)
}

fn kick_contact_ik_weight(time: f32, contact_time: f32) -> f32 {
    if !time.is_finite() || !contact_time.is_finite() {
        return 0.0;
    }
    let fade =
        (1.0 - (time - contact_time).abs() / KICK_CONTACT_IK_HALF_WINDOW_SECONDS).clamp(0.0, 1.0);
    fade * fade * (3.0 - 2.0 * fade)
}

/// One footballer passed from the simulation to the renderer.
#[derive(Clone, Copy, Debug)]
pub struct PlayerFrame {
    /// Position on the simulation pitch: X across field length, Y across field width.
    pub position: Vec3,
    /// Planar velocity in metres per second.
    pub velocity: Vec3,
    /// Zero for home, one for away.
    pub team: usize,
    /// Stable identity within the team, used to reset stance anchors on switches.
    pub player_id: usize,
    /// Use the contrasting generated goalkeeper kit.
    pub goalkeeper: bool,
    /// Add the controlled-player marker.
    pub controlled: bool,
    /// Active authored kick clip time for this player, if any.
    pub kick_time: Option<f32>,
    /// Optional generated catalog model index; `None` uses the team/keeper kit.
    pub catalog_index: Option<usize>,
}

/// All changing match values consumed by one render frame.
pub struct FrameScene<'a> {
    /// Player render data, normally 22 entries.
    pub players: &'a [PlayerFrame],
    /// Ball position in simulation coordinates (vertical axis is Z).
    pub ball_position: Vec3,
    /// Accumulated simulation time in seconds.
    pub time: f32,
    /// Home score.
    pub home_goals: u32,
    /// Away score.
    pub away_goals: u32,
    /// Match clock displayed by the HUD.
    pub minute: u32,
    /// Whether to show the CPU/simulation diagnostics panel.
    pub debug_overlay: bool,
    /// Frames per second for diagnostics.
    pub fps: f32,
    /// Number of fixed simulation ticks completed.
    pub sim_ticks: u64,
    /// Optional free-fly camera; `None` retains the damped ball-follow view.
    pub fly_camera: Option<FlyCamera>,
    /// Use close-up model showcase framing instead of the broadcast camera.
    pub viewer_mode: bool,
    /// Spring states for positive-X then negative-X goal nets.
    pub nets: &'a [GoalNet; 2],
}

/// Renderer counters for the built-in diagnostics display.
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderStats {
    /// Number of indexed draws submitted.
    pub draw_calls: u32,
    /// Number of triangles submitted for the frame.
    pub triangles: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct UiUniform {
    viewport: [f32; 4],
}

struct RiggedPlayer {
    generated: GeneratedPlayer,
    skeleton: Skeleton,
    kick_clip: Clip,
    kick_contact_time: f32,
    palette: SkinningPalette,
    pose: Pose,
    kick_pose: Pose,
    locomotion_pose: Pose,
    ik_pose: Pose,
    global_scratch: Vec<Mat4>,
    bind_positions: Vec<Vec3>,
    bind_normals: Vec<Vec3>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    skinned_positions: Vec<Vec3>,
    skinned_normals: Vec<Vec3>,
}

impl RiggedPlayer {
    fn new(generated: GeneratedPlayer) -> Result<Self> {
        let bones = generated
            .skeleton
            .iter()
            .map(|bone| {
                let parent_start = bone
                    .parent
                    .map_or(Vec3::ZERO, |parent| generated.skeleton[parent].start);
                AnimBone {
                    name: bone.name.to_owned(),
                    parent: bone.parent,
                    bind: Transform {
                        translation: bone.start - parent_start,
                        rotation: Quat::IDENTITY,
                        scale: Vec3::ONE,
                    },
                    length: bone.start.distance(bone.end),
                }
            })
            .collect();
        let skeleton = Skeleton::new(bones)?;
        let kick_clip = short_kick_clip(&skeleton)?;
        let kick_contact_time = kick_clip
            .events
            .iter()
            .find(|event| event.name == "ball_contact")
            .map(|event| event.time)
            .ok_or_else(|| anyhow!("authored short kick is missing its ball_contact event"))?;
        let palette = SkinningPalette::new(&skeleton)?;
        let pose = skeleton.bind_pose();
        let kick_pose = pose.clone();
        let locomotion_pose = pose.clone();
        let ik_pose = pose.clone();
        let mut global_scratch = Vec::with_capacity(skeleton.bones.len());
        evaluate_global_transforms(&skeleton, &pose, &mut global_scratch)?;
        for (index, bone) in generated.skeleton.iter().enumerate() {
            let origin = global_scratch[index].transform_point3(Vec3::ZERO);
            if origin.distance(bone.start) > 1.0e-4 {
                return Err(anyhow!(
                    "generated rig hierarchy does not reproduce bind joint {index}"
                ));
            }
        }

        let bind_positions = generated
            .mesh
            .vertices
            .iter()
            .map(Vertex::position_vec3)
            .collect::<Vec<_>>();
        let bind_normals = generated
            .mesh
            .vertices
            .iter()
            .map(Vertex::normal_vec3)
            .collect::<Vec<_>>();
        let joints = generated
            .skin_weights
            .iter()
            .map(|weight| weight.joints)
            .collect::<Vec<_>>();
        let weights = generated
            .skin_weights
            .iter()
            .map(|weight| weight.weights)
            .collect::<Vec<_>>();
        let vertex_count = generated.mesh.vertices.len();
        Ok(Self {
            generated,
            skeleton,
            kick_clip,
            kick_contact_time,
            palette,
            pose,
            kick_pose,
            locomotion_pose,
            ik_pose,
            global_scratch,
            bind_positions,
            bind_normals,
            joints,
            weights,
            skinned_positions: Vec::with_capacity(vertex_count),
            skinned_normals: Vec::with_capacity(vertex_count),
        })
    }

    fn update_locomotion(
        &mut self,
        speed: f32,
        phase: f32,
        root_transform: Mat4,
        foot_lock: &mut FootLockState,
    ) -> Result<()> {
        self.sample_locomotion_pose(speed, phase, root_transform, foot_lock)?;
        self.pose.bones.copy_from_slice(&self.locomotion_pose.bones);
        self.skin_current_pose()
    }

    fn sample_locomotion_pose(
        &mut self,
        speed: f32,
        phase: f32,
        root_transform: Mat4,
        foot_lock: &mut FootLockState,
    ) -> Result<()> {
        locomotion_pose_into(&self.skeleton, speed, phase, &mut self.locomotion_pose)?;
        evaluate_global_transforms(
            &self.skeleton,
            &self.locomotion_pose,
            &mut self.global_scratch,
        )?;
        if speed >= 0.15 {
            let ankles = [
                self.global_scratch[12].transform_point3(Vec3::ZERO),
                self.global_scratch[20].transform_point3(Vec3::ZERO),
            ];
            let targets = foot_lock.update(phase, root_transform, ankles)?;
            for (target, chain) in [
                (
                    targets[0],
                    TwoBoneChain {
                        upper: 10,
                        lower: 11,
                        end: 12,
                    },
                ),
                (
                    targets[1],
                    TwoBoneChain {
                        upper: 18,
                        lower: 19,
                        end: 20,
                    },
                ),
            ] {
                if let Some(target) = target {
                    let pole =
                        self.global_scratch[chain.lower].transform_point3(Vec3::ZERO) + Vec3::Z;
                    apply_two_bone_ik_pose(
                        &self.skeleton,
                        &mut self.locomotion_pose,
                        chain,
                        target,
                        pole,
                        &mut self.global_scratch,
                    )?;
                }
            }
        } else {
            foot_lock.reset();
        }
        Ok(())
    }

    fn update_kick(
        &mut self,
        time: f32,
        speed: f32,
        phase: f32,
        root_transform: Mat4,
        ball_world_position: Vec3,
        foot_lock: &mut FootLockState,
    ) -> Result<()> {
        self.sample_locomotion_pose(speed, phase, root_transform, foot_lock)?;
        self.kick_clip.sample_into(time, &mut self.kick_pose)?;
        self.locomotion_pose.blend_masked_into(
            &self.kick_pose,
            &KICK_LAYER_MASK,
            kick_blend_weight(time, self.kick_clip.duration),
            &mut self.pose,
        )?;
        let contact_weight = kick_contact_ik_weight(time, self.kick_contact_time);
        if contact_weight > 0.0 {
            let inverse_root = root_transform.inverse();
            if !inverse_root.is_finite() || !ball_world_position.is_finite() {
                return Err(anyhow!(
                    "invalid transform or ball position during kick contact IK"
                ));
            }
            let ball_local = inverse_root.transform_point3(ball_world_position);
            let ankle_target = ball_local - Vec3::Z * KICK_CONTACT_ANKLE_BACK_OFFSET
                + Vec3::Y * KICK_CONTACT_ANKLE_HEIGHT_ABOVE_BALL;
            self.ik_pose.bones.copy_from_slice(&self.pose.bones);
            evaluate_global_transforms(&self.skeleton, &self.ik_pose, &mut self.global_scratch)?;
            let right_leg = TwoBoneChain {
                upper: 18,
                lower: 19,
                end: 20,
            };
            let pole = self.global_scratch[right_leg.lower].transform_point3(Vec3::ZERO) + Vec3::Z;
            apply_two_bone_ik_pose(
                &self.skeleton,
                &mut self.ik_pose,
                right_leg,
                ankle_target,
                pole,
                &mut self.global_scratch,
            )?;
            self.pose
                .blend_into(&self.ik_pose, contact_weight, &mut self.kick_pose)?;
            self.pose.bones.copy_from_slice(&self.kick_pose.bones);
        }
        self.skin_current_pose()
    }

    fn skin_current_pose(&mut self) -> Result<()> {
        self.palette.update_pose(&self.skeleton, &self.pose)?;
        self.palette.skin_vertices(
            &self.bind_positions,
            &self.bind_normals,
            &self.joints,
            &self.weights,
            &mut self.skinned_positions,
            &mut self.skinned_normals,
        )?;
        Ok(())
    }
}

/// Wgpu surface renderer with generated stadium, team, football, and HUD geometry.
pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    adapter: wgpu::Adapter,
    world_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    ui_pipeline: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    shadow_bind_group: wgpu::BindGroup,
    shadow_view: wgpu::TextureView,
    _shadow_texture: wgpu::Texture,
    _shadow_sampler: wgpu::Sampler,
    ui_buffer: wgpu::Buffer,
    ui_bind_group: wgpu::BindGroup,
    static_vertex: wgpu::Buffer,
    static_index: wgpu::Buffer,
    static_index_count: u32,
    dynamic_vertex: wgpu::Buffer,
    dynamic_index: wgpu::Buffer,
    ui_vertex: wgpu::Buffer,
    ui_index: wgpu::Buffer,
    msaa_texture: wgpu::Texture,
    msaa_view: wgpu::TextureView,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    player_models: [RiggedPlayer; 4],
    catalog_models: Vec<Mesh>,
    ball_model: Mesh,
    marker_model: Mesh,
    dynamic_vertices: Vec<Vertex>,
    dynamic_indices: Vec<u32>,
    foot_lock: FootLockState,
    last_animated_player: Option<(usize, usize)>,
    ui_vertices: Vec<UiVertex>,
    camera_target: Vec3,
    size: (u32, u32),
    vsync: bool,
}

impl Renderer {
    /// Creates a native wgpu surface, preferring the default high-performance adapter.
    pub async fn new(window: Arc<Window>) -> Result<Self> {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance
            .create_surface(window.clone())
            .context("creating the native window surface")?;
        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
        {
            Ok(adapter) => adapter,
            Err(primary_error) => {
                log::warn!("preferred graphics adapter unavailable ({primary_error}); trying fallback adapter");
                instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::LowPower,
                        compatible_surface: Some(&surface),
                        force_fallback_adapter: true,
                    })
                    .await
                    .context("no compatible graphics or fallback/WARP adapter was found")?
            }
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("procedural-football-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            })
            .await
            .context("requesting a graphics device")?;
        let capabilities = surface.get_capabilities(&adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| !format.is_srgb())
            .or_else(|| capabilities.formats.first().copied())
            .ok_or_else(|| anyhow!("surface reports no usable color formats"))?;
        let present_mode = choose_present_mode(&capabilities, true);
        let alpha_mode = capabilities
            .alpha_modes
            .first()
            .copied()
            .ok_or_else(|| anyhow!("surface reports no alpha modes"))?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        };
        surface.configure(&device, &config);

        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera-uniform"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera-bind-group"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow-map-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("directional-shadow-map"),
            size: wgpu::Extent3d {
                width: SHADOW_MAP_SIZE,
                height: SHADOW_MAP_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("directional-shadow-comparison-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("directional-shadow-bind-group"),
            layout: &shadow_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });
        let ui_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let ui_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui-viewport-uniform"),
            size: std::mem::size_of::<UiUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ui_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui-bind-group"),
            layout: &ui_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: ui_buffer.as_entire_binding(),
            }],
        });

        let world_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("generated-world-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("world.wgsl").into()),
        });
        let ui_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("generated-ui-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ui.wgsl").into()),
        });
        let world_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("world-pipeline-layout"),
            bind_group_layouts: &[&camera_layout, &shadow_layout],
            push_constant_ranges: &[],
        });
        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow-pipeline-layout"),
                bind_group_layouts: &[&camera_layout],
                push_constant_ranges: &[],
            });
        let ui_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui-pipeline-layout"),
            bind_group_layouts: &[&ui_layout],
            push_constant_ranges: &[],
        });
        let world_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stadium-world-pipeline"),
            layout: Some(&world_layout),
            vertex: wgpu::VertexState {
                module: &world_shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &WORLD_ATTRIBUTES,
                }],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLE_COUNT,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &world_shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("directional-shadow-depth-pipeline"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &world_shader,
                entry_point: Some("vs_shadow"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &WORLD_ATTRIBUTES,
                }],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview: None,
            cache: None,
        });
        let ui_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pixel-hud-pipeline"),
            layout: Some(&ui_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &ui_shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<UiVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &UI_ATTRIBUTES,
                }],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLE_COUNT,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &ui_shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
            cache: None,
        });

        let static_mesh = build_static_mesh()?;
        static_mesh.validate().map_err(anyhow::Error::msg)?;
        let static_vertex = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("procedural-stadium-vertices"),
            contents: bytemuck::cast_slice(&static_mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let static_index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("procedural-stadium-indices"),
            contents: bytemuck::cast_slice(&static_mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let catalog_models = modelgen::player_appearance_catalog()
            .iter()
            .map(|appearance| {
                modelgen::generate_player_model(appearance)
                    .map(|player| player.mesh)
                    .map_err(anyhow::Error::new)
            })
            .collect::<Result<Vec<_>>>()?;
        if catalog_models.len() != modelgen::PLAYER_CATALOG_LEN {
            return Err(anyhow!("generated model catalog has an unexpected length"));
        }
        let make_player = |colors: PlayerColors, goalkeeper: bool| -> Result<RiggedPlayer> {
            let appearance = modelgen::PlayerAppearance {
                colors,
                goalkeeper,
                ..modelgen::PlayerAppearance::default()
            };
            let generated =
                modelgen::generate_player_model(&appearance).map_err(anyhow::Error::new)?;
            RiggedPlayer::new(generated)
        };
        let player_models = [
            make_player(
                PlayerColors {
                    skin: [0.69, 0.44, 0.30, 1.0],
                    shirt: [0.82, 0.07, 0.045, 1.0],
                    shorts: [0.09, 0.13, 0.68, 1.0],
                    socks: [0.91, 0.89, 0.78, 1.0],
                    boots: [0.035, 0.04, 0.05, 1.0],
                },
                false,
            )?,
            make_player(
                PlayerColors {
                    skin: [0.72, 0.49, 0.35, 1.0],
                    shirt: [0.93, 0.76, 0.06, 1.0],
                    shorts: [0.11, 0.11, 0.10, 1.0],
                    socks: [0.93, 0.76, 0.06, 1.0],
                    boots: [0.035, 0.04, 0.05, 1.0],
                },
                true,
            )?,
            make_player(
                PlayerColors {
                    skin: [0.55, 0.34, 0.22, 1.0],
                    shirt: [0.035, 0.58, 0.79, 1.0],
                    shorts: [0.035, 0.12, 0.36, 1.0],
                    socks: [0.88, 0.90, 0.91, 1.0],
                    boots: [0.035, 0.04, 0.05, 1.0],
                },
                false,
            )?,
            make_player(
                PlayerColors {
                    skin: [0.63, 0.40, 0.27, 1.0],
                    shirt: [0.12, 0.74, 0.31, 1.0],
                    shorts: [0.05, 0.24, 0.12, 1.0],
                    socks: [0.12, 0.74, 0.31, 1.0],
                    boots: [0.035, 0.04, 0.05, 1.0],
                },
                true,
            )?,
        ];
        let ball_model = football_ball(0.11, [0.95, 0.94, 0.86, 1.0], [0.055, 0.06, 0.08, 1.0]);
        let marker_model = box_mesh(Vec3::new(1.05, 0.035, 1.05), [0.95, 0.77, 0.05, 1.0]);
        let (msaa_texture, msaa_view, depth_texture, depth_view) = create_targets(&device, &config);
        let dynamic_vertex = create_sized_buffer(
            &device,
            "dynamic-world-vertices",
            6_000_000,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let dynamic_index = create_sized_buffer(
            &device,
            "dynamic-world-indices",
            2_000_000,
            wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        );
        let ui_vertex = create_sized_buffer(
            &device,
            "hud-vertices",
            2_000_000,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let ui_index = create_sized_buffer(
            &device,
            "hud-indices",
            1_000_000,
            wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        );

        Ok(Self {
            surface,
            device,
            queue,
            config,
            adapter,
            world_pipeline,
            shadow_pipeline,
            ui_pipeline,
            camera_buffer,
            camera_bind_group,
            shadow_bind_group,
            shadow_view,
            _shadow_texture: shadow_texture,
            _shadow_sampler: shadow_sampler,
            ui_buffer,
            ui_bind_group,
            static_vertex,
            static_index,
            static_index_count: static_mesh.indices.len() as u32,
            dynamic_vertex,
            dynamic_index,
            ui_vertex,
            ui_index,
            msaa_texture,
            msaa_view,
            depth_texture,
            depth_view,
            player_models,
            catalog_models,
            ball_model,
            marker_model,
            dynamic_vertices: Vec::with_capacity(96_000),
            dynamic_indices: Vec::with_capacity(400_000),
            foot_lock: FootLockState::default(),
            last_animated_player: None,
            ui_vertices: Vec::with_capacity(50_000),
            camera_target: Vec3::ZERO,
            size: (size.width.max(1), size.height.max(1)),
            vsync: true,
        })
    }

    /// Reconfigures the surface and depth/MSAA targets after a resize or lost surface.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.size = (width, height);
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        let (msaa_texture, msaa_view, depth_texture, depth_view) =
            create_targets(&self.device, &self.config);
        self.msaa_texture = msaa_texture;
        self.msaa_view = msaa_view;
        self.depth_texture = depth_texture;
        self.depth_view = depth_view;
    }

    /// Reconfigures a temporarily lost or outdated surface without changing its size.
    pub fn reconfigure(&mut self) {
        self.surface.configure(&self.device, &self.config);
    }

    /// Sets FIFO vsync when enabled and the fastest supported immediate mode otherwise.
    pub fn set_vsync(&mut self, enabled: bool) {
        let capabilities = self.surface.get_capabilities(&self.adapter);
        self.config.present_mode = choose_present_mode(&capabilities, enabled);
        self.vsync = enabled;
        self.surface.configure(&self.device, &self.config);
    }

    /// Returns the current vsync state.
    pub fn vsync(&self) -> bool {
        self.vsync
    }

    /// Draws the stadium and match state, then resolves 4× MSAA to the native surface.
    pub fn render(
        &mut self,
        scene: &FrameScene<'_>,
        canvas: &UiCanvas,
    ) -> std::result::Result<RenderStats, wgpu::SurfaceError> {
        self.update_dynamic_geometry(scene).map_err(|error| {
            log::error!("updating animated player geometry failed: {error:#}");
            wgpu::SurfaceError::Other
        })?;
        let desired_target = if scene.viewer_mode {
            Vec3::new(0.0, 0.9, 0.0)
        } else {
            Vec3::new(
                scene.ball_position.x * 0.24,
                0.0,
                scene.ball_position.y * 0.18,
            )
        };
        self.camera_target = self
            .camera_target
            .lerp(desired_target, if scene.viewer_mode { 0.16 } else { 0.045 });
        let camera = make_camera_uniform(
            self.camera_target,
            self.size.0 as f32 / self.size.1.max(1) as f32,
            scene.fly_camera,
            scene.viewer_mode,
        );
        self.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&camera));
        let ui = UiUniform {
            viewport: [self.size.0 as f32, self.size.1 as f32, 0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.ui_buffer, 0, bytemuck::bytes_of(&ui));
        self.ui_vertices.clear();
        self.ui_vertices.extend_from_slice(&canvas.vertices);

        if !self.dynamic_vertices.is_empty() {
            self.queue.write_buffer(
                &self.dynamic_vertex,
                0,
                bytemuck::cast_slice(&self.dynamic_vertices),
            );
            self.queue.write_buffer(
                &self.dynamic_index,
                0,
                bytemuck::cast_slice(&self.dynamic_indices),
            );
        }
        if !self.ui_vertices.is_empty() {
            self.queue
                .write_buffer(&self.ui_vertex, 0, bytemuck::cast_slice(&self.ui_vertices));
            self.queue
                .write_buffer(&self.ui_index, 0, bytemuck::cast_slice(&canvas.indices));
        }

        let output = self.surface.get_current_texture()?;
        let surface_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("football-frame-encoder"),
            });
        self.encode_shadow_pass(&mut encoder);
        {
            let color_attachment = Some(wgpu::RenderPassColorAttachment {
                view: &self.msaa_view,
                depth_slice: None,
                resolve_target: Some(&surface_view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.36,
                        g: 0.58,
                        b: 0.75,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("football-world-and-hud"),
                color_attachments: &[color_attachment],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.world_pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            pass.set_bind_group(1, &self.shadow_bind_group, &[]);
            pass.set_vertex_buffer(0, self.static_vertex.slice(..));
            pass.set_index_buffer(self.static_index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.static_index_count, 0, 0..1);
            let mut draw_calls = 2;
            if !self.dynamic_indices.is_empty() {
                pass.set_vertex_buffer(0, self.dynamic_vertex.slice(..));
                pass.set_index_buffer(self.dynamic_index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..self.dynamic_indices.len() as u32, 0, 0..1);
                draw_calls += 2;
            }
            if !self.ui_vertices.is_empty() && !canvas.indices.is_empty() {
                pass.set_pipeline(&self.ui_pipeline);
                pass.set_bind_group(0, &self.ui_bind_group, &[]);
                pass.set_vertex_buffer(0, self.ui_vertex.slice(..));
                pass.set_index_buffer(self.ui_index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..canvas.indices.len() as u32, 0, 0..1);
                draw_calls += 1;
            }
            let triangles = (self.static_index_count as usize * 2
                + self.dynamic_indices.len() * 2
                + canvas.indices.len())
                / 3;
            drop(pass);
            self.queue.submit(Some(encoder.finish()));
            output.present();
            Ok(RenderStats {
                draw_calls,
                triangles: triangles.min(u32::MAX as usize) as u32,
            })
        }
    }

    /// Renders the current scene to an offscreen PNG using the same 4× MSAA pipeline.
    pub fn screenshot_png(
        &mut self,
        scene: &FrameScene<'_>,
        canvas: &UiCanvas,
        width: u32,
        height: u32,
        path: &Path,
    ) -> Result<()> {
        let width = width.clamp(320, 3840);
        let height = height.clamp(240, 2160);
        self.update_dynamic_geometry(scene)?;
        let target = if scene.viewer_mode {
            Vec3::new(0.0, 0.9, 0.0)
        } else {
            Vec3::new(
                scene.ball_position.x * 0.24,
                0.0,
                scene.ball_position.y * 0.18,
            )
        };
        self.camera_target = self.camera_target.lerp(target, 0.25);
        let camera = make_camera_uniform(
            self.camera_target,
            width as f32 / height as f32,
            scene.fly_camera,
            scene.viewer_mode,
        );
        self.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&camera));
        let ui = UiUniform {
            viewport: [width as f32, height as f32, 0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.ui_buffer, 0, bytemuck::bytes_of(&ui));
        self.ui_vertices.clear();
        self.ui_vertices.extend_from_slice(&canvas.vertices);
        if !self.dynamic_vertices.is_empty() {
            self.queue.write_buffer(
                &self.dynamic_vertex,
                0,
                bytemuck::cast_slice(&self.dynamic_vertices),
            );
            self.queue.write_buffer(
                &self.dynamic_index,
                0,
                bytemuck::cast_slice(&self.dynamic_indices),
            );
        }
        if !self.ui_vertices.is_empty() {
            self.queue
                .write_buffer(&self.ui_vertex, 0, bytemuck::cast_slice(&self.ui_vertices));
            self.queue
                .write_buffer(&self.ui_index, 0, bytemuck::cast_slice(&canvas.indices));
        }

        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let resolved = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screenshot-resolve-target"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let resolved_view = resolved.create_view(&wgpu::TextureViewDescriptor::default());
        let msaa = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screenshot-4x-msaa"),
            size: extent,
            mip_level_count: 1,
            sample_count: SAMPLE_COUNT,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let msaa_view = msaa.create_view(&wgpu::TextureViewDescriptor::default());
        let depth = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screenshot-depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: SAMPLE_COUNT,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("offscreen-screenshot-encoder"),
            });
        self.encode_shadow_pass(&mut encoder);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("offscreen-screenshot-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &msaa_view,
                    depth_slice: None,
                    resolve_target: Some(&resolved_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.36,
                            g: 0.58,
                            b: 0.75,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.world_pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            pass.set_bind_group(1, &self.shadow_bind_group, &[]);
            pass.set_vertex_buffer(0, self.static_vertex.slice(..));
            pass.set_index_buffer(self.static_index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.static_index_count, 0, 0..1);
            if !self.dynamic_indices.is_empty() {
                pass.set_vertex_buffer(0, self.dynamic_vertex.slice(..));
                pass.set_index_buffer(self.dynamic_index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..self.dynamic_indices.len() as u32, 0, 0..1);
            }
            if !self.ui_vertices.is_empty() && !canvas.indices.is_empty() {
                pass.set_pipeline(&self.ui_pipeline);
                pass.set_bind_group(0, &self.ui_bind_group, &[]);
                pass.set_vertex_buffer(0, self.ui_vertex.slice(..));
                pass.set_index_buffer(self.ui_index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..canvas.indices.len() as u32, 0, 0..1);
            }
        }
        let unpadded_bytes_per_row = width
            .checked_mul(4)
            .context("screenshot row size overflow")?;
        let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(alignment) * alignment;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screenshot-readback-buffer"),
            size: u64::from(padded_bytes_per_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &resolved,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            extent,
        );
        self.queue.submit(Some(encoder.finish()));
        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .context("waiting for offscreen GPU readback")?;
        receiver
            .recv()
            .context("receiving screenshot map result")?
            .context("mapping screenshot readback buffer")?;
        let mapped = slice.get_mapped_range();
        let output_len = (unpadded_bytes_per_row as usize)
            .checked_mul(height as usize)
            .context("screenshot pixel size overflow")?;
        let mut pixels = Vec::with_capacity(output_len);
        for row in 0..height as usize {
            let start = row * padded_bytes_per_row as usize;
            pixels.extend_from_slice(&mapped[start..start + unpadded_bytes_per_row as usize]);
        }
        if matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
        }
        drop(mapped);
        readback.unmap();
        let file = File::create(path)
            .with_context(|| format!("creating screenshot {}", path.display()))?;
        let mut encoder = png::Encoder::new(file, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().context("writing PNG header")?;
        writer
            .write_image_data(&pixels)
            .context("writing screenshot pixels")?;
        Ok(())
    }

    fn update_dynamic_geometry(&mut self, scene: &FrameScene<'_>) -> Result<()> {
        self.dynamic_vertices.clear();
        self.dynamic_indices.clear();
        let ball_world_position = Vec3::new(
            scene.ball_position.x,
            scene.ball_position.z,
            scene.ball_position.y,
        );
        let mut controlled_seen = false;
        for player in scene.players {
            let model_index = match (player.team.min(1), player.goalkeeper) {
                (0, false) => 0,
                (0, true) => 1,
                (_, false) => 2,
                (_, true) => 3,
            };
            if player.controlled {
                let marker_transform =
                    Mat4::from_translation(Vec3::new(player.position.x, 0.025, player.position.y));
                append_mesh(
                    &self.marker_model,
                    marker_transform,
                    &mut self.dynamic_vertices,
                    &mut self.dynamic_indices,
                );
            }
            let speed = player.velocity.length();
            let yaw = player.velocity.x.atan2(player.velocity.y);
            let transform =
                Mat4::from_translation(Vec3::new(player.position.x, 0.0, player.position.y))
                    * Mat4::from_rotation_y(yaw);
            if let Some(model) = player
                .catalog_index
                .and_then(|index| self.catalog_models.get(index))
            {
                append_mesh(
                    model,
                    transform,
                    &mut self.dynamic_vertices,
                    &mut self.dynamic_indices,
                );
            } else if player.controlled {
                controlled_seen = true;
                let identity = (player.team.min(1), player.player_id);
                if self.last_animated_player != Some(identity) {
                    self.foot_lock.reset();
                }
                self.last_animated_player = Some(identity);
                let phase = scene.time * (1.6 + speed * 0.38) * std::f32::consts::TAU;
                let model = &mut self.player_models[model_index];
                if let Some(kick_time) = player.kick_time {
                    model.update_kick(
                        kick_time,
                        speed,
                        phase,
                        transform,
                        ball_world_position,
                        &mut self.foot_lock,
                    )?;
                } else {
                    model.update_locomotion(speed, phase, transform, &mut self.foot_lock)?;
                }
                append_skinned_mesh(
                    &model.generated.mesh,
                    &model.skinned_positions,
                    &model.skinned_normals,
                    transform,
                    &mut self.dynamic_vertices,
                    &mut self.dynamic_indices,
                );
            } else {
                append_mesh(
                    &self.player_models[model_index].generated.mesh,
                    transform,
                    &mut self.dynamic_vertices,
                    &mut self.dynamic_indices,
                );
            }
        }
        if !controlled_seen {
            self.foot_lock.reset();
            self.last_animated_player = None;
        }
        let ball_position = scene.ball_position;
        let ball_transform =
            Mat4::from_translation(Vec3::new(ball_position.x, ball_position.z, ball_position.y))
                * Mat4::from_rotation_y(scene.time * 1.1);
        append_mesh(
            &self.ball_model,
            ball_transform,
            &mut self.dynamic_vertices,
            &mut self.dynamic_indices,
        );
        if !scene.viewer_mode {
            for (index, net) in scene.nets.iter().enumerate() {
                crate::goal_net::append_net_geometry(
                    net,
                    index == 0,
                    &mut self.dynamic_vertices,
                    &mut self.dynamic_indices,
                );
            }
        }
        Ok(())
    }

    fn encode_shadow_pass(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("directional-shadow-depth-pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.shadow_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.shadow_pipeline);
        pass.set_bind_group(0, &self.camera_bind_group, &[]);
        pass.set_vertex_buffer(0, self.static_vertex.slice(..));
        pass.set_index_buffer(self.static_index.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.static_index_count, 0, 0..1);
        if !self.dynamic_indices.is_empty() {
            pass.set_vertex_buffer(0, self.dynamic_vertex.slice(..));
            pass.set_index_buffer(self.dynamic_index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.dynamic_indices.len() as u32, 0, 0..1);
        }
    }
}

fn make_camera_uniform(
    target: Vec3,
    aspect_ratio: f32,
    fly_camera: Option<FlyCamera>,
    viewer_mode: bool,
) -> CameraUniform {
    let aspect = if aspect_ratio.is_finite() && aspect_ratio > 0.0 {
        aspect_ratio
    } else {
        1.0
    };
    let projection = Mat4::perspective_rh(43.0_f32.to_radians(), aspect, 0.1, 320.0);
    let view_proj = fly_camera.map_or_else(
        || {
            let offset = if viewer_mode {
                Vec3::new(0.0, 9.0, 16.0)
            } else {
                Vec3::new(0.0, 93.0, 76.0)
            };
            let eye = target + offset;
            projection * Mat4::look_at_rh(eye, target, Vec3::Y)
        },
        |camera| camera.view_projection(aspect),
    );
    let sun_direction = Vec3::new(-0.38, 0.84, 0.32).normalize();
    let light_view = Mat4::look_at_rh(sun_direction * 180.0, Vec3::ZERO, Vec3::Y);
    let light_projection = Mat4::orthographic_rh(-130.0, 130.0, -130.0, 130.0, 0.1, 320.0);
    CameraUniform {
        view_proj: view_proj.to_cols_array_2d(),
        light_view_proj: (light_projection * light_view).to_cols_array_2d(),
    }
}

fn choose_present_mode(capabilities: &wgpu::SurfaceCapabilities, vsync: bool) -> wgpu::PresentMode {
    if vsync
        || !capabilities
            .present_modes
            .contains(&wgpu::PresentMode::Immediate)
    {
        wgpu::PresentMode::Fifo
    } else {
        wgpu::PresentMode::Immediate
    }
}

fn create_targets(
    device: &wgpu::Device,
    config: &wgpu::SurfaceConfiguration,
) -> (
    wgpu::Texture,
    wgpu::TextureView,
    wgpu::Texture,
    wgpu::TextureView,
) {
    let size = wgpu::Extent3d {
        width: config.width.max(1),
        height: config.height.max(1),
        depth_or_array_layers: 1,
    };
    let msaa = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("4x-msaa-color-target"),
        size,
        mip_level_count: 1,
        sample_count: SAMPLE_COUNT,
        dimension: wgpu::TextureDimension::D2,
        format: config.format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let msaa_view = msaa.create_view(&wgpu::TextureViewDescriptor::default());
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth-buffer"),
        size,
        mip_level_count: 1,
        sample_count: SAMPLE_COUNT,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
    (msaa, msaa_view, depth, depth_view)
}

fn create_sized_buffer(
    device: &wgpu::Device,
    label: &str,
    size: u64,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage,
        mapped_at_creation: false,
    })
}

fn append_mesh(mesh: &Mesh, transform: Mat4, vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let base = vertices.len() as u32;
    let normal_matrix = transform;
    vertices.extend(mesh.vertices.iter().map(|vertex| {
        let position = transform.transform_point3(vertex.position_vec3());
        let normal = normal_matrix
            .transform_vector3(vertex.normal_vec3())
            .normalize_or_zero();
        Vertex::new(position, normal, vertex.color)
    }));
    indices.extend(mesh.indices.iter().map(|index| base + *index));
}

fn append_skinned_mesh(
    mesh: &Mesh,
    positions: &[Vec3],
    normals: &[Vec3],
    transform: Mat4,
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
) {
    debug_assert_eq!(mesh.vertices.len(), positions.len());
    debug_assert_eq!(mesh.vertices.len(), normals.len());
    let base = vertices.len() as u32;
    let normal_matrix = Mat3::from_mat4(transform).inverse().transpose();
    vertices.extend(mesh.vertices.iter().enumerate().map(|(index, vertex)| {
        let position = transform.transform_point3(positions[index]);
        let normal = normal_matrix.mul_vec3(normals[index]).normalize_or_zero();
        Vertex::new(position, normal, vertex.color)
    }));
    indices.extend(mesh.indices.iter().map(|index| base + *index));
}

fn merge_mesh(output: &mut Mesh, source: &Mesh) -> Result<()> {
    output.merge(source).map_err(anyhow::Error::msg)
}

fn add_translated_box(output: &mut Mesh, center: Vec3, size: Vec3, color: [f32; 4]) -> Result<()> {
    let mut cube = box_mesh(size, color);
    cube.transform(Mat4::from_translation(center));
    merge_mesh(output, &cube)
}

fn build_static_mesh() -> Result<Mesh> {
    let mut mesh = football_pitch(PitchConfig::default());
    let grass_bands = 10;
    for band in 0..grass_bands {
        if band % 2 == 0 {
            let width = 68.0 / grass_bands as f32;
            add_translated_box(
                &mut mesh,
                Vec3::new(0.0, 0.002, -34.0 + (band as f32 + 0.5) * width),
                Vec3::new(105.0, 0.003, width),
                [0.09, 0.42, 0.14, 1.0],
            )?;
        }
    }
    for sign in [-1.0_f32, 1.0] {
        let mut goal = regulation_goal(2.2, 0.06, [0.91, 0.91, 0.86, 1.0]);
        goal.transform(
            Mat4::from_translation(Vec3::new(sign * 53.6, 0.0, 0.0))
                * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2),
        );
        merge_mesh(&mut mesh, &goal)?;
    }
    let stands = stadium_shell(115.0, 78.0, 11.0, 8.0, [0.18, 0.22, 0.28, 1.0]);
    merge_mesh(&mut mesh, &stands)?;
    add_generated_crowd(&mut mesh)?;
    // Four procedural floodlight towers with visible lamp bars.
    for x_sign in [-1.0_f32, 1.0] {
        for z_sign in [-1.0_f32, 1.0] {
            let x = x_sign * 66.0;
            let z = z_sign * 48.0;
            add_translated_box(
                &mut mesh,
                Vec3::new(x, 10.0, z),
                Vec3::new(0.48, 20.0, 0.48),
                [0.24, 0.27, 0.31, 1.0],
            )?;
            add_translated_box(
                &mut mesh,
                Vec3::new(x, 19.5, z),
                Vec3::new(3.5, 0.45, 1.1),
                [0.96, 0.91, 0.69, 1.0],
            )?;
        }
    }
    Ok(mesh)
}

fn add_generated_crowd(mesh: &mut Mesh) -> Result<()> {
    let palette = [
        [0.79, 0.17, 0.11, 1.0],
        [0.10, 0.31, 0.68, 1.0],
        [0.87, 0.78, 0.29, 1.0],
        [0.80, 0.83, 0.81, 1.0],
        [0.11, 0.53, 0.34, 1.0],
        [0.49, 0.26, 0.58, 1.0],
    ];
    let mut serial = 0_u32;
    for row in 0..4 {
        let height = 1.65 + row as f32 * 1.35;
        let z_offset = 39.8 + row as f32 * 0.45;
        for column in 0..150 {
            let x = -54.0 + column as f32 * 0.73;
            for side in [-1.0_f32, 1.0] {
                let color_id = ((serial.wrapping_mul(1_664_525).wrapping_add(1_013_904_223) >> 27)
                    % palette.len() as u32) as usize;
                let color = palette[color_id];
                serial = serial.wrapping_add(1);
                add_translated_box(
                    mesh,
                    Vec3::new(x, height, side * z_offset),
                    Vec3::new(0.31, 0.47, 0.30),
                    color,
                )?;
            }
        }
        let x_offset = 58.0 + row as f32 * 0.42;
        for column in 0..98 {
            let z = -35.0 + column as f32 * 0.72;
            for side in [-1.0_f32, 1.0] {
                let color_id = ((serial
                    .wrapping_mul(2_246_822_519)
                    .wrapping_add(3_266_489_917)
                    >> 27)
                    % palette.len() as u32) as usize;
                let color = palette[color_id];
                serial = serial.wrapping_add(1);
                add_translated_box(
                    mesh,
                    Vec3::new(side * x_offset, height, z),
                    Vec3::new(0.30, 0.47, 0.30),
                    color,
                )?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_stadium_has_valid_geometry_and_expected_bounds() {
        let stadium = build_static_mesh().expect("procedural stadium");
        stadium.validate().expect("valid indices and vertices");
        let bounds = stadium.bounds().expect("non-empty stadium");
        assert!(bounds.min.x < -60.0 && bounds.max.x > 60.0);
        assert!(bounds.max.y > 18.0);
        assert!(stadium.indices.len() > 70_000);
    }

    #[test]
    fn directional_shadow_frustum_contains_the_generated_stadium() {
        let stadium = build_static_mesh().expect("procedural stadium");
        let camera = make_camera_uniform(Vec3::ZERO, 1.0, None, false);
        let light_view_projection = Mat4::from_cols_array_2d(&camera.light_view_proj);
        for vertex in &stadium.vertices {
            let clip = light_view_projection * Vec3::from_array(vertex.position).extend(1.0);
            let ndc = clip.truncate() / clip.w;
            assert!(
                clip.w > 0.0 && ndc.is_finite(),
                "invalid light projection for vertex {:?}",
                vertex.position
            );
            assert!(
                ndc.x.abs() < 0.99 && ndc.y.abs() < 0.99 && (0.0..1.0).contains(&ndc.z),
                "stadium vertex {:?} is outside the shadow frustum at {:?}",
                vertex.position,
                ndc
            );
        }
    }

    #[test]
    fn every_team_mesh_is_valid_and_the_ball_is_small() {
        let models = [
            modelgen::football_player(PlayerColors::default()),
            modelgen::football_player(PlayerColors {
                shirt: [0.9, 0.2, 0.1, 1.0],
                ..PlayerColors::default()
            }),
        ];
        for model in models {
            model.validate().expect("player mesh");
        }
        let ball = football_ball(0.11, [1.0; 4], [0.0, 0.0, 0.0, 1.0]);
        let bounds = ball.bounds().expect("ball mesh");
        assert!(bounds.max.x - bounds.min.x < 0.23);
    }

    #[test]
    fn generated_player_bind_pose_is_identity_and_run_cycle_deforms_vertices() {
        let generated = modelgen::generate_player_model(&modelgen::PlayerAppearance::default())
            .expect("generated player");
        let mut player = RiggedPlayer::new(generated).expect("valid animation rig");
        let mut foot_lock = FootLockState::default();
        player
            .update_locomotion(0.0, 0.0, Mat4::IDENTITY, &mut foot_lock)
            .expect("bind pose skinning");
        for (skinned, original) in player.skinned_positions.iter().zip(&player.bind_positions) {
            assert!(skinned.distance(*original) < 1.0e-4);
        }

        let bind_positions = player.skinned_positions.clone();
        player
            .update_locomotion(6.0, 0.65, Mat4::IDENTITY, &mut foot_lock)
            .expect("running pose skinning");
        assert!(player
            .skinned_positions
            .iter()
            .all(|position| position.is_finite()));
        assert!(player
            .skinned_positions
            .iter()
            .zip(bind_positions)
            .any(|(running, bind)| running.distance(bind) > 0.01));
    }

    #[test]
    fn generated_player_kick_clip_deforms_vertices_with_finite_positions() {
        let generated = modelgen::generate_player_model(&modelgen::PlayerAppearance::default())
            .expect("generated player");
        let mut player = RiggedPlayer::new(generated).expect("valid animation rig");
        let bind_positions = player.bind_positions.clone();
        player
            .update_kick(
                0.42,
                0.0,
                0.0,
                Mat4::IDENTITY,
                Vec3::new(0.0, 0.11, 0.58),
                &mut FootLockState::default(),
            )
            .expect("authored mid-kick pose skinning");
        assert!(player
            .skinned_positions
            .iter()
            .all(|position| position.is_finite()));
        assert!(player
            .skinned_positions
            .iter()
            .zip(bind_positions)
            .any(|(kicking, bind)| kicking.distance(bind) > 0.01));
    }

    #[test]
    fn kick_layer_keeps_the_locomotion_ik_plant_leg_while_animating_the_striking_leg() {
        let generated = modelgen::generate_player_model(&modelgen::PlayerAppearance::default())
            .expect("generated player");
        let mut player = RiggedPlayer::new(generated).expect("valid animation rig");
        player
            .update_kick(
                0.42,
                6.0,
                4.0,
                Mat4::IDENTITY,
                Vec3::new(0.0, 0.11, 0.58),
                &mut FootLockState::default(),
            )
            .expect("masked short-kick pose");

        for bone in 10..=13 {
            assert_eq!(player.pose.bones[bone], player.locomotion_pose.bones[bone]);
        }
        assert_ne!(player.pose.bones[18], player.locomotion_pose.bones[18]);
    }

    #[test]
    fn kick_contact_ik_reaches_the_ball_with_a_smooth_weighted_right_foot_solve() {
        let generated = modelgen::generate_player_model(&modelgen::PlayerAppearance::default())
            .expect("generated player");
        let mut player = RiggedPlayer::new(generated).expect("valid animation rig");
        let root = Mat4::from_translation(Vec3::new(2.0, 0.0, -1.0)) * Mat4::from_rotation_y(0.4);
        let ball_local = Vec3::new(0.0, 0.11, 0.58);
        let ball_world = root.transform_point3(ball_local);
        let ankle_target = ball_local - Vec3::Z * KICK_CONTACT_ANKLE_BACK_OFFSET
            + Vec3::Y * KICK_CONTACT_ANKLE_HEIGHT_ABOVE_BALL;

        player
            .update_kick(
                player.kick_contact_time,
                0.0,
                0.0,
                root,
                ball_world,
                &mut FootLockState::default(),
            )
            .expect("contact-window striking-foot IK");
        evaluate_global_transforms(&player.skeleton, &player.pose, &mut player.global_scratch)
            .expect("final kick transforms");

        let right_ankle = player.global_scratch[20].transform_point3(Vec3::ZERO);
        assert!(right_ankle.distance(ankle_target) < 0.01);
        for bone in 10..=13 {
            assert_eq!(player.pose.bones[bone], player.locomotion_pose.bones[bone]);
        }
        assert!(player
            .skinned_positions
            .iter()
            .all(|position| position.is_finite()));
    }

    #[test]
    fn kick_contact_ik_uses_only_the_smooth_window_around_the_authored_event() {
        let contact_time = 0.42;
        assert_eq!(kick_contact_ik_weight(0.33, contact_time), 0.0);
        assert!((kick_contact_ik_weight(0.38, contact_time) - 0.5).abs() < 1.0e-5);
        assert_eq!(kick_contact_ik_weight(contact_time, contact_time), 1.0);
        assert_eq!(kick_contact_ik_weight(f32::NAN, contact_time), 0.0);

        let make_player = || {
            let generated = modelgen::generate_player_model(&modelgen::PlayerAppearance::default())
                .expect("generated player");
            RiggedPlayer::new(generated).expect("valid animation rig")
        };
        let mut near_ball = make_player();
        let mut different_ball = make_player();
        near_ball
            .update_kick(
                0.33,
                0.0,
                0.0,
                Mat4::IDENTITY,
                Vec3::new(0.0, 0.11, 0.58),
                &mut FootLockState::default(),
            )
            .expect("kick before IK window");
        different_ball
            .update_kick(
                0.33,
                0.0,
                0.0,
                Mat4::IDENTITY,
                Vec3::new(12.0, 1.0, -8.0),
                &mut FootLockState::default(),
            )
            .expect("kick before IK window with different ball");
        assert_eq!(near_ball.pose, different_ball.pose);
    }

    #[test]
    fn kick_pose_crossfades_smoothly_at_both_ends_of_the_clip() {
        let duration = 0.8;
        assert_eq!(kick_blend_weight(0.0, duration), 0.0);
        assert!((kick_blend_weight(0.06, duration) - 0.5).abs() < 1.0e-6);
        assert_eq!(kick_blend_weight(0.12, duration), 1.0);
        assert_eq!(kick_blend_weight(0.42, duration), 1.0);
        assert!((kick_blend_weight(0.74, duration) - 0.5).abs() < 1.0e-6);
        assert_eq!(kick_blend_weight(duration, duration), 0.0);
        assert_eq!(kick_blend_weight(f32::NAN, duration), 0.0);
    }
}

//! Procedural, asset-free footballer generation and a compact appearance catalog.
//!
//! Character geometry uses the modelgen crate's Y-up metre convention. Jersey
//! surfaces are sampled from the generated kit atlas and represented as colored
//! mesh patches for the current vertex-color renderer; the atlas remains
//! available on [`GeneratedPlayer`] for later texture sampling.

use glam::{Mat4, Quat, Vec3};

use super::atlas::{KitAtlas, KitAtlasError, KitPattern};
use super::skeleton::{weights_at, Bone, SkinWeights, BONE_COUNT, PLAYER_SKELETON};
use super::{box_mesh, capsule, cone, cylinder, line, uv_sphere, Mesh, PlayerColors, Vertex};

/// Number of showcase appearances in the generated player catalog.
pub const PLAYER_CATALOG_LEN: usize = 18;

/// Five fully generated hair silhouettes shown by `--viewer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HairStyle {
    /// Close-cropped smooth hair cap.
    Short,
    /// Small tapered spikes across the top.
    Spiky,
    /// Rounded curl clusters.
    Curly,
    /// Full rounded afro silhouette.
    Afro,
    /// Raised central mohawk ridge.
    Mohawk,
}

impl HairStyle {
    /// Every supported hairstyle, in stable catalog order.
    pub const ALL: [Self; 5] = [
        Self::Short,
        Self::Spiky,
        Self::Curly,
        Self::Afro,
        Self::Mohawk,
    ];

    /// Human-readable name for the viewer.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Short => "SHORT",
            Self::Spiky => "SPIKY",
            Self::Curly => "CURLY",
            Self::Afro => "AFRO",
            Self::Mohawk => "MOHAWK",
        }
    }
}

/// One of six deliberately varied generated skin palettes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkinTone {
    /// Light ivory tone.
    Ivory,
    /// Light warm tone.
    Light,
    /// Medium warm tone.
    Warm,
    /// Olive tone.
    Olive,
    /// Deep warm tone.
    Brown,
    /// Deep umber tone.
    Deep,
}

impl SkinTone {
    /// Every supported skin tone, in stable catalog order.
    pub const ALL: [Self; 6] = [
        Self::Ivory,
        Self::Light,
        Self::Warm,
        Self::Olive,
        Self::Brown,
        Self::Deep,
    ];

    /// Returns the generated linear-RGBA skin color.
    pub const fn color(self) -> [f32; 4] {
        match self {
            Self::Ivory => [0.91, 0.74, 0.60, 1.0],
            Self::Light => [0.82, 0.61, 0.45, 1.0],
            Self::Warm => [0.70, 0.47, 0.32, 1.0],
            Self::Olive => [0.57, 0.38, 0.25, 1.0],
            Self::Brown => [0.42, 0.27, 0.18, 1.0],
            Self::Deep => [0.27, 0.17, 0.12, 1.0],
        }
    }

    /// Human-readable name for the viewer.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Ivory => "IVORY",
            Self::Light => "LIGHT",
            Self::Warm => "WARM",
            Self::Olive => "OLIVE",
            Self::Brown => "BROWN",
            Self::Deep => "DEEP",
        }
    }
}

/// All model inputs needed to generate one unique player appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerAppearance {
    /// Body, clothing, socks, and boot colors.
    pub colors: PlayerColors,
    /// Contrasting jersey-pattern and sock-trim color.
    pub accent_color: [f32; 4],
    /// Procedural hair color.
    pub hair_color: [f32; 4],
    /// Goalkeeper glove color; used only for goalkeeper variants.
    pub glove_color: [f32; 4],
    /// Selected hair silhouette.
    pub hair_style: HairStyle,
    /// Palette label corresponding to `colors.skin`.
    pub skin_tone: SkinTone,
    /// Jersey pattern used for atlas generation and visible shirt panels.
    pub kit_pattern: KitPattern,
    /// Shirt number, inclusive range 1–99.
    pub shirt_number: u8,
    /// Final player height in metres, inclusive range 1.65–1.95.
    pub height_m: f32,
    /// Add padded gloves and use a distinct goalkeeper kit.
    pub goalkeeper: bool,
}

impl Default for PlayerAppearance {
    fn default() -> Self {
        let colors = PlayerColors {
            skin: SkinTone::Warm.color(),
            ..PlayerColors::default()
        };
        Self {
            colors,
            accent_color: [0.95, 0.92, 0.82, 1.0],
            hair_color: [0.10, 0.055, 0.035, 1.0],
            glove_color: [0.95, 0.78, 0.08, 1.0],
            hair_style: HairStyle::Short,
            skin_tone: SkinTone::Warm,
            kit_pattern: KitPattern::Solid,
            shirt_number: 10,
            height_m: 1.8,
            goalkeeper: false,
        }
    }
}

/// A generated player mesh plus its exact bind rig, weights, and procedural atlas.
#[derive(Clone, Debug)]
pub struct GeneratedPlayer {
    /// Indexed, vertex-colored character mesh.
    pub mesh: Mesh,
    /// Scaled 22-bone bind-pose segments in the same model space as `mesh`.
    pub skeleton: [Bone; BONE_COUNT],
    /// One sparse four-influence skin-weight value per mesh vertex.
    pub skin_weights: Vec<SkinWeights>,
    /// Front/back jersey texture atlas generated entirely from code.
    pub kit_atlas: KitAtlas,
    /// Appearance used to build this player.
    pub appearance: PlayerAppearance,
    /// Actual height of the generated mesh in metres.
    pub height_m: f32,
}

/// Errors from invalid character inputs or invalid generated geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerGenerationError {
    /// Height must be finite and between 1.65 and 1.95 metres.
    InvalidHeight,
    /// Number must be between 1 and 99 inclusive.
    InvalidShirtNumber,
    /// A color channel is non-finite or outside the normalized range.
    InvalidColor,
    /// Procedural atlas construction failed.
    Atlas(KitAtlasError),
    /// Generated geometry failed modelgen validation.
    InvalidMesh,
}

impl std::fmt::Display for PlayerGenerationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidHeight => write!(f, "player height must be in the range 1.65–1.95 m"),
            Self::InvalidShirtNumber => write!(f, "shirt number must be in the range 1–99"),
            Self::InvalidColor => write!(
                f,
                "player color channels must be finite and between 0 and 1"
            ),
            Self::Atlas(error) => write!(f, "could not generate kit atlas: {error:?}"),
            Self::InvalidMesh => write!(f, "generated player mesh did not validate"),
        }
    }
}

impl std::error::Error for PlayerGenerationError {}

/// Builds one complete procedural humanoid and all corresponding rig data.
pub fn generate_player_model(
    appearance: &PlayerAppearance,
) -> Result<GeneratedPlayer, PlayerGenerationError> {
    if !appearance.height_m.is_finite() || !(1.65..=1.95).contains(&appearance.height_m) {
        return Err(PlayerGenerationError::InvalidHeight);
    }
    if !(1..=99).contains(&appearance.shirt_number) {
        return Err(PlayerGenerationError::InvalidShirtNumber);
    }
    let color_groups = [
        appearance.colors.skin,
        appearance.colors.shirt,
        appearance.colors.shorts,
        appearance.colors.socks,
        appearance.colors.boots,
        appearance.accent_color,
        appearance.hair_color,
        appearance.glove_color,
    ];
    if color_groups
        .iter()
        .flatten()
        .any(|channel| !channel.is_finite() || !(0.0..=1.0).contains(channel))
    {
        return Err(PlayerGenerationError::InvalidColor);
    }

    let atlas = KitAtlas::generate(
        128,
        64,
        rgba8(appearance.colors.shirt),
        rgba8(appearance.accent_color),
        appearance.kit_pattern,
        appearance.shirt_number,
    )
    .map_err(PlayerGenerationError::Atlas)?;
    let mut mesh = build_base_mesh(appearance, &atlas);
    let scale = appearance.height_m / 1.8;
    mesh.transform(Mat4::from_scale(Vec3::splat(scale)));
    mesh.validate()
        .map_err(|_| PlayerGenerationError::InvalidMesh)?;
    let skin_weights = mesh
        .vertices
        .iter()
        .map(|vertex| weights_at(vertex.position_vec3() / scale))
        .collect();
    let skeleton = PLAYER_SKELETON.map(|mut bone| {
        bone.start *= scale;
        bone.end *= scale;
        bone
    });
    let actual_height = mesh
        .bounds()
        .map(|bounds| bounds.max.y - bounds.min.y)
        .unwrap_or_default();
    Ok(GeneratedPlayer {
        mesh,
        skeleton,
        skin_weights,
        kit_atlas: atlas,
        appearance: *appearance,
        height_m: actual_height,
    })
}

/// Returns an ordered showcase containing every hairstyle, skin tone, kit pattern,
/// and two goalkeeper variants. The catalog is small enough to render at once.
pub fn player_appearance_catalog() -> Vec<PlayerAppearance> {
    let mut catalog = Vec::with_capacity(PLAYER_CATALOG_LEN);
    for (index, style) in HairStyle::ALL.into_iter().enumerate() {
        let appearance = PlayerAppearance {
            hair_style: style,
            shirt_number: 7 + index as u8,
            ..PlayerAppearance::default()
        };
        catalog.push(appearance);
    }
    for (index, tone) in SkinTone::ALL.into_iter().enumerate() {
        let colors = PlayerColors {
            skin: tone.color(),
            ..PlayerColors::default()
        };
        let appearance = PlayerAppearance {
            colors,
            skin_tone: tone,
            shirt_number: 20 + index as u8,
            ..PlayerAppearance::default()
        };
        catalog.push(appearance);
    }
    for (index, pattern) in [
        KitPattern::Solid,
        KitPattern::VerticalStripes,
        KitPattern::Hoops,
        KitPattern::Halves,
        KitPattern::Sash,
    ]
    .into_iter()
    .enumerate()
    {
        let appearance = PlayerAppearance {
            kit_pattern: pattern,
            shirt_number: 30 + index as u8,
            ..PlayerAppearance::default()
        };
        catalog.push(appearance);
    }
    for (shirt, accent, glove, number) in [
        (
            [0.08, 0.62, 0.26, 1.0],
            [0.96, 0.84, 0.10, 1.0],
            [0.96, 0.84, 0.10, 1.0],
            1,
        ),
        (
            [0.86, 0.28, 0.08, 1.0],
            [0.96, 0.92, 0.82, 1.0],
            [0.12, 0.76, 0.90, 1.0],
            13,
        ),
    ] {
        let colors = PlayerColors {
            shirt,
            shorts: [0.07, 0.09, 0.12, 1.0],
            socks: shirt,
            ..PlayerColors::default()
        };
        let appearance = PlayerAppearance {
            colors,
            accent_color: accent,
            glove_color: glove,
            goalkeeper: true,
            kit_pattern: KitPattern::Halves,
            shirt_number: number,
            ..PlayerAppearance::default()
        };
        catalog.push(appearance);
    }
    catalog
}

fn build_base_mesh(appearance: &PlayerAppearance, atlas: &KitAtlas) -> Mesh {
    let mut mesh = Mesh::new();
    let colors = appearance.colors;
    let front_z = 1.0;

    // Pelvis and torso form the clothing silhouette.
    add_ellipsoid(
        &mut mesh,
        Vec3::new(0.225, 0.155, 0.145),
        Vec3::new(0.0, 0.985, 0.0),
        colors.shorts,
        10,
        16,
    );
    add_ellipsoid(
        &mut mesh,
        Vec3::new(0.255, 0.295, 0.15),
        Vec3::new(0.0, 1.285, 0.0),
        colors.shirt,
        14,
        20,
    );

    // Collar, shoulder caps, short sleeves, and exposed forearms.
    let mut collar = cylinder(0.083, 0.092, 0.035, 12, appearance.accent_color);
    collar.transform(Mat4::from_translation(Vec3::new(0.0, 1.48, 0.0)));
    let _ = mesh.merge(&collar);
    for side in [-1.0, 1.0] {
        let shoulder = Vec3::new(side * 0.235, 1.405, 0.0);
        add_ellipsoid(
            &mut mesh,
            Vec3::new(0.102, 0.11, 0.13),
            shoulder,
            colors.shirt,
            8,
            12,
        );
        add_capsule_between(
            &mut mesh,
            Vec3::new(side * 0.25, 1.41, 0.0),
            Vec3::new(side * 0.39, 1.18, 0.0),
            0.067,
            6,
            colors.shirt,
        );
        add_capsule_between(
            &mut mesh,
            Vec3::new(side * 0.39, 1.17, 0.0),
            Vec3::new(side * 0.49, 0.965, 0.0),
            0.046,
            6,
            colors.skin,
        );
        add_ellipsoid(
            &mut mesh,
            Vec3::new(0.046, 0.061, 0.035),
            Vec3::new(side * 0.50, 0.925, 0.0),
            colors.skin,
            6,
            10,
        );
        add_fingers(&mut mesh, side, colors.skin);
    }

    // Head, ears, neck, eyes, irises, pupils, nose, and mouth.
    add_ellipsoid(
        &mut mesh,
        Vec3::new(0.065, 0.095, 0.066),
        Vec3::new(0.0, 1.515, 0.0),
        colors.skin,
        8,
        12,
    );
    add_ellipsoid(
        &mut mesh,
        Vec3::new(0.12, 0.16, 0.11),
        Vec3::new(0.0, 1.64, 0.0),
        colors.skin,
        12,
        16,
    );
    for side in [-1.0, 1.0] {
        add_ellipsoid(
            &mut mesh,
            Vec3::new(0.021, 0.034, 0.02),
            Vec3::new(side * 0.12, 1.646, 0.0),
            colors.skin,
            7,
            10,
        );
        add_ellipsoid(
            &mut mesh,
            Vec3::new(0.018, 0.012, 0.009),
            Vec3::new(side * 0.045, 1.674, 0.102),
            [0.97, 0.96, 0.88, 1.0],
            6,
            10,
        );
        add_ellipsoid(
            &mut mesh,
            Vec3::new(0.007, 0.009, 0.006),
            Vec3::new(side * 0.044, 1.674, 0.111),
            [0.18, 0.13, 0.09, 1.0],
            5,
            8,
        );
    }
    add_ellipsoid(
        &mut mesh,
        Vec3::new(0.018, 0.026, 0.023),
        Vec3::new(0.0, 1.638, 0.112),
        colors.skin,
        6,
        8,
    );
    line(
        &mut mesh,
        Vec3::new(-0.025, 1.598, 0.105),
        Vec3::new(0.025, 1.598, 0.105),
        0.004,
        Vec3::Y,
        [0.22, 0.075, 0.055, 1.0],
    );
    add_hair(&mut mesh, appearance.hair_style, appearance.hair_color);

    // Atlas-derived colored front/back jersey panels show the kit pattern and number.
    add_jersey_atlas_panels(&mut mesh, atlas, front_z);

    // Shorts legs, anatomical lower legs, socks, trim, boots, laces, and studs.
    for side in [-1.0, 1.0] {
        add_capsule_between(
            &mut mesh,
            Vec3::new(side * 0.115, 0.91, 0.0),
            Vec3::new(side * 0.12, 0.67, 0.0),
            0.079,
            7,
            colors.shorts,
        );
        add_capsule_between(
            &mut mesh,
            Vec3::new(side * 0.12, 0.75, 0.0),
            Vec3::new(side * 0.12, 0.14, 0.0),
            0.058,
            7,
            colors.skin,
        );
        let mut sock = cylinder(0.064, 0.052, 0.49, 12, colors.socks);
        sock.transform(Mat4::from_translation(Vec3::new(side * 0.12, 0.39, 0.0)));
        let _ = mesh.merge(&sock);
        let mut sock_trim = cylinder(0.064, 0.064, 0.025, 12, appearance.accent_color);
        sock_trim.transform(Mat4::from_translation(Vec3::new(side * 0.12, 0.60, 0.0)));
        let _ = mesh.merge(&sock_trim);
        add_boot(&mut mesh, side, colors.boots, appearance.accent_color);
    }

    if appearance.goalkeeper {
        add_goalkeeper_gloves(&mut mesh, appearance.glove_color);
    }
    mesh
}

fn add_ellipsoid(
    mesh: &mut Mesh,
    radii: Vec3,
    center: Vec3,
    color: [f32; 4],
    rings: u32,
    segments: u32,
) {
    let mut ellipsoid = uv_sphere(1.0, rings.min(9), segments.min(12), color);
    ellipsoid.transform(Mat4::from_scale_rotation_translation(
        radii,
        Quat::IDENTITY,
        center,
    ));
    let _ = mesh.merge(&ellipsoid);
}

fn add_capsule_between(
    mesh: &mut Mesh,
    start: Vec3,
    end: Vec3,
    radius: f32,
    segments: u32,
    color: [f32; 4],
) {
    let delta = end - start;
    let length = delta.length();
    if length <= 1.0e-5 {
        return;
    }
    let rotation = Quat::from_rotation_arc(Vec3::Y, delta / length);
    let mut part = capsule(radius, length + radius * 2.0, segments.min(5), color);
    part.transform(Mat4::from_rotation_translation(
        rotation,
        (start + end) * 0.5,
    ));
    let _ = mesh.merge(&part);
}

fn add_fingers(mesh: &mut Mesh, side: f32, color: [f32; 4]) {
    let root = Vec3::new(side * 0.50, 0.905, 0.012);
    for finger in 0..4 {
        let spread = finger as f32 - 1.5;
        let start = root + Vec3::new(side * spread * 0.013, 0.0, 0.0);
        let end = start + Vec3::new(side * spread * 0.009, -0.047 + spread.abs() * 0.008, 0.01);
        add_capsule_between(mesh, start, end, 0.008, 3, color);
    }
    let thumb_start = root + Vec3::new(-side * 0.03, 0.012, 0.0);
    add_capsule_between(
        mesh,
        thumb_start,
        thumb_start + Vec3::new(-side * 0.045, -0.027, 0.0),
        0.009,
        3,
        color,
    );
}

fn add_hair(mesh: &mut Mesh, style: HairStyle, color: [f32; 4]) {
    match style {
        HairStyle::Short => add_ellipsoid(
            mesh,
            Vec3::new(0.121, 0.041, 0.111),
            Vec3::new(0.0, 1.759, -0.001),
            color,
            6,
            10,
        ),
        HairStyle::Spiky => {
            add_ellipsoid(
                mesh,
                Vec3::new(0.12, 0.027, 0.11),
                Vec3::new(0.0, 1.75, 0.0),
                color,
                6,
                10,
            );
            for x in [-0.075, -0.038, 0.0, 0.038, 0.075] {
                let mut spike = cone(0.025, 0.075, 6, color);
                spike.transform(Mat4::from_translation(Vec3::new(x, 1.76, 0.0)));
                let _ = mesh.merge(&spike);
            }
        }
        HairStyle::Curly => {
            for x in [-0.075, -0.025, 0.025, 0.075] {
                for z in [-0.04, 0.025] {
                    add_ellipsoid(
                        mesh,
                        Vec3::splat(0.027),
                        Vec3::new(x, 1.758, z),
                        color,
                        3,
                        5,
                    );
                }
            }
        }
        HairStyle::Afro => {
            add_ellipsoid(
                mesh,
                Vec3::new(0.133, 0.069, 0.121),
                Vec3::new(0.0, 1.735, -0.005),
                color,
                7,
                12,
            );
            for x in [-0.075, -0.025, 0.025, 0.075] {
                add_ellipsoid(
                    mesh,
                    Vec3::splat(0.022),
                    Vec3::new(x, 1.785, 0.0),
                    color,
                    3,
                    5,
                );
            }
        }
        HairStyle::Mohawk => {
            add_ellipsoid(
                mesh,
                Vec3::new(0.12, 0.025, 0.11),
                Vec3::new(0.0, 1.75, 0.0),
                color,
                6,
                10,
            );
            for z in [-0.065, -0.025, 0.015, 0.055] {
                let mut spike = cone(0.025, 0.075, 6, color);
                spike.transform(Mat4::from_translation(Vec3::new(0.0, 1.76, z)));
                let _ = mesh.merge(&spike);
            }
        }
    }
}

fn add_jersey_atlas_panels(mesh: &mut Mesh, atlas: &KitAtlas, _front_z: f32) {
    let columns = 9;
    let rows = 8;
    let panel_width = atlas.width() / 2;
    let panel_height = atlas.height();
    let z_signs = [1.0, -1.0];
    for (panel, z_sign) in z_signs.into_iter().enumerate() {
        let start_x = panel * panel_width;
        for row in 0..rows {
            for column in 0..columns {
                let sx = start_x + ((column * 2 + 1) * panel_width / (columns * 2));
                let sy = ((row * 2 + 1) * panel_height / (rows * 2)).min(panel_height - 1);
                let Some(pixel) = atlas.pixel(sx, sy) else {
                    continue;
                };
                let color = pixel.map(|channel| f32::from(channel) / 255.0);
                let x0 = -1.0 + 2.0 * column as f32 / columns as f32;
                let x1 = -1.0 + 2.0 * (column + 1) as f32 / columns as f32;
                let y0 = row as f32 / rows as f32;
                let y1 = (row + 1) as f32 / rows as f32;
                let p00 = shirt_surface(x0, y0, z_sign);
                let p10 = shirt_surface(x1, y0, z_sign);
                let p11 = shirt_surface(x1, y1, z_sign);
                let p01 = shirt_surface(x0, y1, z_sign);
                if z_sign > 0.0 {
                    append_quad(mesh, [p00, p10, p11, p01], Vec3::Z, color);
                } else {
                    append_quad(mesh, [p00, p01, p11, p10], Vec3::NEG_Z, color);
                }
            }
        }
    }
}

fn shirt_surface(u: f32, v: f32, z_sign: f32) -> Vec3 {
    let half_width = 0.215 * (0.88 + 0.12 * v);
    let x = u * half_width;
    let y = 1.135 + v * 0.335;
    let z = (0.154 * (1.0 - u * u).max(0.0).sqrt() + 0.002) * z_sign;
    Vec3::new(x, y, z)
}

fn append_quad(mesh: &mut Mesh, points: [Vec3; 4], normal: Vec3, color: [f32; 4]) {
    let base = mesh.vertices.len() as u32;
    mesh.vertices.extend(
        points
            .into_iter()
            .map(|point| Vertex::new(point, normal, color)),
    );
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn add_boot(mesh: &mut Mesh, side: f32, color: [f32; 4], accent: [f32; 4]) {
    let x = side * 0.12;
    let mut sole = box_mesh(Vec3::new(0.15, 0.025, 0.27), [0.025, 0.028, 0.035, 1.0]);
    sole.transform(Mat4::from_translation(Vec3::new(x, 0.035, 0.05)));
    let _ = mesh.merge(&sole);
    let mut upper = box_mesh(Vec3::new(0.145, 0.075, 0.255), color);
    upper.transform(Mat4::from_translation(Vec3::new(x, 0.075, 0.05)));
    let _ = mesh.merge(&upper);
    for row in 0..3 {
        let z = 0.105 - row as f32 * 0.045;
        line(
            mesh,
            Vec3::new(x - 0.027, 0.116, z),
            Vec3::new(x + 0.027, 0.116, z),
            0.006,
            Vec3::Z,
            accent,
        );
    }
    for stud in 0..6 {
        let col = (stud % 2) as f32 - 0.5;
        let row = (stud / 2) as f32;
        let mut cleat = cylinder(0.012, 0.012, 0.018, 4, [0.035, 0.04, 0.045, 1.0]);
        cleat.transform(Mat4::from_translation(Vec3::new(
            x + col * 0.08,
            0.012,
            -0.035 + row * 0.075,
        )));
        let _ = mesh.merge(&cleat);
    }
}

fn add_goalkeeper_gloves(mesh: &mut Mesh, color: [f32; 4]) {
    for side in [-1.0, 1.0] {
        add_ellipsoid(
            mesh,
            Vec3::new(0.063, 0.07, 0.045),
            Vec3::new(side * 0.50, 0.925, 0.025),
            color,
            4,
            5,
        );
        for finger in 0..4 {
            let spread = finger as f32 - 1.5;
            let mut finger_mesh = cylinder(0.012, 0.009, 0.055, 4, color);
            finger_mesh.transform(Mat4::from_translation(Vec3::new(
                side * 0.50 + spread * 0.016,
                0.92,
                0.045,
            )));
            let _ = mesh.merge(&finger_mesh);
        }
    }
}

fn rgba8(color: [f32; 4]) -> [u8; 4] {
    color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Keeps the legacy single-color convenience API while using the detailed M2 model.
pub fn football_player(colors: PlayerColors) -> Mesh {
    let appearance = PlayerAppearance {
        colors,
        ..PlayerAppearance::default()
    };
    match generate_player_model(&appearance) {
        Ok(player) => player.mesh,
        Err(_) => {
            let mut mesh = Mesh::new();
            add_ellipsoid(
                &mut mesh,
                Vec3::new(0.12, 0.16, 0.11),
                Vec3::new(0.0, 1.64, 0.0),
                colors.skin,
                8,
                12,
            );
            add_ellipsoid(
                &mut mesh,
                Vec3::new(0.255, 0.295, 0.15),
                Vec3::new(0.0, 1.285, 0.0),
                colors.shirt,
                8,
                12,
            );
            mesh
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn generated_player_meets_triangle_height_and_skinning_requirements() {
        let mut appearances = player_appearance_catalog();
        for height in [1.65, 1.8, 1.95] {
            let appearance = PlayerAppearance {
                height_m: height,
                ..PlayerAppearance::default()
            };
            appearances.push(appearance);
        }
        for appearance in appearances {
            let height = appearance.height_m;
            let player = generate_player_model(&appearance).expect("valid player");
            let triangles = player.mesh.indices.len() / 3;
            assert!(
                (3000..=6000).contains(&triangles),
                "triangle count {triangles} for {:?}",
                appearance.hair_style
            );
            assert!((player.height_m - height).abs() < 0.01);
            assert_eq!(player.skeleton.len(), 22);
            assert_eq!(player.skin_weights.len(), player.mesh.vertices.len());
            assert!(player
                .skin_weights
                .iter()
                .all(|weight| weight.is_valid(1e-5)));
            assert!(player.mesh.validate().is_ok());
        }
    }

    #[test]
    fn appearance_catalog_covers_every_required_variant() {
        let catalog = player_appearance_catalog();
        assert_eq!(catalog.len(), PLAYER_CATALOG_LEN);
        assert_eq!(
            catalog
                .iter()
                .map(|item| item.hair_style)
                .collect::<HashSet<_>>()
                .len(),
            5
        );
        assert_eq!(
            catalog
                .iter()
                .map(|item| item.skin_tone)
                .collect::<HashSet<_>>()
                .len(),
            6
        );
        assert_eq!(
            catalog
                .iter()
                .map(|item| item.kit_pattern)
                .collect::<HashSet<_>>()
                .len(),
            5
        );
        assert_eq!(catalog.iter().filter(|item| item.goalkeeper).count(), 2);
        assert!(catalog
            .iter()
            .all(|item| (1..=99).contains(&item.shirt_number)));
    }

    #[test]
    fn invalid_appearance_inputs_are_rejected() {
        let mut appearance = PlayerAppearance {
            height_m: 2.0,
            ..PlayerAppearance::default()
        };
        assert_eq!(
            generate_player_model(&appearance).unwrap_err(),
            PlayerGenerationError::InvalidHeight
        );
        appearance.height_m = 1.8;
        appearance.shirt_number = 0;
        assert_eq!(
            generate_player_model(&appearance).unwrap_err(),
            PlayerGenerationError::InvalidShirtNumber
        );
        appearance.shirt_number = 10;
        appearance.colors.skin[0] = f32::NAN;
        assert_eq!(
            generate_player_model(&appearance).unwrap_err(),
            PlayerGenerationError::InvalidColor
        );
    }
}

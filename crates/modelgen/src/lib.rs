#![forbid(unsafe_code)]
//! Low-level procedural triangle meshes for football environments and characters.
//!
//! Coordinates use Y-up, with the pitch lying in XZ. All generated geometry is
//! composed of indexed triangles and uses no engine-specific types.

use glam::{Mat4, Vec3};

/// A packed vertex with position, unit normal, and linear RGBA color.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// World-space position.
    pub position: [f32; 3],
    /// Surface normal (normally unit length).
    pub normal: [f32; 3],
    /// Linear red, green, blue, alpha channels.
    pub color: [f32; 4],
}
impl Vertex {
    /// Constructs a vertex from glam vectors.
    pub fn new(position: Vec3, normal: Vec3, color: [f32; 4]) -> Self {
        Self {
            position: position.to_array(),
            normal: normal.normalize_or_zero().to_array(),
            color,
        }
    }
    /// Returns the position as a glam vector.
    pub fn position_vec3(&self) -> Vec3 {
        Vec3::from_array(self.position)
    }
    /// Returns the normal as a glam vector.
    pub fn normal_vec3(&self) -> Vec3 {
        Vec3::from_array(self.normal)
    }
}

/// Indexed triangle mesh.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    /// Per-vertex position, normal, and color data.
    pub vertices: Vec<Vertex>,
    /// Triangle indices; each consecutive group of three forms a face.
    pub indices: Vec<u32>,
}
impl Mesh {
    /// Creates an empty mesh.
    pub fn new() -> Self {
        Self::default()
    }
    /// Checks triangle alignment, index ranges, finite attributes, and nonzero normals.
    pub fn validate(&self) -> Result<(), String> {
        if !self.indices.len().is_multiple_of(3) {
            return Err("index count is not a multiple of three".into());
        }
        for (i, v) in self.vertices.iter().enumerate() {
            if v.position
                .iter()
                .chain(v.normal.iter())
                .chain(v.color.iter())
                .any(|x| !x.is_finite())
            {
                return Err(format!("vertex {i} contains non-finite data"));
            }
            if Vec3::from_array(v.normal).length_squared() < 1.0e-12 {
                return Err(format!("vertex {i} has a zero normal"));
            }
        }
        if self
            .indices
            .iter()
            .any(|&i| i as usize >= self.vertices.len())
        {
            return Err("index out of range".into());
        }
        Ok(())
    }
    /// Appends another mesh, offsetting its indices.
    pub fn merge(&mut self, other: &Mesh) -> Result<(), String> {
        let base = u32::try_from(self.vertices.len()).map_err(|_| "too many vertices")?;
        if other.vertices.len() > (u32::MAX - base) as usize {
            return Err("too many vertices".into());
        }
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|i| i + base));
        Ok(())
    }
    /// Applies an affine transform and inverse-transpose normal transform in place.
    pub fn transform(&mut self, transform: Mat4) {
        let normal_matrix = transform.inverse().transpose();
        for v in &mut self.vertices {
            v.position = transform
                .transform_point3(Vec3::from_array(v.position))
                .to_array();
            v.normal = normal_matrix
                .transform_vector3(Vec3::from_array(v.normal))
                .normalize_or_zero()
                .to_array();
        }
    }
    /// Returns the axis-aligned bounds, or `None` for an empty mesh.
    pub fn bounds(&self) -> Option<Bounds> {
        let first = self.vertices.first()?;
        let mut b = Bounds {
            min: Vec3::from_array(first.position),
            max: Vec3::from_array(first.position),
        };
        for v in &self.vertices[1..] {
            let p = Vec3::from_array(v.position);
            b.min = b.min.min(p);
            b.max = b.max.max(p);
        }
        Some(b)
    }
    /// Recomputes smooth area-weighted normals from indexed triangles.
    pub fn recompute_smooth_normals(&mut self) {
        let mut normals = vec![Vec3::ZERO; self.vertices.len()];
        for t in self.indices.chunks_exact(3) {
            let a = t[0] as usize;
            let b = t[1] as usize;
            let c = t[2] as usize;
            let n = (Vec3::from_array(self.vertices[b].position)
                - Vec3::from_array(self.vertices[a].position))
            .cross(
                Vec3::from_array(self.vertices[c].position)
                    - Vec3::from_array(self.vertices[a].position),
            );
            normals[a] += n;
            normals[b] += n;
            normals[c] += n;
        }
        for (v, n) in self.vertices.iter_mut().zip(normals) {
            v.normal = n.normalize_or_zero().to_array();
        }
    }
    /// Creates a non-index-shared mesh with a single face normal per triangle.
    pub fn flat_shaded(&self) -> Self {
        let mut out = Self::new();
        for t in self.indices.chunks_exact(3) {
            let Some((&ia, &ib)) = t.split_first().and_then(|(a, r)| r.first().map(|b| (a, b)))
            else {
                continue;
            };
            let ic = t[2] as usize;
            let a = self.vertices[ia as usize];
            let b = self.vertices[ib as usize];
            let c = self.vertices[ic];
            let n = (b.position_vec3() - a.position_vec3())
                .cross(c.position_vec3() - a.position_vec3())
                .normalize_or_zero();
            let base = out.vertices.len() as u32;
            for mut v in [a, b, c] {
                v.normal = n.to_array();
                out.vertices.push(v);
            }
            out.indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
        out
    }
}

/// Axis-aligned bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    /// Minimum corner.
    pub min: Vec3,
    /// Maximum corner.
    pub max: Vec3,
}

/// Generates a UV sphere centered at the origin.
pub fn uv_sphere(radius: f32, rings: u32, segments: u32, color: [f32; 4]) -> Mesh {
    let mut m = Mesh::new();
    if radius <= 0.0 || rings < 2 || segments < 3 {
        return m;
    }
    for r in 0..=rings {
        let v = r as f32 / rings as f32;
        let phi = std::f32::consts::PI * v;
        for s in 0..=segments {
            let u = s as f32 / segments as f32;
            let theta = std::f32::consts::TAU * u;
            let n = Vec3::new(phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin());
            m.vertices.push(Vertex::new(n * radius, n, color));
        }
    }
    let stride = segments + 1;
    for r in 0..rings {
        for s in 0..segments {
            let a = r * stride + s;
            let b = a + stride;
            m.indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    m
}

/// Generates a centered axis-aligned box with independent face normals.
pub fn box_mesh(size: Vec3, color: [f32; 4]) -> Mesh {
    let mut m = Mesh::new();
    let h = size.abs() * 0.5;
    let faces = [
        (Vec3::X, Vec3::Y, Vec3::Z),
        (Vec3::NEG_X, Vec3::Y, Vec3::NEG_Z),
        (Vec3::Y, Vec3::Z, Vec3::X),
        (Vec3::NEG_Y, Vec3::Z, Vec3::NEG_X),
        (Vec3::Z, Vec3::X, Vec3::Y),
        (Vec3::NEG_Z, Vec3::X, Vec3::NEG_Y),
    ];
    for (n, u, v) in faces {
        let c = n * h;
        let du = u * h;
        let dv = v * h;
        let base = m.vertices.len() as u32;
        for p in [c - du - dv, c + du - dv, c + du + dv, c - du + dv] {
            m.vertices.push(Vertex::new(p, n, color));
        }
        m.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    m
}

/// Generates a vertical cylinder or cone centered on the origin's XZ axis.
pub fn cylinder(
    radius_bottom: f32,
    radius_top: f32,
    height: f32,
    segments: u32,
    color: [f32; 4],
) -> Mesh {
    let mut m = Mesh::new();
    if radius_bottom < 0.0 || radius_top < 0.0 || height <= 0.0 || segments < 3 {
        return m;
    }
    let y0 = -height * 0.5;
    let y1 = height * 0.5;
    for i in 0..=segments {
        let a = std::f32::consts::TAU * i as f32 / segments as f32;
        let (s, c) = a.sin_cos();
        let slope = (radius_bottom - radius_top) / height;
        let n = Vec3::new(c, slope, s).normalize();
        m.vertices.push(Vertex::new(
            Vec3::new(radius_bottom * c, y0, radius_bottom * s),
            n,
            color,
        ));
        m.vertices.push(Vertex::new(
            Vec3::new(radius_top * c, y1, radius_top * s),
            n,
            color,
        ));
    }
    for i in 0..segments {
        let a = 2 * i;
        m.indices
            .extend_from_slice(&[a, a + 1, a + 2, a + 1, a + 3, a + 2]);
    }
    for (y, r, up) in [(y0, radius_bottom, false), (y1, radius_top, true)] {
        if r == 0.0 {
            continue;
        }
        let center = m.vertices.len() as u32;
        let n = if up { Vec3::Y } else { Vec3::NEG_Y };
        m.vertices
            .push(Vertex::new(Vec3::new(0.0, y, 0.0), n, color));
        let rim = m.vertices.len() as u32;
        for i in 0..=segments {
            let a = std::f32::consts::TAU * i as f32 / segments as f32;
            m.vertices.push(Vertex::new(
                Vec3::new(r * a.cos(), y, r * a.sin()),
                n,
                color,
            ));
        }
        for i in 0..segments {
            if up {
                m.indices.extend_from_slice(&[center, rim + i, rim + i + 1]);
            } else {
                m.indices.extend_from_slice(&[center, rim + i + 1, rim + i]);
            }
        }
    }
    m
}
/// Generates a cylinder primitive.
pub fn cylinder_mesh(radius: f32, height: f32, segments: u32, color: [f32; 4]) -> Mesh {
    cylinder(radius, radius, height, segments, color)
}
/// Generates a cone primitive, with its point at the top.
pub fn cone(radius: f32, height: f32, segments: u32, color: [f32; 4]) -> Mesh {
    cylinder(radius, 0.0, height, segments, color)
}
/// Generates a capsule approximation from a cylinder and two hemispherical ends.
pub fn capsule(radius: f32, height: f32, segments: u32, color: [f32; 4]) -> Mesh {
    let mut out = Mesh::new();
    if radius <= 0.0 || height <= 0.0 {
        return out;
    }
    let half = (height * 0.5 - radius).max(0.0);
    let body = cylinder_mesh(radius, (2.0 * half).max(0.001), segments, color);
    let _ = out.merge(&body);
    for sign in [-1.0, 1.0] {
        let mut cap = uv_sphere(radius, 8, segments.max(3), color);
        for v in &mut cap.vertices {
            let mut p = v.position_vec3();
            if sign < 0.0 && p.y > 0.0 {
                p.y = 0.0;
            }
            if sign > 0.0 && p.y < 0.0 {
                p.y = 0.0;
            }
            p.y += sign * half;
            v.position = p.to_array();
        }
        let _ = out.merge(&cap);
    }
    out
}

/// Appends a line as a rectangular ribbon in the requested facing direction.
pub fn line(mesh: &mut Mesh, a: Vec3, b: Vec3, width: f32, facing: Vec3, color: [f32; 4]) {
    let d = b - a;
    let side = d.cross(facing).normalize_or_zero() * (width.max(0.0) * 0.5);
    if side.length_squared() == 0.0 {
        return;
    }
    let n = side.cross(d).normalize_or_zero();
    let base = mesh.vertices.len() as u32;
    for p in [a - side, a + side, b + side, b - side] {
        mesh.vertices.push(Vertex::new(p, n, color));
    }
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}
/// Builder for a connected series of rectangular line segments.
#[derive(Clone, Debug)]
pub struct LineStripBuilder {
    points: Vec<Vec3>,
    width: f32,
    facing: Vec3,
    color: [f32; 4],
}
impl LineStripBuilder {
    /// Starts an empty line-strip builder.
    pub fn new(width: f32, facing: Vec3, color: [f32; 4]) -> Self {
        Self {
            points: Vec::new(),
            width,
            facing,
            color,
        }
    }
    /// Adds a point to the strip.
    pub fn point(mut self, p: Vec3) -> Self {
        self.points.push(p);
        self
    }
    /// Generates the strip mesh.
    pub fn build(&self) -> Mesh {
        let mut m = Mesh::new();
        for w in self.points.windows(2) {
            line(&mut m, w[0], w[1], self.width, self.facing, self.color);
        }
        m
    }
}

/// Football pitch and surrounding playing-surface markings.
#[derive(Clone, Copy, Debug)]
pub struct PitchConfig {
    /// Pitch length along X in metres.
    pub length: f32,
    /// Pitch width along Z in metres.
    pub width: f32,
    /// Grass base color.
    pub grass: [f32; 4],
    /// Line color.
    pub line_color: [f32; 4],
}
impl Default for PitchConfig {
    fn default() -> Self {
        Self {
            length: 105.0,
            width: 68.0,
            grass: [0.08, 0.38, 0.12, 1.0],
            line_color: [0.95, 0.96, 0.88, 1.0],
        }
    }
}
/// Builds a grass slab and readable boundary, halfway, center-circle, and box markings.
pub fn football_pitch(config: PitchConfig) -> Mesh {
    let mut m = box_mesh(Vec3::new(config.length, 0.12, config.width), config.grass);
    m.transform(Mat4::from_translation(Vec3::new(0.0, -0.06, 0.0)));
    let y = 0.002;
    let hx = config.length * 0.5;
    let hz = config.width * 0.5;
    let w = 0.10;
    let corners = [
        Vec3::new(-hx, y, -hz),
        Vec3::new(hx, y, -hz),
        Vec3::new(hx, y, hz),
        Vec3::new(-hx, y, hz),
    ];
    for i in 0..4 {
        line(
            &mut m,
            corners[i],
            corners[(i + 1) % 4],
            w,
            Vec3::Y,
            config.line_color,
        );
    }
    line(
        &mut m,
        Vec3::new(0.0, y, -hz),
        Vec3::new(0.0, y, hz),
        w,
        Vec3::Y,
        config.line_color,
    );
    let segments = 64;
    let mut pts = Vec::new();
    for i in 0..=segments {
        let a = std::f32::consts::TAU * i as f32 / segments as f32;
        pts.push(Vec3::new(9.15 * a.cos(), y, 9.15 * a.sin()));
    }
    for p in pts.windows(2) {
        line(&mut m, p[0], p[1], w, Vec3::Y, config.line_color);
    }
    for sign in [-1.0, 1.0] {
        let x = sign * hx;
        let inner = x - sign * 16.5;
        let z = 20.16;
        let p = [
            Vec3::new(x, y, -z),
            Vec3::new(inner, y, -z),
            Vec3::new(inner, y, z),
            Vec3::new(x, y, z),
        ];
        for i in 0..4 {
            line(&mut m, p[i], p[(i + 1) % 4], w, Vec3::Y, config.line_color);
        }
    }
    m
}

/// Adds simple posts and a crossbar at a goal location.
pub fn goal(width: f32, height: f32, depth: f32, post_radius: f32, color: [f32; 4]) -> Mesh {
    let mut m = Mesh::new();
    let x = width * 0.5;
    for z in [-depth * 0.5, depth * 0.5] {
        let mut p = cylinder_mesh(post_radius, height, 12, color);
        p.transform(Mat4::from_translation(Vec3::new(0.0, height * 0.5, z)));
        let _ = m.merge(&p);
    }
    let mut bar = cylinder_mesh(post_radius, width, 12, color);
    bar.transform(
        Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2)
            * Mat4::from_translation(Vec3::new(0.0, height, 0.0)),
    );
    let _ = m.merge(&bar);
    let _ = x;
    m
}
/// Regulation-sized goal frame (7.32 m wide, 2.44 m high).
pub fn regulation_goal(depth: f32, post_radius: f32, color: [f32; 4]) -> Mesh {
    goal(7.32, 2.44, depth, post_radius, color)
}
/// A lightweight stadium shell: four outer grandstand banks around a pitch-sized opening.
pub fn stadium_shell(
    length: f32,
    width: f32,
    height: f32,
    thickness: f32,
    color: [f32; 4],
) -> Mesh {
    let mut m = Mesh::new();
    for (size, pos) in [
        (
            Vec3::new(length, height, thickness),
            Vec3::new(0.0, height * 0.5, -width * 0.5 - thickness * 0.5),
        ),
        (
            Vec3::new(length, height, thickness),
            Vec3::new(0.0, height * 0.5, width * 0.5 + thickness * 0.5),
        ),
        (
            Vec3::new(thickness, height, width),
            Vec3::new(-length * 0.5 - thickness * 0.5, height * 0.5, 0.0),
        ),
        (
            Vec3::new(thickness, height, width),
            Vec3::new(length * 0.5 + thickness * 0.5, height * 0.5, 0.0),
        ),
    ] {
        let mut b = box_mesh(size, color);
        b.transform(Mat4::from_translation(pos));
        let _ = m.merge(&b);
    }
    m
}

/// Colors used by the stylized football player generator.
#[derive(Clone, Copy, Debug)]
pub struct PlayerColors {
    /// Skin tone.
    pub skin: [f32; 4],
    /// Shirt color.
    pub shirt: [f32; 4],
    /// Shorts color.
    pub shorts: [f32; 4],
    /// Socks color.
    pub socks: [f32; 4],
    /// Boot color.
    pub boots: [f32; 4],
}
impl Default for PlayerColors {
    fn default() -> Self {
        Self {
            skin: [0.72, 0.43, 0.28, 1.0],
            shirt: [0.85, 0.08, 0.06, 1.0],
            shorts: [0.06, 0.12, 0.75, 1.0],
            socks: [0.9, 0.9, 0.85, 1.0],
            boots: [0.04, 0.04, 0.05, 1.0],
        }
    }
}
fn add_shape(out: &mut Mesh, mut m: Mesh, pos: Vec3) {
    m.transform(Mat4::from_translation(pos));
    let _ = out.merge(&m);
}
/// Builds a readable approximately 1.8 m tall stylized humanoid player at the origin.
pub fn football_player(colors: PlayerColors) -> Mesh {
    let mut m = Mesh::new();
    add_shape(
        &mut m,
        uv_sphere(0.12, 8, 12, colors.skin),
        Vec3::new(0.0, 1.68, 0.0),
    );
    add_shape(
        &mut m,
        cylinder(0.24, 0.18, 0.48, 12, colors.shirt),
        Vec3::new(0.0, 1.32, 0.0),
    );
    add_shape(
        &mut m,
        box_mesh(Vec3::new(0.38, 0.20, 0.24), colors.shorts),
        Vec3::new(0.0, 0.98, 0.0),
    );
    for s in [-1.0, 1.0] {
        add_shape(
            &mut m,
            cylinder(0.075, 0.06, 0.60, 10, colors.socks),
            Vec3::new(s * 0.11, 0.58, 0.0),
        );
        add_shape(
            &mut m,
            box_mesh(Vec3::new(0.13, 0.09, 0.25), colors.boots),
            Vec3::new(s * 0.11, 0.045, 0.04),
        );
        let mut arm = capsule(0.065, 0.54, 10, colors.skin);
        arm.transform(Mat4::from_rotation_z(s * 0.18));
        add_shape(&mut m, arm, Vec3::new(s * 0.29, 1.33, 0.0));
    }
    m
}
/// Builds a colored football with a dark panel pattern approximation.
pub fn football_ball(radius: f32, base: [f32; 4], panel: [f32; 4]) -> Mesh {
    let mut m = uv_sphere(radius, 16, 24, base);
    let panel_mesh = uv_sphere(radius * 1.006, 4, 6, panel);
    let _ = m.merge(&panel_mesh);
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn primitives_validate_and_normals() {
        for m in [
            uv_sphere(1.0, 12, 24, [1.0; 4]),
            box_mesh(Vec3::ONE, [1.0; 4]),
            cylinder(1.0, 0.0, 2.0, 16, [1.0; 4]),
            capsule(0.3, 1.5, 12, [1.0; 4]),
        ] {
            m.validate().expect("mesh valid");
            for v in m.vertices {
                assert!((v.normal_vec3().length() - 1.0).abs() < 1e-4);
            }
        }
    }
    #[test]
    fn sphere_geometry() {
        let m = uv_sphere(2.0, 8, 16, [1.0; 4]);
        assert_eq!(m.vertices.len(), 9 * 17);
        assert!((m.bounds().expect("bounds").max.y - 2.0).abs() < 1e-5);
        assert!((m.vertices[3 * 17 + 4].position_vec3().length() - 2.0).abs() < 1e-5);
    }
    #[test]
    fn player_height() {
        let b = football_player(PlayerColors::default())
            .bounds()
            .expect("player bounds");
        assert!((b.max.y - b.min.y - 1.8).abs() < 0.04);
    }
    #[test]
    fn merging_and_transform() {
        let mut m = uv_sphere(1.0, 4, 8, [1.0; 4]);
        let n = box_mesh(Vec3::ONE, [1.0; 4]);
        m.merge(&n).expect("merge");
        m.transform(Mat4::from_translation(Vec3::Y));
        m.validate().expect("valid");
    }
}

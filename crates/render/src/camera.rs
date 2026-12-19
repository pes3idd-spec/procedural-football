use glam::{Mat4, Vec2, Vec3};

const CAMERA_FOV_RADIANS: f32 = 43.0_f32.to_radians();
const CAMERA_NEAR: f32 = 0.1;
const CAMERA_FAR: f32 = 320.0;
const MAX_PITCH: f32 = 1.45;
const TURN_RADIANS_PER_SECOND: f32 = 1.8;
const MAX_FRAME_DELTA: f32 = 0.1;

/// Keyboard-fly camera state in the game's Y-up world coordinates.
///
/// Positive local movement Z moves forward; look delta X rotates yaw and Y rotates pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyCamera {
    position: Vec3,
    yaw: f32,
    pitch: f32,
}

impl Default for FlyCamera {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 26.0, 72.0),
            yaw: 0.0,
            pitch: -0.24,
        }
    }
}

impl FlyCamera {
    /// Creates a fly camera, sanitizing invalid angles and clamping pitch away from singularity.
    pub fn new(position: Vec3, yaw: f32, pitch: f32) -> Self {
        Self {
            position: if position.is_finite() {
                position
            } else {
                Vec3::new(0.0, 26.0, 72.0)
            },
            yaw: (if yaw.is_finite() { yaw } else { 0.0 }).rem_euclid(std::f32::consts::TAU),
            pitch: if pitch.is_finite() { pitch } else { 0.0 }.clamp(-MAX_PITCH, MAX_PITCH),
        }
    }

    /// Advances the camera by a local movement vector and yaw/pitch look input.
    ///
    /// Movement is normalized so diagonal travel is not faster. Invalid inputs are ignored,
    /// and frame delta is capped to prevent jumps after a stall or window drag.
    pub fn update(&mut self, movement: Vec3, look: Vec2, dt: f32, speed: f32) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_FRAME_DELTA)
        } else {
            0.0
        };
        if dt == 0.0 {
            return;
        }
        if look.is_finite() {
            self.yaw = (self.yaw + look.x * TURN_RADIANS_PER_SECOND * dt)
                .rem_euclid(std::f32::consts::TAU);
            self.pitch =
                (self.pitch + look.y * TURN_RADIANS_PER_SECOND * dt).clamp(-MAX_PITCH, MAX_PITCH);
        }
        if !movement.is_finite() || !speed.is_finite() || speed <= 0.0 {
            return;
        }
        let forward = self.forward();
        let right = Vec3::new(self.yaw.cos(), 0.0, self.yaw.sin());
        let direction = right * movement.x + Vec3::Y * movement.y + forward * movement.z;
        if direction.length_squared() > 1.0 {
            self.position += direction.normalize() * speed * dt;
        } else {
            self.position += direction * speed * dt;
        }
    }

    /// Returns the view-projection matrix for this camera at the requested aspect ratio.
    pub fn view_projection(self, aspect_ratio: f32) -> Mat4 {
        let aspect = if aspect_ratio.is_finite() && aspect_ratio > 0.0 {
            aspect_ratio
        } else {
            1.0
        };
        let projection = Mat4::perspective_rh(CAMERA_FOV_RADIANS, aspect, CAMERA_NEAR, CAMERA_FAR);
        projection * Mat4::look_at_rh(self.position, self.position + self.forward(), Vec3::Y)
    }

    /// Returns the camera position in world coordinates.
    pub fn position(self) -> Vec3 {
        self.position
    }

    fn forward(self) -> Vec3 {
        let cos_pitch = self.pitch.cos();
        Vec3::new(
            self.yaw.sin() * cos_pitch,
            self.pitch.sin(),
            -self.yaw.cos() * cos_pitch,
        )
        .normalize_or_zero()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_camera_looks_into_the_pitch_and_produces_finite_matrices() {
        let camera = FlyCamera::default();
        let matrix = camera.view_projection(16.0 / 9.0);
        assert!(matrix.to_cols_array().iter().all(|value| value.is_finite()));
        assert!(camera.position().z > 0.0);
    }

    #[test]
    fn local_forward_movement_respects_delta_time_and_speed() {
        let mut camera = FlyCamera::new(Vec3::ZERO, 0.0, 0.0);
        camera.update(Vec3::Z, Vec2::ZERO, 1.0, 10.0);
        assert!((camera.position().z + 1.0).abs() < 1e-5);
    }

    #[test]
    fn pitch_is_clamped_and_invalid_updates_do_not_poison_state() {
        let mut camera = FlyCamera::default();
        camera.update(Vec3::splat(f32::NAN), Vec2::new(0.0, 50.0), 1.0, 30.0);
        assert!(camera.position().is_finite());
        let matrix = camera.view_projection(f32::NAN);
        assert!(matrix.to_cols_array().iter().all(|value| value.is_finite()));
    }
}

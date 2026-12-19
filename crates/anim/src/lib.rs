#![forbid(unsafe_code)]
//! Small engine-independent animation data, sampling, blending, and analytic IK.
//!
//! Animation clips are authored in Rust data. This crate does not load imported
//! animation formats or own a scene graph.

use glam::{Quat, Vec3};

mod kick;
mod locomotion;
mod skinning;

pub use kick::{short_kick_clip, validate_kick_clip, EventCursor};
pub use locomotion::{apply_two_bone_ik_pose, locomotion_pose_into, FootLockState, TwoBoneChain};
pub use skinning::{evaluate_global_transforms, SkinningPalette};

/// Local transform for one skeletal joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    /// Translation relative to the parent joint.
    pub translation: Vec3,
    /// Unit rotation relative to the parent joint.
    pub rotation: Quat,
    /// Per-axis scale.
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl Transform {
    /// Interpolates translation and scale linearly and rotation spherically.
    pub fn interpolate(self, other: Self, weight: f32) -> Self {
        let t = weight.clamp(0.0, 1.0);
        Self {
            translation: self.translation.lerp(other.translation, t),
            rotation: self.rotation.slerp(other.rotation, t).normalize(),
            scale: self.scale.lerp(other.scale, t),
        }
    }
}

/// A pose containing one local transform per bone.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    /// Local bone transforms in skeleton order.
    pub bones: Vec<Transform>,
}

impl Pose {
    /// Creates an identity pose with the requested bone count.
    pub fn identity(bone_count: usize) -> Self {
        Self {
            bones: vec![Transform::default(); bone_count],
        }
    }

    /// Blends `other` into this pose using reusable output storage.
    ///
    /// Translation and scale are interpolated linearly and rotations with slerp.
    /// The method performs no allocation and requires all poses to have the same size.
    pub fn blend_into(
        &self,
        other: &Self,
        weight: f32,
        output: &mut Self,
    ) -> Result<(), AnimationError> {
        if self.bones.len() != other.bones.len() || self.bones.len() != output.bones.len() {
            return Err(AnimationError::PoseSizeMismatch);
        }
        if !weight.is_finite() {
            return Err(AnimationError::InvalidPose);
        }
        for ((out, a), b) in output.bones.iter_mut().zip(&self.bones).zip(&other.bones) {
            *out = a.interpolate(*b, weight);
        }
        Ok(())
    }

    /// Blends `other` into this pose using a per-bone mask and reusable output storage.
    ///
    /// The effective weight is the clamped global weight multiplied by each clamped
    /// mask entry. This performs no allocation and validates the full mask before writing.
    pub fn blend_masked_into(
        &self,
        other: &Self,
        mask: &[f32],
        weight: f32,
        output: &mut Self,
    ) -> Result<(), AnimationError> {
        if self.bones.len() != other.bones.len()
            || self.bones.len() != output.bones.len()
            || self.bones.len() != mask.len()
        {
            return Err(AnimationError::PoseSizeMismatch);
        }
        if !weight.is_finite() || mask.iter().any(|factor| !factor.is_finite()) {
            return Err(AnimationError::InvalidPose);
        }
        let global_weight = weight.clamp(0.0, 1.0);
        for (((out, a), b), factor) in output
            .bones
            .iter_mut()
            .zip(&self.bones)
            .zip(&other.bones)
            .zip(mask)
        {
            let bone_weight = global_weight * factor.clamp(0.0, 1.0);
            *out = if bone_weight == 0.0 {
                *a
            } else {
                a.interpolate(*b, bone_weight)
            };
        }
        Ok(())
    }

    /// Blends another pose into this pose, requiring matching bone counts.
    pub fn blend(&self, other: &Self, weight: f32) -> Result<Self, AnimationError> {
        if self.bones.len() != other.bones.len() {
            return Err(AnimationError::PoseSizeMismatch);
        }
        Ok(Self {
            bones: self
                .bones
                .iter()
                .zip(&other.bones)
                .map(|(a, b)| a.interpolate(*b, weight))
                .collect(),
        })
    }
}

/// One joint in a topologically ordered skeleton.
#[derive(Clone, Debug)]
pub struct Bone {
    /// Human-readable joint name.
    pub name: String,
    /// Parent bone index, or `None` for the root.
    pub parent: Option<usize>,
    /// Bind-pose local transform.
    pub bind: Transform,
    /// Approximate length to the next joint in metres.
    pub length: f32,
}

/// Validated hierarchy and bind pose.
#[derive(Clone, Debug)]
pub struct Skeleton {
    /// Bones in parent-before-child order.
    pub bones: Vec<Bone>,
}

impl Skeleton {
    /// Creates a skeleton if all parents precede their children and lengths are valid.
    pub fn new(bones: Vec<Bone>) -> Result<Self, AnimationError> {
        if bones.is_empty() {
            return Err(AnimationError::EmptySkeleton);
        }
        for (index, bone) in bones.iter().enumerate() {
            if bone.parent.is_some_and(|parent| parent >= index)
                || !bone.length.is_finite()
                || bone.length < 0.0
                || !bone.bind.translation.is_finite()
                || !bone.bind.rotation.is_finite()
                || bone.bind.rotation.length_squared() < 1.0e-8
                || !bone.bind.scale.is_finite()
            {
                return Err(AnimationError::InvalidSkeleton);
            }
        }
        Ok(Self { bones })
    }

    /// Returns the bind pose in the skeleton's bone order.
    pub fn bind_pose(&self) -> Pose {
        Pose {
            bones: self.bones.iter().map(|bone| bone.bind).collect(),
        }
    }
}

/// A keyframe at a clip-local time.
#[derive(Clone, Debug)]
pub struct Keyframe {
    /// Clip-local time in seconds.
    pub time: f32,
    /// Local bone transforms at this time.
    pub pose: Pose,
}

/// Named event emitted when playback crosses a time marker.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationEvent {
    /// Clip-local time in seconds.
    pub time: f32,
    /// Event label such as `ball_contact`.
    pub name: String,
}

/// Authored animation clip with ordered keyframes and named events.
#[derive(Clone, Debug)]
pub struct Clip {
    /// Clip name.
    pub name: String,
    /// Clip duration in seconds.
    pub duration: f32,
    /// Whether playback wraps at the end.
    pub looping: bool,
    /// Ordered keyframes, including time zero.
    pub keyframes: Vec<Keyframe>,
    /// Ordered event markers.
    pub events: Vec<AnimationEvent>,
}

impl Clip {
    /// Validates clip duration, ordered keyframes, pose transforms and ordered events.
    pub fn validate(&self) -> Result<(), AnimationError> {
        if !self.duration.is_finite()
            || self.duration <= 0.0
            || self.keyframes.is_empty()
            || self.keyframes[0].time != 0.0
        {
            return Err(AnimationError::InvalidClip);
        }
        let bone_count = self.keyframes[0].pose.bones.len();
        let mut previous = -1.0_f32;
        for frame in &self.keyframes {
            if !frame.time.is_finite()
                || frame.time < 0.0
                || frame.time > self.duration
                || frame.time <= previous
                || frame.pose.bones.len() != bone_count
                || frame.pose.bones.iter().any(|bone| {
                    !bone.translation.is_finite()
                        || !bone.rotation.is_finite()
                        || bone.rotation.length_squared() < 1.0e-8
                        || !bone.scale.is_finite()
                })
            {
                return Err(AnimationError::InvalidClip);
            }
            previous = frame.time;
        }
        let mut previous_event = -1.0_f32;
        for event in &self.events {
            if !event.time.is_finite()
                || event.time < 0.0
                || event.time >= self.duration
                || event.time < previous_event
            {
                return Err(AnimationError::InvalidClip);
            }
            previous_event = event.time;
        }
        Ok(())
    }

    /// Samples a pose at clip-local time using lerp/slerp between keyframes.
    pub fn sample(&self, time: f32) -> Result<Pose, AnimationError> {
        let bone_count = self
            .keyframes
            .first()
            .ok_or(AnimationError::InvalidClip)?
            .pose
            .bones
            .len();
        let mut pose = Pose::identity(bone_count);
        self.sample_into(time, &mut pose)?;
        Ok(pose)
    }

    /// Samples into an existing pose buffer without allocating per sample.
    pub fn sample_into(&self, time: f32, output: &mut Pose) -> Result<(), AnimationError> {
        self.validate()?;
        if !time.is_finite() {
            return Err(AnimationError::InvalidClip);
        }
        let bone_count = self.keyframes[0].pose.bones.len();
        if output.bones.len() != bone_count {
            return Err(AnimationError::PoseSizeMismatch);
        }
        let t = if self.looping {
            time.rem_euclid(self.duration)
        } else {
            time.clamp(0.0, self.duration)
        };
        let (left, right, weight) = if t <= self.keyframes[0].time {
            (&self.keyframes[0], &self.keyframes[0], 0.0)
        } else if let Some(pair) = self.keyframes.windows(2).find(|pair| t <= pair[1].time) {
            let span = (pair[1].time - pair[0].time).max(f32::EPSILON);
            (&pair[0], &pair[1], (t - pair[0].time) / span)
        } else {
            let last = &self.keyframes[self.keyframes.len() - 1];
            (last, last, 0.0)
        };
        for ((out, left_bone), right_bone) in output
            .bones
            .iter_mut()
            .zip(&left.pose.bones)
            .zip(&right.pose.bones)
        {
            *out = left_bone.interpolate(*right_bone, weight);
        }
        Ok(())
    }

    /// Returns event names crossed in `(from, to]`, including loop wraparound.
    pub fn events_between(&self, from: f32, to: f32) -> Vec<String> {
        if !from.is_finite() || !to.is_finite() || to <= from || self.duration <= 0.0 {
            return Vec::new();
        }
        self.events
            .iter()
            .filter(|event| {
                if self.looping {
                    let first_cycle = (from / self.duration).floor() as i64;
                    let last_cycle = (to / self.duration).floor() as i64;
                    (first_cycle..=last_cycle).any(|cycle| {
                        let event_time = cycle as f32 * self.duration + event.time;
                        event_time > from && event_time <= to
                    })
                } else {
                    event.time > from && event.time <= to
                }
            })
            .map(|event| event.name.clone())
            .collect()
    }
}

/// Errors returned by animation data validation and sampling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationError {
    /// Skeleton has no bones.
    EmptySkeleton,
    /// Parent ordering, transform, or bone length is invalid.
    InvalidSkeleton,
    /// Clip timing or keyframes are invalid.
    InvalidClip,
    /// Two poses contain different bone counts.
    PoseSizeMismatch,
    /// A pose or transform contains invalid values.
    InvalidPose,
    /// Skin weights are invalid or do not sum to one.
    InvalidSkinWeights,
    /// A vertex references a bone outside the current skeleton.
    InvalidJointIndex,
    /// The requested IK bones do not form a valid parent-child chain.
    InvalidChain,
    /// A root transform is singular or contains invalid values.
    InvalidTransform,
    /// Position, normal, joint, and weight arrays have different lengths.
    SkinInputSizeMismatch,
}

impl std::fmt::Display for AnimationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptySkeleton => write!(f, "skeleton must contain at least one bone"),
            Self::InvalidSkeleton => write!(f, "skeleton hierarchy or bone data is invalid"),
            Self::InvalidClip => write!(f, "clip duration or keyframes are invalid"),
            Self::PoseSizeMismatch => write!(f, "poses have different bone counts"),
            Self::InvalidPose => write!(f, "pose contains invalid transforms or vertex data"),
            Self::InvalidSkinWeights => write!(f, "skin weights are invalid or not normalized"),
            Self::InvalidJointIndex => write!(f, "skin weight references an invalid joint"),
            Self::InvalidChain => write!(f, "IK bones do not form a valid limb chain"),
            Self::InvalidTransform => write!(f, "root transform is invalid or singular"),
            Self::SkinInputSizeMismatch => {
                write!(f, "skinning input arrays have different lengths")
            }
        }
    }
}

impl std::error::Error for AnimationError {}

/// Blends a one-dimensional animation space between adjacent samples.
pub fn blend_1d(
    a: &Pose,
    b: &Pose,
    parameter: f32,
    lower: f32,
    upper: f32,
) -> Result<Pose, AnimationError> {
    let weight = if upper <= lower {
        0.0
    } else {
        ((parameter - lower) / (upper - lower)).clamp(0.0, 1.0)
    };
    a.blend(b, weight)
}

/// Returns a smooth vertical bob and leg-cycle phase for a procedural run.
pub fn gait(speed: f32, time: f32, stride_rate: f32) -> (f32, f32) {
    if !speed.is_finite() || !time.is_finite() || !stride_rate.is_finite() {
        return (0.0, 0.0);
    }
    let amount = (speed / 7.5).clamp(0.0, 1.0);
    let phase = time * stride_rate * std::f32::consts::TAU;
    (phase.sin().abs() * 0.035 * amount, phase)
}

/// Solves a reachable two-segment limb using a pole vector to select the bend plane.
pub fn solve_two_bone_ik(
    root: Vec3,
    target: Vec3,
    pole: Vec3,
    upper_length: f32,
    lower_length: f32,
) -> Result<[Vec3; 3], AnimationError> {
    if !root.is_finite()
        || !target.is_finite()
        || !pole.is_finite()
        || !upper_length.is_finite()
        || !lower_length.is_finite()
        || upper_length <= 0.0
        || lower_length <= 0.0
    {
        return Err(AnimationError::InvalidClip);
    }
    let offset = target - root;
    let raw_distance = offset.length();
    let direction = offset.normalize_or_zero();
    if direction == Vec3::ZERO {
        return Ok([root, root + Vec3::Y * upper_length, root]);
    }
    let epsilon = 1.0e-5;
    let distance = raw_distance.clamp(
        (upper_length - lower_length).abs() + epsilon,
        upper_length + lower_length - epsilon,
    );
    let along = ((upper_length * upper_length - lower_length * lower_length + distance * distance)
        / (2.0 * distance))
        .clamp(-upper_length, upper_length);
    let side = (pole - root).reject_from(direction).normalize_or_zero();
    let bend = if side == Vec3::ZERO {
        direction.cross(Vec3::Y).normalize_or_zero().max(Vec3::X)
    } else {
        side
    };
    let height = (upper_length * upper_length - along * along)
        .max(0.0)
        .sqrt();
    let mid = root + direction * along + bend * height;
    let end = root + direction * distance;
    Ok([root, mid, end])
}

/// Constrains a planted foot to the supplied world position.
pub fn foot_lock(current: Vec3, planted: Vec3, weight: f32) -> Vec3 {
    current.lerp(planted, weight.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation_keeps_rotations_normalized() {
        let a = Transform::default();
        let b = Transform {
            rotation: Quat::from_rotation_y(2.6),
            translation: Vec3::X,
            ..Transform::default()
        };
        for i in 0..=10 {
            let pose = a.interpolate(b, i as f32 / 10.0);
            assert!((pose.rotation.length() - 1.0).abs() < 1.0e-5);
        }
    }

    #[test]
    fn blend_space_weights_are_clamped() {
        let a = Pose::identity(1);
        let mut b = Pose::identity(1);
        b.bones[0].translation = Vec3::X;
        assert_eq!(
            blend_1d(&a, &b, -2.0, 0.0, 1.0).expect("blend").bones[0].translation,
            Vec3::ZERO
        );
        assert_eq!(
            blend_1d(&a, &b, 2.0, 0.0, 1.0).expect("blend").bones[0].translation,
            Vec3::X
        );
    }

    #[test]
    fn reusable_pose_blend_interpolates_and_rejects_invalid_inputs() {
        let base = Pose::identity(1);
        let mut overlay = Pose::identity(1);
        overlay.bones[0].translation = Vec3::X;
        overlay.bones[0].rotation = Quat::from_rotation_z(1.0);
        let mut output = Pose::identity(1);

        base.blend_into(&overlay, 0.5, &mut output)
            .expect("blend into reusable storage");
        assert_eq!(output.bones[0].translation, Vec3::X * 0.5);
        assert!((output.bones[0].rotation.length() - 1.0).abs() < 1.0e-5);

        assert_eq!(
            base.blend_into(&overlay, f32::NAN, &mut output),
            Err(AnimationError::InvalidPose)
        );
        assert_eq!(
            base.blend_into(&Pose::identity(2), 0.5, &mut output),
            Err(AnimationError::PoseSizeMismatch)
        );
    }

    #[test]
    fn masked_pose_blend_uses_per_bone_weights_and_clamps_inputs() {
        let base = Pose::identity(2);
        let mut overlay = Pose::identity(2);
        overlay.bones[0].translation = Vec3::X;
        overlay.bones[1].translation = Vec3::X;
        let mut output = Pose::identity(2);

        base.blend_masked_into(&overlay, &[0.0, 0.5], 0.5, &mut output)
            .expect("masked blend");
        assert_eq!(output.bones[0].translation, Vec3::ZERO);
        assert_eq!(output.bones[1].translation, Vec3::X * 0.25);

        base.blend_masked_into(&overlay, &[0.0, 2.0], 2.0, &mut output)
            .expect("clamped masked blend");
        assert_eq!(output.bones[1].translation, Vec3::X);
    }

    #[test]
    fn masked_pose_blend_rejects_bad_masks_before_writing() {
        let base = Pose::identity(1);
        let mut overlay = Pose::identity(1);
        overlay.bones[0].translation = Vec3::X;
        let mut output = Pose::identity(1);
        output.bones[0].translation = Vec3::splat(3.0);

        assert_eq!(
            base.blend_masked_into(&overlay, &[], 0.5, &mut output),
            Err(AnimationError::PoseSizeMismatch)
        );
        assert_eq!(
            base.blend_masked_into(&overlay, &[f32::NAN], 0.5, &mut output),
            Err(AnimationError::InvalidPose)
        );
        assert_eq!(output.bones[0].translation, Vec3::splat(3.0));
    }

    #[test]
    fn ik_reaches_a_reachable_target_within_a_centimetre() {
        let target = Vec3::new(1.2, 0.4, 0.2);
        let chain = solve_two_bone_ik(Vec3::ZERO, target, Vec3::Z, 0.9, 0.8).expect("ik");
        assert!(chain[2].distance(target) < 0.01);
        assert!((chain[1].distance(chain[0]) - 0.9).abs() < 1.0e-4);
        assert!((chain[2].distance(chain[1]) - 0.8).abs() < 1.0e-4);
    }

    #[test]
    fn clip_sample_and_events_are_deterministic() {
        let mut start = Pose::identity(1);
        let mut end = start.clone();
        end.bones[0].translation = Vec3::X;
        let clip = Clip {
            name: "kick".to_owned(),
            duration: 1.0,
            looping: true,
            keyframes: vec![
                Keyframe {
                    time: 0.0,
                    pose: start.clone(),
                },
                Keyframe {
                    time: 1.0,
                    pose: end,
                },
            ],
            events: vec![AnimationEvent {
                time: 0.75,
                name: "ball_contact".to_owned(),
            }],
        };
        start.bones[0].translation = Vec3::new(0.5, 0.0, 0.0);
        assert_eq!(
            clip.sample(0.5).expect("sample").bones[0].translation,
            start.bones[0].translation
        );
        assert_eq!(clip.events_between(0.5, 1.2), ["ball_contact"]);
    }
}

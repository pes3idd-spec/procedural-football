//! Procedural football locomotion and stance-foot IK helpers.

use glam::{Mat4, Quat, Vec3};

use super::skinning::{align_local_vector, evaluate_global_transforms};
use super::{solve_two_bone_ik, AnimationError, Pose, Skeleton};

const PLAYER_BONE_COUNT: usize = 22;
const PELVIS: usize = 1;
const SPINE1: usize = 2;
const LEFT_UPPER_ARM: usize = 7;
const LEFT_FOREARM: usize = 8;
const LEFT_THIGH: usize = 10;
const LEFT_SHIN: usize = 11;
const LEFT_FOOT: usize = 12;
const RIGHT_UPPER_ARM: usize = 15;
const RIGHT_FOREARM: usize = 16;
const RIGHT_THIGH: usize = 18;
const RIGHT_SHIN: usize = 19;
const RIGHT_FOOT: usize = 20;

#[derive(Clone, Copy)]
struct LocomotionSample {
    speed: f32,
    stride: f32,
    knee: f32,
    arm: f32,
    lean: f32,
    bounce: f32,
}

const LOCOMOTION_SAMPLES: [LocomotionSample; 4] = [
    LocomotionSample {
        speed: 0.0,
        stride: 0.0,
        knee: 0.0,
        arm: 0.0,
        lean: 0.0,
        bounce: 0.0,
    },
    LocomotionSample {
        speed: 1.5,
        stride: 0.22,
        knee: 0.22,
        arm: 0.13,
        lean: 0.012,
        bounce: 0.008,
    },
    LocomotionSample {
        speed: 4.0,
        stride: 0.48,
        knee: 0.62,
        arm: 0.28,
        lean: 0.045,
        bounce: 0.018,
    },
    LocomotionSample {
        speed: 8.0,
        stride: 0.70,
        knee: 0.95,
        arm: 0.42,
        lean: 0.075,
        bounce: 0.026,
    },
];

/// Writes a speed-blended idle/walk/jog/run pose into reusable storage.
///
/// `phase` is an unwrapped cycle phase in radians. The skeleton must use the
/// generated 22-joint player ordering. Blend weights interpolate between the
/// four authored procedural speed samples without allocating.
pub fn locomotion_pose_into(
    skeleton: &Skeleton,
    speed: f32,
    phase: f32,
    output: &mut Pose,
) -> Result<(), AnimationError> {
    if skeleton.bones.len() != PLAYER_BONE_COUNT {
        return Err(AnimationError::InvalidSkeleton);
    }
    if output.bones.len() != skeleton.bones.len() {
        return Err(AnimationError::PoseSizeMismatch);
    }
    if !speed.is_finite() || !phase.is_finite() {
        return Err(AnimationError::InvalidPose);
    }
    for (pose_bone, bone) in output.bones.iter_mut().zip(&skeleton.bones) {
        *pose_bone = bone.bind;
    }

    let sample = sample_parameters(speed.clamp(0.0, 8.0));
    let left_wave = phase.sin();
    let right_wave = (phase + std::f32::consts::PI).sin();
    let left_thigh = sample.stride * left_wave;
    let right_thigh = sample.stride * right_wave;
    let left_knee = sample.knee * (-left_wave).max(0.0);
    let right_knee = sample.knee * (-right_wave).max(0.0);

    set_x_rotation(skeleton, output, LEFT_THIGH, left_thigh);
    set_x_rotation(skeleton, output, RIGHT_THIGH, right_thigh);
    set_x_rotation(skeleton, output, LEFT_SHIN, left_knee);
    set_x_rotation(skeleton, output, RIGHT_SHIN, right_knee);
    set_x_rotation(
        skeleton,
        output,
        LEFT_FOOT,
        -left_thigh * 0.28 - left_knee * 0.32,
    );
    set_x_rotation(
        skeleton,
        output,
        RIGHT_FOOT,
        -right_thigh * 0.28 - right_knee * 0.32,
    );
    set_x_rotation(skeleton, output, LEFT_UPPER_ARM, -sample.arm * left_wave);
    set_x_rotation(skeleton, output, RIGHT_UPPER_ARM, -sample.arm * right_wave);
    set_x_rotation(
        skeleton,
        output,
        LEFT_FOREARM,
        sample.arm * (0.12 + 0.32 * left_wave.max(0.0)),
    );
    set_x_rotation(
        skeleton,
        output,
        RIGHT_FOREARM,
        sample.arm * (0.12 + 0.32 * right_wave.max(0.0)),
    );
    set_x_rotation(skeleton, output, SPINE1, sample.lean);
    output.bones[PELVIS].translation.y += sample.bounce * (phase * 2.0).sin().abs();
    Ok(())
}

fn sample_parameters(speed: f32) -> LocomotionSample {
    let mut lower = 0;
    while lower + 1 < LOCOMOTION_SAMPLES.len() && speed > LOCOMOTION_SAMPLES[lower + 1].speed {
        lower += 1;
    }
    let upper = (lower + 1).min(LOCOMOTION_SAMPLES.len() - 1);
    let a = LOCOMOTION_SAMPLES[lower];
    let b = LOCOMOTION_SAMPLES[upper];
    let span = b.speed - a.speed;
    let weight = if span > 0.0 {
        ((speed - a.speed) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    LocomotionSample {
        speed,
        stride: a.stride + (b.stride - a.stride) * weight,
        knee: a.knee + (b.knee - a.knee) * weight,
        arm: a.arm + (b.arm - a.arm) * weight,
        lean: a.lean + (b.lean - a.lean) * weight,
        bounce: a.bounce + (b.bounce - a.bounce) * weight,
    }
}

fn set_x_rotation(skeleton: &Skeleton, pose: &mut Pose, index: usize, radians: f32) {
    pose.bones[index].rotation =
        (skeleton.bones[index].bind.rotation * Quat::from_rotation_x(radians)).normalize();
}

/// Maintains world-space ankle targets while each foot is in its stance half-cycle.
#[derive(Clone, Copy, Debug, Default)]
pub struct FootLockState {
    active: [bool; 2],
    anchors: [Vec3; 2],
}

impl FootLockState {
    /// Resets both plant anchors, for example when control switches players.
    pub fn reset(&mut self) {
        self.active = [false; 2];
        self.anchors = [Vec3::ZERO; 2];
    }

    /// Returns stance targets in player-local space for left and right ankles.
    ///
    /// The root transform maps player-local coordinates to world coordinates;
    /// current ankle positions are expressed in the same local space.
    pub fn update(
        &mut self,
        phase: f32,
        root_transform: Mat4,
        ankle_positions_local: [Vec3; 2],
    ) -> Result<[Option<Vec3>; 2], AnimationError> {
        if !phase.is_finite()
            || !root_transform.is_finite()
            || root_transform.determinant().abs() < 1.0e-8
            || ankle_positions_local
                .iter()
                .any(|position| !position.is_finite())
        {
            return Err(AnimationError::InvalidTransform);
        }
        let inverse_root = root_transform.inverse();
        if !inverse_root.is_finite() {
            return Err(AnimationError::InvalidTransform);
        }
        let offsets = [0.0, std::f32::consts::PI];
        let mut targets = [None, None];
        for side in 0..2 {
            let cycle = (phase + offsets[side]).rem_euclid(std::f32::consts::TAU);
            let stance = cycle >= std::f32::consts::PI;
            if stance && !self.active[side] {
                self.anchors[side] = root_transform.transform_point3(ankle_positions_local[side]);
                self.active[side] = true;
            } else if !stance {
                self.active[side] = false;
            }
            if self.active[side] {
                targets[side] = Some(inverse_root.transform_point3(self.anchors[side]));
            }
        }
        Ok(targets)
    }
}

/// Joint indices for a parent-child-child limb chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwoBoneChain {
    /// Upper limb joint.
    pub upper: usize,
    /// Lower limb joint, parented to `upper`.
    pub lower: usize,
    /// End joint, parented to `lower`.
    pub end: usize,
}

/// Applies a two-bone IK solution to a parent-child-child chain in local pose data.
///
/// The upper and lower joints are rotated to reach `target` in model space. The
/// caller supplies reusable global-transform storage and may use the current knee
/// position as a stable pole point.
pub fn apply_two_bone_ik_pose(
    skeleton: &Skeleton,
    pose: &mut Pose,
    chain: TwoBoneChain,
    target: Vec3,
    pole: Vec3,
    global_scratch: &mut Vec<Mat4>,
) -> Result<(), AnimationError> {
    let TwoBoneChain { upper, lower, end } = chain;
    if upper >= skeleton.bones.len()
        || lower >= skeleton.bones.len()
        || end >= skeleton.bones.len()
        || skeleton.bones[lower].parent != Some(upper)
        || skeleton.bones[end].parent != Some(lower)
    {
        return Err(AnimationError::InvalidChain);
    }
    if !target.is_finite() || !pole.is_finite() {
        return Err(AnimationError::InvalidPose);
    }
    evaluate_global_transforms(skeleton, pose, global_scratch)?;
    let root = global_scratch[upper].transform_point3(Vec3::ZERO);
    let knee = global_scratch[lower].transform_point3(Vec3::ZERO);
    let ankle = global_scratch[end].transform_point3(Vec3::ZERO);
    let upper_length = root.distance(knee);
    let lower_length = knee.distance(ankle);
    if upper_length <= 1.0e-5 || lower_length <= 1.0e-5 {
        return Err(AnimationError::InvalidChain);
    }
    let solved = solve_two_bone_ik(root, target, pole, upper_length, lower_length)?;

    let upper_rest = skeleton.bones[lower].bind.translation;
    let upper_world = align_local_vector(upper_rest, solved[1] - solved[0])?;
    let upper_parent_world = skeleton.bones[upper]
        .parent
        .map_or(Quat::IDENTITY, |parent| {
            global_scratch[parent].to_scale_rotation_translation().1
        });
    pose.bones[upper].rotation = (upper_parent_world.inverse() * upper_world).normalize();

    evaluate_global_transforms(skeleton, pose, global_scratch)?;
    let lower_rest = skeleton.bones[end].bind.translation;
    let lower_world = align_local_vector(lower_rest, solved[2] - solved[1])?;
    let lower_parent_world = global_scratch[upper].to_scale_rotation_translation().1;
    pose.bones[lower].rotation = (lower_parent_world.inverse() * lower_world).normalize();
    evaluate_global_transforms(skeleton, pose, global_scratch)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Transform};

    fn player_skeleton() -> Skeleton {
        let bones = (0..PLAYER_BONE_COUNT)
            .map(|index| {
                let parent = match index {
                    0 => None,
                    1 => Some(0),
                    2 => Some(1),
                    3 => Some(2),
                    4 => Some(3),
                    5 => Some(4),
                    6 => Some(3),
                    7 => Some(6),
                    8 => Some(7),
                    9 => Some(8),
                    10 => Some(1),
                    11 => Some(10),
                    12 => Some(11),
                    13 => Some(12),
                    14 => Some(3),
                    15 => Some(14),
                    16 => Some(15),
                    17 => Some(16),
                    18 => Some(1),
                    19 => Some(18),
                    20 => Some(19),
                    21 => Some(20),
                    _ => unreachable!(),
                };
                let translation = match index {
                    0 => Vec3::ZERO,
                    1 => Vec3::new(0.0, 0.9, 0.0),
                    2 => Vec3::new(0.0, 0.12, 0.0),
                    3 => Vec3::new(0.0, 0.18, 0.0),
                    4 => Vec3::new(0.0, 0.23, 0.0),
                    5 => Vec3::new(0.0, 0.13, 0.0),
                    6 => Vec3::new(-0.18, 0.20, 0.0),
                    7 => Vec3::new(-0.21, -0.02, 0.0),
                    8 => Vec3::new(-0.21, -0.22, 0.0),
                    9 => Vec3::new(-0.04, -0.09, 0.0),
                    10 => Vec3::new(-0.105, 0.01, 0.0),
                    11 => Vec3::new(-0.015, -0.39, 0.0),
                    12 => Vec3::new(0.0, -0.40, 0.0),
                    13 => Vec3::new(0.0, -0.075, 0.15),
                    14 => Vec3::new(0.18, 0.20, 0.0),
                    15 => Vec3::new(0.21, -0.02, 0.0),
                    16 => Vec3::new(0.21, -0.22, 0.0),
                    17 => Vec3::new(0.04, -0.09, 0.0),
                    18 => Vec3::new(0.105, 0.01, 0.0),
                    19 => Vec3::new(0.015, -0.39, 0.0),
                    20 => Vec3::new(0.0, -0.40, 0.0),
                    21 => Vec3::new(0.0, -0.075, 0.15),
                    _ => Vec3::ZERO,
                };
                Bone {
                    name: format!("joint_{index}"),
                    parent,
                    bind: Transform {
                        translation,
                        ..Transform::default()
                    },
                    length: translation.length(),
                }
            })
            .collect();
        Skeleton::new(bones).expect("valid test player rig")
    }

    #[test]
    fn locomotion_blends_from_idle_and_opposes_legs_and_arms() {
        let skeleton = player_skeleton();
        let mut pose = Pose::identity(PLAYER_BONE_COUNT);
        locomotion_pose_into(&skeleton, 0.0, 1.1, &mut pose).expect("idle pose");
        assert_eq!(pose, skeleton.bind_pose());

        locomotion_pose_into(&skeleton, 6.0, 0.6, &mut pose).expect("running pose");
        let left = pose.bones[LEFT_THIGH].rotation;
        let right = pose.bones[RIGHT_THIGH].rotation;
        assert!(left.angle_between(Quat::IDENTITY) > 0.1);
        assert!(right.angle_between(Quat::IDENTITY) > 0.1);
        assert!(left.dot(right).abs() < 0.999);
        assert!(
            pose.bones[LEFT_UPPER_ARM]
                .rotation
                .angle_between(pose.bones[RIGHT_UPPER_ARM].rotation)
                > 0.1
        );
        assert!(
            pose.bones
                .iter()
                .all(|bone| bone.rotation.is_finite()
                    && (bone.rotation.length() - 1.0).abs() < 1.0e-5)
        );
    }

    #[test]
    fn foot_lock_keeps_stance_ankle_fixed_in_world_space() {
        let mut lock = FootLockState::default();
        let feet = [Vec3::new(-0.12, 0.12, 0.0), Vec3::new(0.12, 0.12, 0.0)];
        let root_a = Mat4::IDENTITY;
        let first = lock.update(4.0, root_a, feet).expect("first lock");
        let planted = first[0].expect("left foot in stance");
        let root_b = Mat4::from_translation(Vec3::new(0.25, 0.0, 0.0));
        let second = lock.update(4.1, root_b, feet).expect("continued lock");
        let world_again = root_b.transform_point3(second[0].expect("left remains planted"));
        assert!(world_again.distance(planted) < 1.0e-5);
        assert!(second[1].is_none());
        assert!(lock.update(0.2, root_b, feet).expect("release")[0].is_none());
    }

    #[test]
    fn pose_ik_reaches_a_locked_ankle_target() {
        let skeleton = player_skeleton();
        let mut pose = skeleton.bind_pose();
        let mut globals = Vec::with_capacity(PLAYER_BONE_COUNT);
        evaluate_global_transforms(&skeleton, &pose, &mut globals).expect("bind transforms");
        let start = globals[LEFT_FOOT].transform_point3(Vec3::ZERO);
        let target = start + Vec3::new(0.0, 0.03, 0.25);
        let pole = globals[LEFT_SHIN].transform_point3(Vec3::ZERO) + Vec3::Z;
        apply_two_bone_ik_pose(
            &skeleton,
            &mut pose,
            TwoBoneChain {
                upper: LEFT_THIGH,
                lower: LEFT_SHIN,
                end: LEFT_FOOT,
            },
            target,
            pole,
            &mut globals,
        )
        .expect("reachable foot target");
        assert!(
            globals[LEFT_FOOT]
                .transform_point3(Vec3::ZERO)
                .distance(target)
                < 0.01
        );
    }
}

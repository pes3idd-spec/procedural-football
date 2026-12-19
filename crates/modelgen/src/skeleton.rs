//! Deterministic player skeleton and distance-based skinning utilities.
//!
//! Bind-pose coordinates use metres, Y-up, and the same origin convention as
//! [`super::Mesh`]. Joint indices are stable and follow [`BoneId`] order.

use glam::Vec3;

/// Number of joints in the standard player rig.
pub const BONE_COUNT: usize = 22;

/// Stable indices for the 22-joint player hierarchy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum BoneId {
    /// Character origin, at the ground between the feet.
    Root = 0,
    /// Pelvic center.
    Pelvis,
    /// Lower spine.
    Spine1,
    /// Upper spine / chest.
    Spine2,
    /// Base of the neck.
    Neck,
    /// Head center.
    Head,
    /// Left shoulder joint.
    LeftClavicle,
    /// Left upper arm.
    LeftUpperArm,
    /// Left forearm.
    LeftForearm,
    /// Left hand.
    LeftHand,
    /// Left hip / upper leg.
    LeftThigh,
    /// Left lower leg.
    LeftShin,
    /// Left ankle / foot.
    LeftFoot,
    /// Left toe.
    LeftToe,
    /// Right shoulder joint.
    RightClavicle,
    /// Right upper arm.
    RightUpperArm,
    /// Right forearm.
    RightForearm,
    /// Right hand.
    RightHand,
    /// Right hip / upper leg.
    RightThigh,
    /// Right lower leg.
    RightShin,
    /// Right ankle / foot.
    RightFoot,
    /// Right toe.
    RightToe,
}
impl BoneId {
    /// Returns this joint's array index.
    pub const fn index(self) -> usize {
        self as usize
    }
}

/// One joint and its bind-pose bone segment, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bone {
    /// Stable human-readable joint name.
    pub name: &'static str,
    /// Parent joint index; the root has no parent.
    pub parent: Option<usize>,
    /// Segment start in bind-pose model space.
    pub start: Vec3,
    /// Segment end in bind-pose model space.
    pub end: Vec3,
}

/// The standard 1.8 m tall player rig in deterministic parent-before-child order.
/// Left/right are negative/positive X respectively.
pub const PLAYER_SKELETON: [Bone; BONE_COUNT] = [
    Bone {
        name: "root",
        parent: None,
        start: Vec3::new(0.0, 0.0, 0.0),
        end: Vec3::new(0.0, 0.90, 0.0),
    },
    Bone {
        name: "pelvis",
        parent: Some(0),
        start: Vec3::new(0.0, 0.90, 0.0),
        end: Vec3::new(0.0, 1.02, 0.0),
    },
    Bone {
        name: "spine1",
        parent: Some(1),
        start: Vec3::new(0.0, 1.02, 0.0),
        end: Vec3::new(0.0, 1.20, 0.0),
    },
    Bone {
        name: "spine2",
        parent: Some(2),
        start: Vec3::new(0.0, 1.20, 0.0),
        end: Vec3::new(0.0, 1.43, 0.0),
    },
    Bone {
        name: "neck",
        parent: Some(3),
        start: Vec3::new(0.0, 1.43, 0.0),
        end: Vec3::new(0.0, 1.56, 0.0),
    },
    Bone {
        name: "head",
        parent: Some(4),
        start: Vec3::new(0.0, 1.56, 0.0),
        end: Vec3::new(0.0, 1.80, 0.0),
    },
    Bone {
        name: "left_clavicle",
        parent: Some(3),
        start: Vec3::new(0.0, 1.40, 0.0),
        end: Vec3::new(-0.18, 1.42, 0.0),
    },
    Bone {
        name: "left_upper_arm",
        parent: Some(6),
        start: Vec3::new(-0.18, 1.42, 0.0),
        end: Vec3::new(-0.39, 1.20, 0.0),
    },
    Bone {
        name: "left_forearm",
        parent: Some(7),
        start: Vec3::new(-0.39, 1.20, 0.0),
        end: Vec3::new(-0.52, 0.98, 0.0),
    },
    Bone {
        name: "left_hand",
        parent: Some(8),
        start: Vec3::new(-0.52, 0.98, 0.0),
        end: Vec3::new(-0.56, 0.89, 0.0),
    },
    Bone {
        name: "left_thigh",
        parent: Some(1),
        start: Vec3::new(-0.105, 0.91, 0.0),
        end: Vec3::new(-0.12, 0.52, 0.0),
    },
    Bone {
        name: "left_shin",
        parent: Some(10),
        start: Vec3::new(-0.12, 0.52, 0.0),
        end: Vec3::new(-0.12, 0.12, 0.0),
    },
    Bone {
        name: "left_foot",
        parent: Some(11),
        start: Vec3::new(-0.12, 0.12, 0.0),
        end: Vec3::new(-0.12, 0.045, 0.15),
    },
    Bone {
        name: "left_toe",
        parent: Some(12),
        start: Vec3::new(-0.12, 0.045, 0.15),
        end: Vec3::new(-0.12, 0.045, 0.27),
    },
    Bone {
        name: "right_clavicle",
        parent: Some(3),
        start: Vec3::new(0.0, 1.40, 0.0),
        end: Vec3::new(0.18, 1.42, 0.0),
    },
    Bone {
        name: "right_upper_arm",
        parent: Some(14),
        start: Vec3::new(0.18, 1.42, 0.0),
        end: Vec3::new(0.39, 1.20, 0.0),
    },
    Bone {
        name: "right_forearm",
        parent: Some(15),
        start: Vec3::new(0.39, 1.20, 0.0),
        end: Vec3::new(0.52, 0.98, 0.0),
    },
    Bone {
        name: "right_hand",
        parent: Some(16),
        start: Vec3::new(0.52, 0.98, 0.0),
        end: Vec3::new(0.56, 0.89, 0.0),
    },
    Bone {
        name: "right_thigh",
        parent: Some(1),
        start: Vec3::new(0.105, 0.91, 0.0),
        end: Vec3::new(0.12, 0.52, 0.0),
    },
    Bone {
        name: "right_shin",
        parent: Some(18),
        start: Vec3::new(0.12, 0.52, 0.0),
        end: Vec3::new(0.12, 0.12, 0.0),
    },
    Bone {
        name: "right_foot",
        parent: Some(19),
        start: Vec3::new(0.12, 0.12, 0.0),
        end: Vec3::new(0.12, 0.045, 0.15),
    },
    Bone {
        name: "right_toe",
        parent: Some(20),
        start: Vec3::new(0.12, 0.045, 0.15),
        end: Vec3::new(0.12, 0.045, 0.27),
    },
];

/// Four-influence skinning data for one vertex.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinWeights {
    /// Joint indices, ordered by descending influence; zero-weight slots use root.
    pub joints: [u16; 4],
    /// Nonnegative normalized weights corresponding to [`Self::joints`].
    pub weights: [f32; 4],
}
impl SkinWeights {
    /// Creates a one-joint full-weight value.
    pub const fn rigid(joint: u16) -> Self {
        Self {
            joints: [joint, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        }
    }

    /// Returns whether all indices are valid and weights are finite, nonnegative,
    /// and normalized (within `tolerance`).
    pub fn is_valid(&self, tolerance: f32) -> bool {
        self.joints.iter().all(|&j| (j as usize) < BONE_COUNT)
            && self.weights.iter().all(|w| w.is_finite() && *w >= 0.0)
            && (self.weights.iter().sum::<f32>() - 1.0).abs() <= tolerance.max(0.0)
    }
}

/// Builds normalized skin weights for every mesh vertex using distance to the
/// bind-pose bone segments. Smooth inverse-distance falloff favors nearby bones;
/// at most the four strongest positive influences are retained.
pub fn skin_weights(mesh: &super::Mesh) -> Vec<SkinWeights> {
    mesh.vertices
        .iter()
        .map(|v| weights_at(Vec3::from_array(v.position)))
        .collect()
}

/// Computes skin weights at one model-space point; useful for procedural meshes.
pub fn weights_at(position: Vec3) -> SkinWeights {
    if !position.is_finite() {
        return SkinWeights::rigid(BoneId::Root as u16);
    }
    let mut influences = [(0usize, 0.0f32); BONE_COUNT];
    for (i, bone) in PLAYER_SKELETON.iter().enumerate() {
        let ab = bone.end - bone.start;
        let denom = ab.length_squared();
        let t = if denom > 1.0e-12 {
            ((position - bone.start).dot(ab) / denom).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let distance = position.distance(bone.start + ab * t);
        // A smooth, bounded falloff avoids singularities at the segment and
        // decays continuously away from the rig while retaining positive support.
        let q = distance / 0.16;
        let smooth = 1.0 / (1.0 + q * q);
        let support = 1.0 / (1.0 + (distance / 0.75).powi(4));
        influences[i] = (i, smooth * support);
    }
    influences.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut joints = [0u16; 4];
    let mut weights = [0.0f32; 4];
    let total: f32 = influences[..4].iter().map(|x| x.1).sum();
    if !total.is_finite() || total <= f32::MIN_POSITIVE {
        return SkinWeights::rigid(0);
    }
    for i in 0..4 {
        joints[i] = influences[i].0 as u16;
        weights[i] = influences[i].1 / total;
    }
    // Correct round-off while preserving nonnegative, normalized weights.
    let sum: f32 = weights.iter().sum();
    weights[0] += 1.0 - sum;
    SkinWeights { joints, weights }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hierarchy_has_exact_parent_before_child_order() {
        assert_eq!(PLAYER_SKELETON.len(), 22);
        assert_eq!(PLAYER_SKELETON[0].name, "root");
        assert_eq!(PLAYER_SKELETON[0].parent, None);
        assert_eq!(PLAYER_SKELETON[1].name, "pelvis");
        assert_eq!(PLAYER_SKELETON[1].parent, Some(0));
        for (i, bone) in PLAYER_SKELETON.iter().enumerate().skip(1) {
            assert!(bone.parent.is_some_and(|p| p < i));
        }
        assert_eq!(PLAYER_SKELETON[21].name, "right_toe");
        let low = PLAYER_SKELETON
            .iter()
            .flat_map(|b| [b.start.y, b.end.y])
            .fold(f32::INFINITY, f32::min);
        let high = PLAYER_SKELETON
            .iter()
            .flat_map(|b| [b.start.y, b.end.y])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((high - low - 1.8).abs() < 1e-6);
    }

    #[test]
    fn generated_weights_are_finite_sparse_and_normalized() {
        let mesh = super::super::football_player(super::super::PlayerColors::default());
        let result = skin_weights(&mesh);
        assert_eq!(result.len(), mesh.vertices.len());
        for sw in result {
            assert!(sw.is_valid(1e-5));
            assert!(sw.weights.iter().filter(|&&w| w > 0.0).count() <= 4);
            assert!(sw.weights.iter().all(|w| w.is_finite()));
        }
        assert!(weights_at(Vec3::splat(f32::NAN)).is_valid(1e-6));
    }

    #[test]
    fn limb_vertices_favor_their_expected_bones() {
        let left_arm = weights_at(Vec3::new(-0.31, 1.30, 0.0));
        let right_arm = weights_at(Vec3::new(0.31, 1.30, 0.0));
        let left_leg = weights_at(Vec3::new(-0.12, 0.70, 0.0));
        let right_leg = weights_at(Vec3::new(0.12, 0.70, 0.0));
        assert_eq!(left_arm.joints[0] as usize, BoneId::LeftUpperArm.index());
        assert_eq!(right_arm.joints[0] as usize, BoneId::RightUpperArm.index());
        assert_eq!(left_leg.joints[0] as usize, BoneId::LeftThigh.index());
        assert_eq!(right_leg.joints[0] as usize, BoneId::RightThigh.index());
    }
}

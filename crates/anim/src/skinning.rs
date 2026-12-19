//! Reusable CPU skinning palette and pose hierarchy evaluation.

use glam::{Mat3, Mat4, Quat, Vec3};

use super::{AnimationError, Pose, Skeleton};

/// Evaluates local transforms into model-space joint matrices, reusing caller storage.
pub fn evaluate_global_transforms(
    skeleton: &Skeleton,
    pose: &Pose,
    output: &mut Vec<Mat4>,
) -> Result<(), AnimationError> {
    if pose.bones.len() != skeleton.bones.len() {
        return Err(AnimationError::PoseSizeMismatch);
    }
    if output.capacity() < skeleton.bones.len() {
        output.reserve(skeleton.bones.len());
    }
    output.clear();
    for (index, transform) in pose.bones.iter().enumerate() {
        if !transform.translation.is_finite()
            || !transform.rotation.is_finite()
            || transform.rotation.length_squared() < 1.0e-8
            || !transform.scale.is_finite()
            || transform.scale.abs().min_element() < 1.0e-6
        {
            return Err(AnimationError::InvalidPose);
        }
        let local = Mat4::from_scale_rotation_translation(
            transform.scale,
            transform.rotation.normalize(),
            transform.translation,
        );
        let global = skeleton.bones[index]
            .parent
            .map_or(Mat4::IDENTITY, |parent| output[parent])
            * local;
        if !global.is_finite() {
            return Err(AnimationError::InvalidPose);
        }
        output.push(global);
    }
    Ok(())
}

/// Precomputed inverse-bind and per-frame skinning matrices for one skeleton.
///
/// Construct once per model, then call [`Self::update_pose`] and
/// [`Self::skin_vertices`] for each animated frame. Palette and output storage
/// are reused so steady-state skinning does not allocate.
pub struct SkinningPalette {
    inverse_bind: Vec<Mat4>,
    posed_global: Vec<Mat4>,
    skin_matrices: Vec<Mat4>,
    normal_matrices: Vec<Mat3>,
}

impl SkinningPalette {
    /// Builds inverse-bind matrices from the skeleton's authored bind pose.
    pub fn new(skeleton: &Skeleton) -> Result<Self, AnimationError> {
        let mut bind_global = Vec::with_capacity(skeleton.bones.len());
        evaluate_global_transforms(skeleton, &skeleton.bind_pose(), &mut bind_global)?;
        let mut inverse_bind = Vec::with_capacity(bind_global.len());
        for matrix in bind_global {
            if matrix.determinant().abs() < 1.0e-8 {
                return Err(AnimationError::InvalidSkeleton);
            }
            let inverse = matrix.inverse();
            if !inverse.is_finite() {
                return Err(AnimationError::InvalidSkeleton);
            }
            inverse_bind.push(inverse);
        }
        let count = inverse_bind.len();
        Ok(Self {
            inverse_bind,
            posed_global: vec![Mat4::IDENTITY; count],
            skin_matrices: vec![Mat4::IDENTITY; count],
            normal_matrices: vec![Mat3::IDENTITY; count],
        })
    }

    /// Recomputes the posed hierarchy and position/normal skinning matrices.
    pub fn update_pose(&mut self, skeleton: &Skeleton, pose: &Pose) -> Result<(), AnimationError> {
        if skeleton.bones.len() != self.inverse_bind.len() {
            return Err(AnimationError::InvalidSkeleton);
        }
        evaluate_global_transforms(skeleton, pose, &mut self.posed_global)?;
        for index in 0..self.inverse_bind.len() {
            let skin = self.posed_global[index] * self.inverse_bind[index];
            let linear = Mat3::from_mat4(skin);
            if !skin.is_finite() || linear.determinant().abs() < 1.0e-8 {
                return Err(AnimationError::InvalidPose);
            }
            let normal = linear.inverse().transpose();
            if !normal.is_finite() {
                return Err(AnimationError::InvalidPose);
            }
            self.skin_matrices[index] = skin;
            self.normal_matrices[index] = normal;
        }
        Ok(())
    }

    /// Returns a model-space joint origin from the most recently evaluated pose.
    pub fn joint_position(&self, index: usize) -> Option<Vec3> {
        self.posed_global
            .get(index)
            .map(|matrix| matrix.transform_point3(Vec3::ZERO))
    }

    /// Deforms positions and normals using four influences per vertex.
    ///
    /// Output vectors are cleared and reused. Inputs must be finite and weights
    /// must be nonnegative, normalized, and refer to valid bones.
    pub fn skin_vertices(
        &self,
        positions: &[Vec3],
        normals: &[Vec3],
        joints: &[[u16; 4]],
        weights: &[[f32; 4]],
        output_positions: &mut Vec<Vec3>,
        output_normals: &mut Vec<Vec3>,
    ) -> Result<(), AnimationError> {
        let vertex_count = positions.len();
        if normals.len() != vertex_count
            || joints.len() != vertex_count
            || weights.len() != vertex_count
        {
            return Err(AnimationError::SkinInputSizeMismatch);
        }
        if output_positions.capacity() < vertex_count {
            output_positions.reserve(vertex_count);
        }
        if output_normals.capacity() < vertex_count {
            output_normals.reserve(vertex_count);
        }
        output_positions.clear();
        output_normals.clear();
        for vertex in 0..vertex_count {
            let position = positions[vertex];
            let normal = normals[vertex];
            if !position.is_finite() || !normal.is_finite() {
                return Err(AnimationError::InvalidPose);
            }
            let mut weight_sum = 0.0;
            let mut skinned_position = Vec3::ZERO;
            let mut skinned_normal = Vec3::ZERO;
            for influence in 0..4 {
                let weight = weights[vertex][influence];
                let joint = joints[vertex][influence] as usize;
                if joint >= self.skin_matrices.len() {
                    return Err(AnimationError::InvalidJointIndex);
                }
                if !weight.is_finite() || weight < 0.0 {
                    return Err(AnimationError::InvalidSkinWeights);
                }
                weight_sum += weight;
                if weight > 0.0 {
                    skinned_position +=
                        self.skin_matrices[joint].transform_point3(position) * weight;
                    skinned_normal += self.normal_matrices[joint].mul_vec3(normal) * weight;
                }
            }
            if !weight_sum.is_finite() || (weight_sum - 1.0).abs() > 1.0e-4 {
                return Err(AnimationError::InvalidSkinWeights);
            }
            if !skinned_position.is_finite() || !skinned_normal.is_finite() {
                return Err(AnimationError::InvalidPose);
            }
            output_positions.push(skinned_position);
            output_normals.push(skinned_normal.normalize_or_zero());
        }
        Ok(())
    }
}

/// Builds a rotation from a vector in joint-local space to a model-space vector.
pub(crate) fn align_local_vector(local: Vec3, target: Vec3) -> Result<Quat, AnimationError> {
    if !local.is_finite() || !target.is_finite() {
        return Err(AnimationError::InvalidPose);
    }
    let from = local.normalize_or_zero();
    let to = target.normalize_or_zero();
    if from == Vec3::ZERO || to == Vec3::ZERO {
        return Err(AnimationError::InvalidChain);
    }
    Ok(Quat::from_rotation_arc(from, to).normalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Transform};

    fn two_bone_skeleton() -> Skeleton {
        Skeleton::new(vec![
            Bone {
                name: "root".to_owned(),
                parent: None,
                bind: Transform::default(),
                length: 1.0,
            },
            Bone {
                name: "arm".to_owned(),
                parent: Some(0),
                bind: Transform {
                    translation: Vec3::Y,
                    ..Transform::default()
                },
                length: 1.0,
            },
        ])
        .expect("valid test skeleton")
    }

    #[test]
    fn bind_pose_reproduces_positions_and_normals() {
        let skeleton = two_bone_skeleton();
        let mut palette = SkinningPalette::new(&skeleton).expect("palette");
        palette
            .update_pose(&skeleton, &skeleton.bind_pose())
            .expect("bind pose");
        let positions = [Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.0, 2.0, 0.0)];
        let normals = [Vec3::Z, Vec3::Y];
        let joints = [[0, 0, 0, 0], [1, 0, 0, 0]];
        let weights = [[1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]];
        let mut output_positions = Vec::with_capacity(2);
        let mut output_normals = Vec::with_capacity(2);
        palette
            .skin_vertices(
                &positions,
                &normals,
                &joints,
                &weights,
                &mut output_positions,
                &mut output_normals,
            )
            .expect("skin bind pose");
        for (actual, expected) in output_positions.iter().zip(positions) {
            assert!(actual.distance(expected) < 1.0e-6);
        }
        for (actual, expected) in output_normals.iter().zip(normals) {
            assert!(actual.distance(expected) < 1.0e-6);
        }
    }

    #[test]
    fn rotated_joint_moves_its_vertices_and_root_motion_is_applied_once() {
        let skeleton = two_bone_skeleton();
        let mut palette = SkinningPalette::new(&skeleton).expect("palette");
        let mut pose = skeleton.bind_pose();
        pose.bones[0].translation = Vec3::X * 0.5;
        pose.bones[1].rotation = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        palette
            .update_pose(&skeleton, &pose)
            .expect("posed matrices");
        let positions = [Vec3::new(0.0, 2.0, 0.0)];
        let normals = [Vec3::Y];
        let joints = [[1, 0, 0, 0]];
        let weights = [[1.0, 0.0, 0.0, 0.0]];
        let mut output_positions = Vec::new();
        let mut output_normals = Vec::new();
        palette
            .skin_vertices(
                &positions,
                &normals,
                &joints,
                &weights,
                &mut output_positions,
                &mut output_normals,
            )
            .expect("skin rotated joint");
        let expected = Vec3::new(0.5, 1.0, 1.0);
        assert!(output_positions[0].distance(expected) < 1.0e-5);
        assert!(output_normals[0].distance(Vec3::Z) < 1.0e-5);

        let root_positions = [Vec3::new(0.0, 0.5, 0.0)];
        let root_joints = [[0, 0, 0, 0]];
        palette
            .skin_vertices(
                &root_positions,
                &[Vec3::Z],
                &root_joints,
                &weights,
                &mut output_positions,
                &mut output_normals,
            )
            .expect("skin root motion");
        assert!(output_positions[0].distance(Vec3::new(0.5, 0.5, 0.0)) < 1.0e-5);
    }

    #[test]
    fn mixed_weights_are_finite_and_invalid_skin_data_is_rejected() {
        let skeleton = two_bone_skeleton();
        let mut palette = SkinningPalette::new(&skeleton).expect("palette");
        palette
            .update_pose(&skeleton, &skeleton.bind_pose())
            .expect("pose");
        let positions = [Vec3::new(0.0, 1.5, 0.0)];
        let normals = [Vec3::Y];
        let joints = [[0, 1, 0, 0]];
        let mixed = [[0.5, 0.5, 0.0, 0.0]];
        let mut output_positions = Vec::new();
        let mut output_normals = Vec::new();
        palette
            .skin_vertices(
                &positions,
                &normals,
                &joints,
                &mixed,
                &mut output_positions,
                &mut output_normals,
            )
            .expect("mixed influences");
        assert!(output_positions[0].is_finite() && output_normals[0].is_finite());

        let invalid_joint = [[2, 0, 0, 0]];
        let valid_weight = [[1.0, 0.0, 0.0, 0.0]];
        assert_eq!(
            palette.skin_vertices(
                &positions,
                &normals,
                &invalid_joint,
                &valid_weight,
                &mut output_positions,
                &mut output_normals,
            ),
            Err(AnimationError::InvalidJointIndex)
        );
        let invalid_weight = [[0.75, 0.0, 0.0, 0.0]];
        assert_eq!(
            palette.skin_vertices(
                &positions,
                &normals,
                &joints,
                &invalid_weight,
                &mut output_positions,
                &mut output_normals,
            ),
            Err(AnimationError::InvalidSkinWeights)
        );
    }
}

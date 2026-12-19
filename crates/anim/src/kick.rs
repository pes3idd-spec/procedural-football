//! Authored procedural short-kick animation data and deterministic event playback.

use glam::{Quat, Vec3};

use crate::{AnimationError, AnimationEvent, Clip, Keyframe, Pose, Skeleton};

const PLAYER_BONE_COUNT: usize = 22;
const PELVIS: usize = 1;
const SPINE1: usize = 2;
const LEFT_UPPER_ARM: usize = 7;
const RIGHT_UPPER_ARM: usize = 15;
const LEFT_THIGH: usize = 10;
const LEFT_SHIN: usize = 11;
const RIGHT_THIGH: usize = 18;
const RIGHT_SHIN: usize = 19;
const RIGHT_FOOT: usize = 20;

/// Builds an authored 0.8-second right-foot short kick for the generated 22-joint rig.
///
/// Times are in seconds. Joint rotations are specified in degrees here and converted
/// to radians at authoring time. The named `ball_contact` marker is at 0.42 seconds.
pub fn short_kick_clip(skeleton: &Skeleton) -> Result<Clip, AnimationError> {
    if skeleton.bones.len() != PLAYER_BONE_COUNT {
        return Err(AnimationError::InvalidSkeleton);
    }
    let bind_pose = skeleton.bind_pose();
    let mut clip = Clip {
        name: "short_kick_right".to_owned(),
        duration: 0.8,
        looping: false,
        keyframes: vec![
            frame(&bind_pose, 0.0, &[]),
            frame(
                &bind_pose,
                0.18,
                &[
                    (PELVIS, Vec3::new(0.0, -2.0, 0.0)),
                    (SPINE1, Vec3::new(-5.0, 0.0, 0.0)),
                    (LEFT_THIGH, Vec3::new(-9.0, 0.0, 0.0)),
                    (LEFT_SHIN, Vec3::new(8.0, 0.0, 0.0)),
                    (RIGHT_THIGH, Vec3::new(28.0, 0.0, 0.0)),
                    (RIGHT_SHIN, Vec3::new(72.0, 0.0, 0.0)),
                    (RIGHT_FOOT, Vec3::new(-18.0, 0.0, 0.0)),
                    (LEFT_UPPER_ARM, Vec3::new(-12.0, 0.0, 0.0)),
                    (RIGHT_UPPER_ARM, Vec3::new(12.0, 0.0, 0.0)),
                ],
            ),
            frame(
                &bind_pose,
                0.42,
                &[
                    (PELVIS, Vec3::new(-3.0, -3.0, 0.0)),
                    (SPINE1, Vec3::new(-8.0, 0.0, 0.0)),
                    (LEFT_THIGH, Vec3::new(-12.0, 0.0, 0.0)),
                    (LEFT_SHIN, Vec3::new(12.0, 0.0, 0.0)),
                    (RIGHT_THIGH, Vec3::new(-22.0, 0.0, 0.0)),
                    (RIGHT_SHIN, Vec3::new(18.0, 0.0, 0.0)),
                    (RIGHT_FOOT, Vec3::new(8.0, 0.0, 0.0)),
                    (LEFT_UPPER_ARM, Vec3::new(-18.0, 0.0, 0.0)),
                    (RIGHT_UPPER_ARM, Vec3::new(18.0, 0.0, 0.0)),
                ],
            ),
            frame(
                &bind_pose,
                0.62,
                &[
                    (PELVIS, Vec3::new(0.0, -1.0, 0.0)),
                    (SPINE1, Vec3::new(3.0, 0.0, 0.0)),
                    (RIGHT_THIGH, Vec3::new(-8.0, 0.0, 0.0)),
                    (RIGHT_SHIN, Vec3::new(42.0, 0.0, 0.0)),
                    (RIGHT_FOOT, Vec3::new(-12.0, 0.0, 0.0)),
                ],
            ),
            frame(&bind_pose, 0.8, &[]),
        ],
        events: vec![AnimationEvent {
            time: 0.42,
            name: "ball_contact".to_owned(),
        }],
    };
    clip.keyframes.shrink_to_fit();
    Ok(clip)
}

fn frame(bind_pose: &Pose, time: f32, rotations_degrees: &[(usize, Vec3)]) -> Keyframe {
    let mut pose = bind_pose.clone();
    for &(bone, degrees) in rotations_degrees {
        let delta = Quat::from_euler(
            glam::EulerRot::XYZ,
            degrees.x.to_radians(),
            degrees.y.to_radians(),
            degrees.z.to_radians(),
        )
        .normalize();
        pose.bones[bone].rotation = (pose.bones[bone].rotation * delta).normalize();
    }
    Keyframe { time, pose }
}

/// Monotonic absolute-time event cursor for one clip instance.
///
/// Advance by finite non-negative deltas. A zero delta emits nothing. Looping clips
/// preserve event order across any number of wraps; non-looping clips clamp at the end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EventCursor {
    elapsed: f64,
}

impl EventCursor {
    /// Absolute elapsed playback time in seconds.
    pub fn elapsed(&self) -> f64 {
        self.elapsed
    }

    /// Resets playback to the start without changing the clip.
    pub fn reset(&mut self) {
        self.elapsed = 0.0;
    }

    /// Advances playback and returns each crossed event name in chronological order.
    pub fn advance(
        &mut self,
        clip: &Clip,
        delta_seconds: f64,
    ) -> Result<Vec<String>, AnimationError> {
        clip.validate()?;
        if !delta_seconds.is_finite() || delta_seconds < 0.0 {
            return Err(AnimationError::InvalidClip);
        }
        let duration = f64::from(clip.duration);
        let next = if clip.looping {
            self.elapsed + delta_seconds
        } else {
            (self.elapsed + delta_seconds).min(duration)
        };
        if !next.is_finite() || (delta_seconds > 0.0 && next <= self.elapsed) {
            return Err(AnimationError::InvalidClip);
        }
        if next - self.elapsed > duration * 100_000.0 {
            return Err(AnimationError::InvalidClip);
        }
        let mut crossed = Vec::new();
        if delta_seconds > 0.0 {
            let from = self.elapsed;
            for event in &clip.events {
                let event_time = f64::from(event.time);
                if clip.looping {
                    let mut occurrence = (from / duration).floor() * duration + event_time;
                    if occurrence <= from {
                        occurrence += duration;
                    }
                    while occurrence <= next {
                        crossed.push((occurrence, event.name.clone()));
                        let advanced = occurrence + duration;
                        if advanced <= occurrence {
                            return Err(AnimationError::InvalidClip);
                        }
                        occurrence = advanced;
                    }
                } else if event_time > from && event_time <= next {
                    crossed.push((event_time, event.name.clone()));
                }
            }
            crossed.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        self.elapsed = next;
        Ok(crossed.into_iter().map(|(_, name)| name).collect())
    }
}

/// Validates timing and pose shape before using a clip with playback or sampling.
pub fn validate_kick_clip(clip: &Clip) -> Result<(), AnimationError> {
    clip.validate()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Transform};

    fn realistic_player_skeleton() -> Skeleton {
        let starts = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.9, 0.0),
            Vec3::new(0.0, 1.02, 0.0),
            Vec3::new(0.0, 1.2, 0.0),
            Vec3::new(0.0, 1.43, 0.0),
            Vec3::new(0.0, 1.56, 0.0),
            Vec3::new(0.0, 1.4, 0.0),
            Vec3::new(-0.18, 1.42, 0.0),
            Vec3::new(-0.39, 1.2, 0.0),
            Vec3::new(-0.52, 0.98, 0.0),
            Vec3::new(-0.105, 0.91, 0.0),
            Vec3::new(-0.12, 0.52, 0.0),
            Vec3::new(-0.12, 0.12, 0.0),
            Vec3::new(-0.12, 0.045, 0.15),
            Vec3::new(0.0, 1.4, 0.0),
            Vec3::new(0.18, 1.42, 0.0),
            Vec3::new(0.39, 1.2, 0.0),
            Vec3::new(0.52, 0.98, 0.0),
            Vec3::new(0.105, 0.91, 0.0),
            Vec3::new(0.12, 0.52, 0.0),
            Vec3::new(0.12, 0.12, 0.0),
            Vec3::new(0.12, 0.045, 0.15),
        ];
        let parents = [
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(3),
            Some(6),
            Some(7),
            Some(8),
            Some(1),
            Some(10),
            Some(11),
            Some(12),
            Some(3),
            Some(14),
            Some(15),
            Some(16),
            Some(1),
            Some(18),
            Some(19),
            Some(20),
        ];
        Skeleton::new(
            starts
                .iter()
                .enumerate()
                .map(|(i, start)| {
                    let parent_start = parents[i].map_or(Vec3::ZERO, |parent| starts[parent]);
                    let rotation = if i == RIGHT_FOOT {
                        Quat::from_rotation_y(0.17)
                    } else {
                        Quat::IDENTITY
                    };
                    Bone {
                        name: format!("joint_{i}"),
                        parent: parents[i],
                        bind: Transform {
                            translation: *start - parent_start,
                            rotation,
                            ..Transform::default()
                        },
                        length: 0.1,
                    }
                })
                .collect(),
        )
        .unwrap()
    }

    #[test]
    fn authored_kick_is_valid_sampleable_and_has_contact_event() {
        let skeleton = realistic_player_skeleton();
        let clip = short_kick_clip(&skeleton).expect("clip");
        validate_kick_clip(&clip).expect("valid authored clip");
        assert_eq!(clip.name, "short_kick_right");
        assert_eq!(
            clip.sample(0.0).expect("start").bones.len(),
            PLAYER_BONE_COUNT
        );
        assert_eq!(
            clip.sample(0.42).expect("contact").bones.len(),
            PLAYER_BONE_COUNT
        );
        let mut cursor = EventCursor::default();
        assert_eq!(
            cursor.advance(&clip, 0.42).expect("cross contact"),
            ["ball_contact"]
        );
        assert!(cursor.advance(&clip, 1.0).expect("finish").is_empty());
        assert_eq!(cursor.elapsed(), f64::from(clip.duration));
    }

    #[test]
    fn event_cursor_uses_open_closed_interval_and_zero_delta_is_noop() {
        let skeleton = realistic_player_skeleton();
        let clip = short_kick_clip(&skeleton).expect("clip");
        let mut cursor = EventCursor::default();
        assert!(cursor.advance(&clip, 0.0).expect("zero delta").is_empty());
        assert_eq!(
            cursor.advance(&clip, 0.42).expect("inclusive end"),
            ["ball_contact"]
        );
        assert!(cursor.advance(&clip, 0.0).expect("same time").is_empty());
        assert!(cursor
            .advance(&clip, 0.01)
            .expect("after contact")
            .is_empty());
    }

    #[test]
    fn looping_cursor_emits_chronologically_over_multiple_wraps() {
        let skeleton = realistic_player_skeleton();
        let mut clip = short_kick_clip(&skeleton).expect("clip");
        clip.looping = true;
        let mut cursor = EventCursor::default();
        assert_eq!(
            cursor.advance(&clip, 2.0).expect("cross multiple cycles"),
            ["ball_contact", "ball_contact"]
        );
        assert_eq!(cursor.elapsed(), 2.0);
    }

    #[test]
    fn cursor_rejects_invalid_deltas_without_mutating_time() {
        let skeleton = realistic_player_skeleton();
        let clip = short_kick_clip(&skeleton).expect("clip");
        let mut cursor = EventCursor::default();
        assert_eq!(
            cursor.advance(&clip, -0.1),
            Err(AnimationError::InvalidClip)
        );
        assert_eq!(
            cursor.advance(&clip, f64::NAN),
            Err(AnimationError::InvalidClip)
        );
        assert_eq!(cursor.elapsed(), 0.0);
    }

    #[test]
    fn kick_uses_full_bind_pose_and_deforms_right_foot_without_collapse() {
        let skeleton = realistic_player_skeleton();
        let clip = short_kick_clip(&skeleton).expect("clip");
        assert_eq!(clip.keyframes.first().unwrap().pose, skeleton.bind_pose());
        assert_eq!(clip.keyframes.last().unwrap().pose, skeleton.bind_pose());
        let mut palette = crate::SkinningPalette::new(&skeleton).unwrap();
        let bind = skeleton.bind_pose();
        palette.update_pose(&skeleton, &bind).unwrap();
        let root = palette.joint_position(0).unwrap();
        let bind_foot = palette.joint_position(RIGHT_FOOT).unwrap();
        assert!(root.distance(bind_foot) > 0.05);
        let contact = clip.sample(0.42).unwrap();
        palette.update_pose(&skeleton, &contact).unwrap();
        assert!(
            palette
                .joint_position(RIGHT_FOOT)
                .unwrap()
                .distance(bind_foot)
                > 0.01
        );
        assert!(palette.joint_position(0).unwrap().distance(root) < 1.0e-5);
    }

    #[test]
    fn kick_rejects_wrong_skeleton_size() {
        let skeleton = Skeleton::new(vec![Bone {
            name: "root".into(),
            parent: None,
            bind: Transform::default(),
            length: 1.0,
        }])
        .unwrap();
        assert_eq!(
            short_kick_clip(&skeleton).err(),
            Some(AnimationError::InvalidSkeleton)
        );
    }

    #[test]
    fn event_cursor_rejects_advances_that_cannot_progress_at_large_time() {
        let skeleton = realistic_player_skeleton();
        let mut clip = short_kick_clip(&skeleton).unwrap();
        clip.looping = true;
        let mut cursor = EventCursor { elapsed: 1.0e20 };
        assert_eq!(
            cursor.advance(&clip, 0.42),
            Err(AnimationError::InvalidClip)
        );
        assert_eq!(cursor.elapsed(), 1.0e20);
        let mut cursor = EventCursor::default();
        assert_eq!(
            cursor.advance(&clip, f64::MAX),
            Err(AnimationError::InvalidClip)
        );
        assert_eq!(cursor.elapsed(), 0.0);
    }

    #[test]
    fn clip_validation_rejects_duplicate_keyframes() {
        let skeleton = realistic_player_skeleton();
        let mut clip = short_kick_clip(&skeleton).expect("clip");
        clip.keyframes[2].time = clip.keyframes[1].time;
        assert_eq!(clip.validate(), Err(AnimationError::InvalidClip));
    }

    #[test]
    fn kick_clip_samples_into_reusable_pose_buffer() {
        let skeleton = realistic_player_skeleton();
        let clip = short_kick_clip(&skeleton).expect("clip");
        let expected = clip.sample(0.31).expect("allocating sample");
        let mut reusable = skeleton.bind_pose();
        clip.sample_into(0.31, &mut reusable)
            .expect("sample into existing buffer");
        assert_eq!(reusable.bones, expected.bones);

        reusable.bones.pop();
        assert_eq!(
            clip.sample_into(0.31, &mut reusable),
            Err(AnimationError::PoseSizeMismatch)
        );
    }
}

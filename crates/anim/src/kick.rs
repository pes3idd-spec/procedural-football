//! Authored procedural short-kick animation data and deterministic event playback.

use glam::{Quat, Vec3};

use crate::{AnimationError, AnimationEvent, Clip, Keyframe, Pose};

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
pub fn short_kick_clip() -> Clip {
    let mut clip = Clip {
        name: "short_kick_right".to_owned(),
        duration: 0.8,
        looping: false,
        keyframes: vec![
            frame(0.0, &[]),
            frame(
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
                0.62,
                &[
                    (PELVIS, Vec3::new(0.0, -1.0, 0.0)),
                    (SPINE1, Vec3::new(3.0, 0.0, 0.0)),
                    (RIGHT_THIGH, Vec3::new(-8.0, 0.0, 0.0)),
                    (RIGHT_SHIN, Vec3::new(42.0, 0.0, 0.0)),
                    (RIGHT_FOOT, Vec3::new(-12.0, 0.0, 0.0)),
                ],
            ),
            frame(0.8, &[]),
        ],
        events: vec![AnimationEvent {
            time: 0.42,
            name: "ball_contact".to_owned(),
        }],
    };
    clip.keyframes.shrink_to_fit();
    clip
}

fn frame(time: f32, rotations_degrees: &[(usize, Vec3)]) -> Keyframe {
    let mut pose = Pose::identity(PLAYER_BONE_COUNT);
    for &(bone, degrees) in rotations_degrees {
        pose.bones[bone].rotation = Quat::from_euler(
            glam::EulerRot::XYZ,
            degrees.x.to_radians(),
            degrees.y.to_radians(),
            degrees.z.to_radians(),
        )
        .normalize();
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
        if !next.is_finite() {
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
                        occurrence += duration;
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

    #[test]
    fn authored_kick_is_valid_sampleable_and_has_contact_event() {
        let clip = short_kick_clip();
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
        let clip = short_kick_clip();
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
        let mut clip = short_kick_clip();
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
        let clip = short_kick_clip();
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
    fn clip_validation_rejects_duplicate_keyframes() {
        let mut clip = short_kick_clip();
        clip.keyframes[2].time = clip.keyframes[1].time;
        assert_eq!(clip.validate(), Err(AnimationError::InvalidClip));
    }
}

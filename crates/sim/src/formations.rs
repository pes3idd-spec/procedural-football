//! Deterministic, pitch-relative starting formations for both teams.

use super::PLAYERS_PER_TEAM;
use std::str::FromStr;

/// A starting formation for an eleven-player team.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Formation {
    /// Four defenders, four midfielders and two forwards.
    FourFourTwo,
    /// Four defenders, three midfielders and three forwards; the default.
    #[default]
    FourThreeThree,
    /// Three defenders, five midfielders and two forwards.
    ThreeFiveTwo,
    /// Four defenders, two holding midfielders, three attacking midfielders and one forward.
    FourTwoThreeOne,
}

impl Formation {
    /// All supported formations in stable CLI/documentation order.
    pub const ALL: [Self; 4] = [
        Self::FourFourTwo,
        Self::FourThreeThree,
        Self::ThreeFiveTwo,
        Self::FourTwoThreeOne,
    ];

    /// Returns the canonical command-line spelling of this formation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FourFourTwo => "4-4-2",
            Self::FourThreeThree => "4-3-3",
            Self::ThreeFiveTwo => "3-5-2",
            Self::FourTwoThreeOne => "4-2-3-1",
        }
    }

    pub(super) const fn anchor(self, player_id: usize) -> (f32, f32) {
        const FOUR_FOUR_TWO: [(f32, f32); PLAYERS_PER_TEAM] = [
            (-0.88, 0.0),
            (-0.62, -0.76),
            (-0.68, -0.26),
            (-0.68, 0.26),
            (-0.62, 0.76),
            (-0.22, -0.76),
            (-0.28, -0.25),
            (-0.28, 0.25),
            (-0.22, 0.76),
            (0.34, -0.23),
            (0.34, 0.23),
        ];
        const FOUR_THREE_THREE: [(f32, f32); PLAYERS_PER_TEAM] = [
            (-0.88, 0.0),
            (-0.62, -0.76),
            (-0.68, -0.26),
            (-0.68, 0.26),
            (-0.62, 0.76),
            (-0.23, -0.56),
            (-0.28, 0.0),
            (-0.23, 0.56),
            (0.25, -0.55),
            (0.34, 0.0),
            (0.25, 0.55),
        ];
        const THREE_FIVE_TWO: [(f32, f32); PLAYERS_PER_TEAM] = [
            (-0.88, 0.0),
            (-0.68, -0.66),
            (-0.72, 0.0),
            (-0.68, 0.66),
            (-0.20, -0.78),
            (-0.25, -0.39),
            (-0.30, 0.0),
            (-0.25, 0.39),
            (-0.20, 0.78),
            (0.34, -0.23),
            (0.34, 0.23),
        ];
        const FOUR_TWO_THREE_ONE: [(f32, f32); PLAYERS_PER_TEAM] = [
            (-0.88, 0.0),
            (-0.62, -0.76),
            (-0.68, -0.26),
            (-0.68, 0.26),
            (-0.62, 0.76),
            (-0.26, -0.30),
            (-0.26, 0.30),
            (0.02, -0.64),
            (0.06, 0.0),
            (0.02, 0.64),
            (0.40, 0.0),
        ];

        let anchors = match self {
            Self::FourFourTwo => &FOUR_FOUR_TWO,
            Self::FourThreeThree => &FOUR_THREE_THREE,
            Self::ThreeFiveTwo => &THREE_FIVE_TWO,
            Self::FourTwoThreeOne => &FOUR_TWO_THREE_ONE,
        };
        if player_id < PLAYERS_PER_TEAM {
            anchors[player_id]
        } else {
            (0.0, 0.0)
        }
    }
}

impl FromStr for Formation {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "4-4-2" => Ok(Self::FourFourTwo),
            "4-3-3" => Ok(Self::FourThreeThree),
            "3-5-2" => Ok(Self::ThreeFiveTwo),
            "4-2-3-1" => Ok(Self::FourTwoThreeOne),
            _ => Err("expected one of: 4-4-2, 4-3-3, 3-5-2, 4-2-3-1"),
        }
    }
}

use std::fmt;

use poker_core::bot::PlayError;
use poker_core::hand::HandError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArenaError {
    InvalidConfig(&'static str),
    /// A bot misbehaved (for example returned an illegal action).
    Play(PlayError),
    Engine(HandError),
}

// Lets `?` turn a PlayError into an ArenaError automatically.
impl From<PlayError> for ArenaError {
    fn from(error: PlayError) -> ArenaError {
        ArenaError::Play(error)
    }
}

impl fmt::Display for ArenaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArenaError::InvalidConfig(why) => write!(f, "invalid arena config: {why}"),
            ArenaError::Play(e) => write!(f, "{e}"),
            ArenaError::Engine(e) => write!(f, "engine error: {e}"),
        }
    }
}

impl std::error::Error for ArenaError {}

use std::fmt;

use poker_core::bot::PlayError;
use poker_core::hand::HandError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArenaError {
    InvalidConfig(&'static str),
    /// A bot misbehaved (for example returned an illegal action).
    Play(PlayError),
    Engine(HandError),
    /// A data file (such as the strategy tables) could not be read.
    Data(String),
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
            ArenaError::Data(why) => write!(f, "data error: {why}"),
        }
    }
}

impl std::error::Error for ArenaError {}

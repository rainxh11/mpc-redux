pub mod assets;
pub const APP_NAME: &str = "MPC-REDUX";
#[cfg(feature = "native")]
mod backend;
pub use mpc_preferences::hotkeys;
pub mod media;
#[cfg(feature = "native")]
mod player;

pub mod settings;

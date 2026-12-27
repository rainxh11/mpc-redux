pub mod assets;
pub const APP_NAME: &str = "MPC-REDUX";
#[cfg(feature = "native")]
mod backend;
pub use mpc_preferences::hotkeys;
pub mod media;
#[cfg(feature = "native")]
mod player;

pub mod settings;

#[cfg(any(test, feature = "native"))]
mod file_info;

#[cfg(any(test, feature = "native"))]
mod jump;
#[cfg(any(test, feature = "native"))]
mod timecode;

#[cfg(all(test, not(feature = "native")))]
mod pan_scan;

#[cfg(all(windows, any(test, feature = "native")))]
mod alerts;

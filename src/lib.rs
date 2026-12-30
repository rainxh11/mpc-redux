pub mod assets;
pub const APP_NAME: &str = "MPC-REDUX";
#[cfg(feature = "native")]
mod backend;
pub use mpc_preferences::hotkeys;
pub mod media;
#[cfg(all(windows, any(test, feature = "native")))]
mod mpcvr;
#[cfg(any(test, feature = "native"))]
mod recent;
#[cfg(feature = "native")]
mod player;
#[cfg(all(windows, any(test, feature = "native")))]
mod subsource_key;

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

#[cfg(any(test, feature = "native"))]
mod native_profile;

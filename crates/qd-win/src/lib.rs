//! Windows 实现。
#![cfg(windows)]

mod announce;
mod app;
mod autostart;
mod chime;
mod clock;
mod fetch;
mod forecast;
mod helper;
mod hotkey;
mod location;
mod look;
mod menu;
mod net;
mod open;
mod player;
mod popup;
mod raster;
#[doc(hidden)]
pub mod render_gdi;
mod store;
mod taskbar;
mod tray;
mod tray_icon;
mod util;

pub use app::run;

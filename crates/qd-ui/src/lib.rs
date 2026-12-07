//! 平台无关的界面层：布局、交互状态，输出绘制指令，由各平台渲染。
#![forbid(unsafe_code)]

pub mod announce;
pub mod bar;
pub mod display_list;
pub mod forecast;
pub mod geometry;
pub mod layout;
pub mod paint;
pub mod placement;
pub mod prefs;
pub mod theme;
pub mod view;

pub use display_list::{Align, Cmd, Color, DisplayList};
pub use geometry::{Point, Rect};
pub use paint::paint;
pub use prefs::{Act, Prefs, Status, Update};
pub use theme::Theme;
pub use view::{Clock, Key, Response, View};

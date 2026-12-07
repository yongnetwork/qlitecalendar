//! 纯逻辑层：万年历、节假日、报时规则、设置。不依赖任何平台 API。
#![forbid(unsafe_code)]

pub mod calendar;
pub mod chime;
#[rustfmt::skip]
mod cities_data;
pub mod date;
pub mod hotkey;
pub mod settings;
pub mod weather;

pub use date::Date;

/// 产品名
pub const APP_NAME: &str = "轻点日历";

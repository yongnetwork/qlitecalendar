//! 整点报时：什么时候报、报不报、说什么、响什么。都是纯函数，不碰时钟和声卡。

pub mod rules;
pub mod schedule;
pub mod speech;
pub mod synth;

pub use rules::{Context, Rules, Sound};
pub use schedule::{LocalTime, Scheduler, Slot};

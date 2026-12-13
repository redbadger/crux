//! `#[event]` can only be used on an enum.

use crux_core::macros::event;

#[event]
pub struct Event {
    count: u32,
}

fn main() {}

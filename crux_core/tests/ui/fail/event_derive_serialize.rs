//! `#[event]` derives `Serialize` itself, so a second derive is an error.

use crux_core::macros::event;
use serde::Serialize;

#[event]
#[derive(Debug, Serialize)]
pub enum Event {
    Increment,
}

fn main() {}

//! The only marker that `#[event]` accepts is `#[event(internal)]`.

use crux_core::macros::event;

#[event]
pub enum Event {
    Increment,
    #[event(private)]
    Saved(String),
}

fn main() {}

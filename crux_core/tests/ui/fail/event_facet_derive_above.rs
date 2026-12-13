//! A derive above `#[event]` sees the enum before the macro changes it. The
//! macro cannot see that derive, so the error comes from `Facet`.

use crux_core::macros::event;
use facet::Facet;

#[derive(Debug, Facet)]
#[event]
pub enum Event {
    Increment,
}

fn main() {}

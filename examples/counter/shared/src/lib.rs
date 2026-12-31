#![allow(clippy::unsafe_derive_deserialize)]

mod app;

crux_core::ffi!(Counter);

pub use app::*;
pub use crux_core::Core;

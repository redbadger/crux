#![allow(clippy::unsafe_derive_deserialize)]

pub mod app;
pub mod capabilities;

crux_core::ffi!(NoteEditor);

pub use app::*;
pub use crux_core::Core;
pub use crux_kv as kv;

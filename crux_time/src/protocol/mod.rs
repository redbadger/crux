//! The original enum-shaped protocol.
//!
//! [`TimeRequest`] and [`TimeResponse`] are deprecated in favour of
//! [`crux_time::operation`](crate::operation); [`TimerId`], [`Instant`] and
//! [`Duration`] are shared by both APIs. The module allows the lint because
//! the derives and impls here name the deprecated enums.
#![allow(deprecated)]

#[cfg(feature = "chrono")]
pub mod chrono;
pub mod duration;
pub mod instant;

use crux_core::capability::Operation;
use facet::Facet;
use facet_generate_attrs as fg;
use serde::{Deserialize, Serialize};

pub use duration::Duration;
pub use instant::Instant;

#[derive(Facet, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[repr(C)]
#[allow(deprecated)]
#[deprecated(
    since = "0.19.0",
    note = "use crux_time::operation::{Now, NotifyAt, NotifyAfter, ClearTimer} and crux_time::clock::Time; removed in the next breaking release"
)]
#[facet(fg::namespace = "crux_time")]
pub enum TimeRequest {
    Now,
    NotifyAt {
        id: TimerId,
        instant: Instant,
    },
    NotifyAfter {
        id: TimerId,
        duration: Duration,
    },
    /// Ask the shell to release the resources behind the timer `id`.
    ///
    /// The shell must answer with [`TimeResponse::Cleared`] even if it does not
    /// know `id`. If the app starts a timer and clears it in the same call to the
    /// core, the core does not send the request that starts the timer. The shell
    /// then gets only this request.
    Clear {
        id: TimerId,
    },
}

#[derive(Facet, Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[facet(fg::namespace = "crux_time")]
pub struct TimerId(pub usize);

#[derive(Facet, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[repr(C)]
#[allow(deprecated)]
#[deprecated(
    since = "0.19.0",
    note = "use crux_time::operation::{Now, NotifyAt, NotifyAfter, ClearTimer} and crux_time::clock::Time; removed in the next breaking release"
)]
#[facet(fg::namespace = "crux_time")]
pub enum TimeResponse {
    Now { instant: Instant },
    InstantArrived { id: TimerId },
    DurationElapsed { id: TimerId },
    Cleared { id: TimerId },
}

#[allow(deprecated)]
impl Operation for TimeRequest {
    type Output = TimeResponse;
}

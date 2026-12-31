//! Delivers a span guard from Core to the command's waiting side.

use std::sync::Arc;

use crate::{CoreRuntimeObserver, RuntimeContextId};

/// Ends an effect span when the command stops waiting, independently of the shell.
pub struct SpanGuard {
    pub(crate) id: RuntimeContextId,
    pub(crate) observer: Arc<dyn CoreRuntimeObserver + Send + Sync>,
}

impl Drop for SpanGuard {
    fn drop(&mut self) {
        self.observer.effect_ended(self.id);
    }
}

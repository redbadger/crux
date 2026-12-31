/// Writes the `CoreFfi` class, through which a shell calls the core.
///
/// `BoltFFI` exports the class. Call the macro once, at the root of the app's crate.
/// That crate must depend on `boltffi`. Do not call `boltffi::scaffolding!()` as well,
/// because the macro calls it.
///
/// If a method of `CoreFfi` fails, it returns the message of the
/// [`BridgeError`](crate::bridge::BridgeError), which `BoltFFI` throws in the shell.
///
/// If the app sends its effects through an
/// [`EffectRouter`](crate::effects::EffectRouter), write `CoreFfi` by hand.
///
/// ```ignore
/// // lib.rs
/// crux_core::ffi!(Counter);
/// ```
#[macro_export]
macro_rules! ffi {
    ($app:ty) => {
        ::boltffi::scaffolding!();

        /// The main interface used by the shell
        #[::boltffi::export]
        pub struct CoreFfi {
            core: $crate::bridge::Bridge<$app>,
        }

        impl ::core::default::Default for CoreFfi {
            fn default() -> Self {
                Self::new()
            }
        }

        #[::boltffi::export]
        #[allow(clippy::used_underscore_items)]
        impl CoreFfi {
            #[must_use]
            pub fn new() -> Self {
                Self {
                    core: $crate::bridge::Bridge::new($crate::Core::new()),
                }
            }

            /// Send an event to the app and return the effects.
            /// # Errors
            /// If `data` cannot be deserialized into an event, or if the effects cannot be
            /// serialized.
            pub fn update(&self, data: &[u8]) -> Result<Vec<u8>, String> {
                let mut effects = Vec::new();
                self.core
                    .update(data, &mut effects)
                    .map(|()| effects)
                    .map_err(|e| e.to_string())
            }

            /// Resolve an effect and return the effects.
            /// # Errors
            /// If `data` cannot be deserialized into the output of the effect, or if `id`
            /// does not identify a request that the shell can still resolve.
            pub fn resolve(&self, id: u32, data: &[u8]) -> Result<Vec<u8>, String> {
                let mut effects = Vec::new();
                self.core
                    .resolve($crate::bridge::EffectId::from(id), data, &mut effects)
                    .map(|()| effects)
                    .map_err(|e| e.to_string())
            }

            /// Get the current `ViewModel`.
            /// # Errors
            /// If the view cannot be serialized.
            pub fn view(&self) -> Result<Vec<u8>, String> {
                let mut view_model = Vec::new();
                self.core
                    .view(&mut view_model)
                    .map(|()| view_model)
                    .map_err(|e| e.to_string())
            }
        }
    };
}

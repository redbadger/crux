/// Writes the `CoreFfi` class, through which a shell calls the core.
///
/// `BoltFFI` exports the class. Call the macro once, at the root of the app's crate.
/// That crate must depend on `boltffi`. Do not call `boltffi::scaffolding!()` as well,
/// because the macro calls it.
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
            /// # Panics
            /// If the event cannot be deserialized.
            /// In production you should handle the error properly.
            #[must_use]
            pub fn update(&self, data: &[u8]) -> Vec<u8> {
                let mut effects = Vec::new();
                match self.core.update(data, &mut effects) {
                    Ok(()) => effects,
                    Err(e) => panic!("{e}"),
                }
            }

            /// Resolve an effect and return the effects.
            /// # Panics
            /// If the `data` cannot be deserialized into an effect or the `effect_id` is invalid.
            /// In production you should handle the error properly.
            #[must_use]
            pub fn resolve(&self, id: u32, data: &[u8]) -> Vec<u8> {
                let mut effects = Vec::new();
                match self
                    .core
                    .resolve($crate::bridge::EffectId::from(id), data, &mut effects)
                {
                    Ok(()) => effects,
                    Err(e) => panic!("{e}"),
                }
            }

            /// Get the current `ViewModel`.
            /// # Panics
            /// If the view cannot be serialized.
            /// In production you should handle the error properly.
            #[must_use]
            pub fn view(&self) -> Vec<u8> {
                let mut view_model = Vec::new();
                match self.core.view(&mut view_model) {
                    Ok(()) => view_model,
                    Err(e) => panic!("{e}"),
                }
            }
        }
    };
}

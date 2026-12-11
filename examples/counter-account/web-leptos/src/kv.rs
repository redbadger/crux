use crux_kv::{
    Value,
    error::KeyValueError,
    operation::{DeleteValue, GetValue, SetValue, ValueResult},
};
use web_sys::Storage;

/// A key-value store over the `localStorage` of the browser.
///
/// Each handler has its own store with its own key prefix. Thus the counter
/// and the account package cannot read or change the values of the other,
/// even if they use the same key. `localStorage` holds strings, so the store
/// keeps each value as hexadecimal text.
pub struct KeyValueStore {
    prefix: &'static str,
}

impl KeyValueStore {
    pub const fn new(prefix: &'static str) -> Self {
        Self { prefix }
    }

    /// Answers with the value stored under the key, or `Value::None`.
    pub fn get(&self, operation: &GetValue) -> ValueResult {
        Self::with_storage(|storage| self.read(storage, &operation.key))
    }

    /// Answers with the value that the new value replaced.
    pub fn set(&self, operation: &SetValue) -> ValueResult {
        Self::with_storage(|storage| {
            let previous = self.read(storage, &operation.key)?;
            storage
                .set_item(&self.key(&operation.key), &encode(&operation.value))
                .map_err(|_| "cannot write to localStorage")?;
            Ok(previous)
        })
    }

    /// Answers with the value that the store removed.
    pub fn delete(&self, operation: &DeleteValue) -> ValueResult {
        Self::with_storage(|storage| {
            let previous = self.read(storage, &operation.key)?;
            storage
                .remove_item(&self.key(&operation.key))
                .map_err(|_| "cannot remove from localStorage")?;
            Ok(previous)
        })
    }

    fn key(&self, key: &str) -> String {
        format!("{}{key}", self.prefix)
    }

    fn read(&self, storage: &Storage, key: &str) -> Result<Value, &'static str> {
        let text = storage
            .get_item(&self.key(key))
            .map_err(|_| "cannot read from localStorage")?;
        Ok(text
            .and_then(|text| decode(&text))
            .map_or(Value::None, Value::Bytes))
    }

    fn with_storage(f: impl FnOnce(&Storage) -> Result<Value, &'static str>) -> ValueResult {
        let result = web_sys::window()
            .and_then(|window| window.local_storage().ok().flatten())
            .ok_or("localStorage is not available")
            .and_then(|storage| f(&storage));
        match result {
            Ok(value) => ValueResult::Ok(value),
            Err(message) => ValueResult::Err(KeyValueError::Io {
                message: message.to_string(),
            }),
        }
    }
}

fn encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

fn decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

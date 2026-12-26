import CruxKv
import Foundation

/// A key-value store over `UserDefaults`.
///
/// Each handler has its own store with its own key prefix. Thus the counter
/// and the account package cannot read or change the values of the other,
/// even if they use the same key.
struct KeyValueStore: Sendable {
    let prefix: String

    /// `UserDefaults` is thread-safe, so the store reads it again for each
    /// operation and keeps no reference to it.
    private var defaults: UserDefaults { .standard }

    /// Answers with the value stored under the key, or `Value.none`.
    func get(_ operation: GetValue) -> ValueResult {
        .ok(read(operation.key))
    }

    /// Answers with the value that the new value replaced.
    func set(_ operation: SetValue) -> ValueResult {
        let previous = read(operation.key)
        defaults.set(Data(operation.value), forKey: prefix + operation.key)
        return .ok(previous)
    }

    /// Answers with the value that the store removed.
    func delete(_ operation: DeleteValue) -> ValueResult {
        let previous = read(operation.key)
        defaults.removeObject(forKey: prefix + operation.key)
        return .ok(previous)
    }

    private func read(_ key: String) -> Value {
        guard let data = defaults.data(forKey: prefix + key) else { return .none }
        return .bytes([UInt8](data))
    }
}

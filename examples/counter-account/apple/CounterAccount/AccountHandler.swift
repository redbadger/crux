import Account
import CruxKv

/// The shell's side of the effects of the account package.
///
/// The generated `Core` handles the render of the package, so this handler
/// has no `render` method. The package keeps the signed-in user in a store of
/// its own, apart from the store of the counter.
struct AccountHandler: Account.EffectHandler {
    let store = KeyValueStore(prefix: "account.")

    func kvGet(_ operation: GetValue) async -> ValueResult {
        store.get(operation)
    }

    func kvSet(_ operation: SetValue) async -> ValueResult {
        store.set(operation)
    }

    func kvDelete(_ operation: DeleteValue) async -> ValueResult {
        store.delete(operation)
    }
}

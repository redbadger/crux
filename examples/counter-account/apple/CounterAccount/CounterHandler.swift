import Account
import App
import CruxKv

/// The shell's side of the effects of the counter.
///
/// It handles the effects of the counter itself. It gives the effects of the
/// nested account package to `account`. The generated `EffectDispatcher`
/// sends each `.account` effect to that handler, so this handler does not
/// match on them.
///
/// The `App` module and the `Account` module both declare `EffectHandler`,
/// so this file qualifies the name.
struct CounterHandler: App.EffectHandler {
    let store = KeyValueStore(prefix: "counter.")

    let account: any Account.EffectHandler = AccountHandler()

    func kvGet(_ operation: GetValue) async -> ValueResult {
        store.get(operation)
    }

    func kvSet(_ operation: SetValue) async -> ValueResult {
        store.set(operation)
    }
}

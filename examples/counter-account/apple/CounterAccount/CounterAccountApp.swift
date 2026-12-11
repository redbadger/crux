import App
import SwiftUI

/// The `App` module of the core and the `App` protocol of SwiftUI have the
/// same name, so this file qualifies the protocol.
@main
struct CounterAccountApp: SwiftUI.App {
    @State private var core: Core

    init() {
        let core = Core(handler: CounterHandler())
        // The counter sends the start event of the account package to the
        // package, so the shell sends only one start event.
        core.update(.start)
        _core = State(initialValue: core)
    }

    var body: some Scene {
        WindowGroup {
            ContentView()
                .environment(core)
        }
    }
}

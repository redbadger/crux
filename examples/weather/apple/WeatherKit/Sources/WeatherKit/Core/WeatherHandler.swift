import App

/// `WeatherHandler` is the shell's side of the effect protocol. It holds one
/// handler for each effect group, and the generated `GroupedEffectHandler`
/// extension forwards the methods of each group to that handler. Nothing here
/// calls `resolve`. The generated `EffectDispatcher` does that, as often as
/// the kind of the operation says.
///
/// The location effects are in no group, so `WeatherHandler` implements them
/// itself, in `location.swift`. There is no `render` method. The generated
/// `Core` handles `Render` before the dispatcher gets it, so the default
/// no-op of the protocol applies.
public nonisolated struct WeatherHandler: GroupedEffectHandler {
    public let network: any NetworkHandler
    public let store: any StoreHandler
    public let time: any TimeHandler

    public init(network: any NetworkHandler, store: any StoreHandler, time: any TimeHandler) {
        self.network = network
        self.store = store
        self.time = time
    }
}

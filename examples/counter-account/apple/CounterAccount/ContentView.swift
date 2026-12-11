import App
import SwiftUI

struct ContentView: View {
    @Environment(Core.self) var core

    var body: some View {
        VStack {
            Text("Crux Counter Account Example")
                .font(.title)
                .padding()
            Text("Rust Core, Swift Shell (SwiftUI)")
                .padding(.bottom)
            AccountView(view: core.view.account) { event in
                core.update(.account(event))
            }
            if let count = core.view.count {
                Text(count)
                    .font(.largeTitle)
                    .padding()
                HStack {
                    ActionButton(label: "Dec", color: .yellow) {
                        core.update(.decrement)
                    }
                    ActionButton(label: "Inc", color: .red) {
                        core.update(.increment)
                    }
                }
            }
        }
        .padding()
    }
}

struct ActionButton: View {
    var label: String
    var color: Color
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(label)
                .fontWeight(.bold)
                .font(.body)
                .padding(EdgeInsets(top: 10, leading: 15, bottom: 10, trailing: 15))
                .background(color)
                .cornerRadius(10)
                .foregroundColor(.white)
                .padding()
        }
        .buttonStyle(.plain)
    }
}

#Preview {
    ContentView()
        .environment(Core(handler: CounterHandler()))
}

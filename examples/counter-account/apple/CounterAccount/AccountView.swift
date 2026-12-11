import Account
import SwiftUI

/// The UI of the account package.
///
/// The view knows only the types of the package. The host gives it the view
/// model of the package and a closure that wraps each event of the package in
/// an event of the host.
struct AccountView: View {
    let view: Account.ViewModel
    let send: (Account.Event) -> Void

    var body: some View {
        if let user = view.user {
            HStack {
                Text("Signed in as \(user)")
                Button("Sign out") {
                    send(.signOut)
                }
            }
            .padding()
        } else {
            HStack {
                TextField(
                    "User name",
                    text: Binding(
                        get: { view.input },
                        set: { send(.userName($0)) }
                    )
                )
                .onSubmit { send(.signIn) }
                .userNameInput()
                .frame(maxWidth: 200)
                Button("Sign in") {
                    send(.signIn)
                }
                .disabled(!view.canSignIn)
            }
            .padding()
        }
    }
}

private extension View {
    /// Stops iOS from changing the user name. Autocorrect and automatic
    /// capitals would otherwise change the name that the user types.
    func userNameInput() -> some View {
        #if os(iOS)
            textInputAutocapitalization(.never)
                .autocorrectionDisabled()
        #else
            autocorrectionDisabled()
        #endif
    }
}

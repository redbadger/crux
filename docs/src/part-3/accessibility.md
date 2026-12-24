# Accessibility

The shell of a Crux app is an ordinary SwiftUI, Jetpack Compose or web app, so
it has the full accessibility support of its platform. VoiceOver, TalkBack and
browser screen readers work with the controls that the shell already uses, and
Crux doesn't put anything between them.

The shell can only describe what it knows, though. If the core says that the
email field is invalid, every shell can tell the user. If the core only sends a
red border colour, or doesn't say anything, each shell has to work out the
meaning for itself, and the shells will soon disagree.

In this chapter we'll look at how to divide the work between the core and the
shell. We'll use a small sign-in screen as the example. You don't need a new
capability crate for any of this: the view model, two small custom operations
and one event are enough.

## What belongs where

The division is the same as for any other
[managed effect](../part-2/effects.md). The core decides what should happen, and
the shell knows how to do it on its platform.

The core owns:

- **The state of each control.** Examples are loading, disabled, selected,
  expanded, invalid and the progress of a task. These belong in the `ViewModel`.
- **Requests that happen once.** Examples are a message for the screen reader to
  speak and a move of the focus to a different control. These are effects.
- **Behaviour that depends on a user preference.** For example, a tour stops
  advancing by itself when the user prefers reduced motion. The shell reports
  the preference as an `Event`.

The shell owns:

- **Controls and their semantics.** Use the native control where there is one,
  such as `Button`, `TextField` or an HTML `<button>`. Add accessibility
  modifiers or ARIA attributes only for what the native control doesn't provide.
- **Appearance.** Layout, text size, contrast and animation stay in the shell.

The words can live on either side. In this chapter the core sends message ids and
the shell localizes them, because each platform has good tools for translation,
plurals and dates. If your app has one language, or you want one set of
translations for every shell, `view` can make the finished strings instead. If
there is more than one language, the shell then reports the locale as an `Event`.
In both cases, the core decides which message the user gets.

## Semantics in the view model

Here is the view model for the sign-in screen. The label, the hint and the error
of the email field are separate, so that a shell can give each one to the
matching platform API. They are message ids and not finished sentences, because
the shell does the localization in this example.

```rust,ignore
// Rust
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ViewModel {
    pub status: ScreenStatus,
    pub email: TextFieldState,
    pub details_expanded: bool,
    pub selected: Option<AccountKind>,
    /// Set while a task of known length is running.
    pub progress: Option<Progress>,
}

#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum ScreenStatus {
    Loading,
    Ready,
    Submitting,
}

#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextFieldState {
    pub label: MessageId,
    pub hint: Option<MessageId>,
    pub error: Option<MessageId>,
    pub disabled: bool,
}

/// The shell has a localized string for each of these.
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum MessageId {
    EmailLabel,
    EmailHint,
    EmailRequired,
    EmailInvalid,
    Saved,
}

#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum AccountKind {
    Personal,
    Work,
}

#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub value: u32,
    pub max: u32,
}
```

The `view` function creates it from the model, as usual:

```rust,ignore
// Rust
#[derive(Default)]
pub struct Model {
    started: bool,
    submitting: bool,
    email: String,
    email_error: Option<MessageId>,
    details_expanded: bool,
    selected: Option<AccountKind>,
    bytes_sent: u32,
    bytes_total: Option<u32>,
    reduced_motion: bool,
}

fn view(&self, model: &Model) -> ViewModel {
    let status = if !model.started {
        ScreenStatus::Loading
    } else if model.submitting {
        ScreenStatus::Submitting
    } else {
        ScreenStatus::Ready
    };

    ViewModel {
        status,
        email: TextFieldState {
            label: MessageId::EmailLabel,
            hint: Some(MessageId::EmailHint),
            error: model.email_error,
            disabled: model.submitting,
        },
        details_expanded: model.details_expanded,
        selected: model.selected,
        progress: model.bytes_total.map(|max| Progress {
            value: model.bytes_sent,
            max,
        }),
    }
}
```

### The email field in each shell

Each shell gives the state of the field to its native text field. In these
examples, `text` is a function in the shell that finds the localized string for
a `MessageId`.

In SwiftUI, the error takes the place of the hint, so that VoiceOver can read it
with the field:

```swift
// Swift
TextField(text(view.email.label), text: $draft)
    .onChange(of: draft) { core.update(.editEmail(draft)) }
    .accessibilityHint((view.email.error ?? view.email.hint).map(text) ?? "")
    .disabled(view.email.disabled)
if let error = view.email.error {
    Text(text(error))
}
```

In Compose, `OutlinedTextField` has a parameter for each part:

```kotlin
// Kotlin
OutlinedTextField(
    value = draft,
    onValueChange = {
        draft = it
        core.update(Event.EditEmail(it))
    },
    enabled = !view.email.disabled,
    isError = view.email.error != null,
    label = { Text(text(view.email.label)) },
    supportingText = {
        (view.email.error ?: view.email.hint)?.let { Text(text(it)) }
    },
)
```

On the web, a `<label>` names the field, and `aria-describedby` connects it to
the hint and the error. This is the HTML for an email address that isn't valid:

```html
<!-- HTML -->
<label for="email">Email</label>
<input
  id="email"
  type="email"
  aria-invalid="true"
  aria-describedby="email-hint email-error"
/>
<p id="email-hint">Use your work address</p>
<p id="email-error">Enter a valid email address</p>
```

### The other fields

The rest of the view model has equivalents on each platform too:

| View model | SwiftUI | Compose | Web |
| --- | --- | --- | --- |
| `status` is `Loading` | `ProgressView` | `CircularProgressIndicator` | `aria-busy="true"` on the region |
| `details_expanded` | `DisclosureGroup(isExpanded:)` | `expand` and `collapse` semantics actions | `aria-expanded` on the button |
| `selected` | `.accessibilityAddTraits(.isSelected)` | `Modifier.selectable` | a radio button, or `aria-selected` on a tab or an option |
| `progress` | `ProgressView(value:total:)` | `progressBarRangeInfo` semantics | `<progress>` |

A loading indicator also needs a localized name, because a spinner alone doesn't
tell a screen reader user what is loading.

## Announcements and focus

Some things happen once and aren't part of the state of the screen. After a
save, we want the screen reader to say "Saved". After the user submits an email
address that isn't valid, we want to move the focus back to the email field. If
these were in the view model, each new render could repeat the message, or take
the focus away from the control to which the user has since moved.

Both are a good fit for a
[notification](../part-2/capabilities.md#notifications-and-streams). This is an
operation that the shell performs without an answer to the core:

```rust,ignore
// Rust
use crux_core::macros::Operation;

#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum FocusTarget {
    Email,
    Submit,
}

/// Ask the shell to speak `message` once. The shell localizes it.
#[derive(Operation, Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[operation(notify)]
pub struct Announce {
    pub message: MessageId,
}

/// Ask the shell to move focus to `target` once.
#[derive(Operation, Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[operation(notify)]
pub struct MoveFocus {
    pub target: FocusTarget,
}

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    Announce(Announce),
    MoveFocus(MoveFocus),
}
```

In `update`, `Command::notify_shell` sends them:

```rust,ignore
// Rust
Event::Submit => {
    model.email_error = validate_email(&model.email);
    if model.email_error.is_some() {
        Command::all([
            render(),
            Command::notify_shell(MoveFocus {
                target: FocusTarget::Email,
            })
            .into(),
        ])
    } else {
        model.submitting = true;
        render()
    }
}
Event::Saved => {
    model.submitting = false;
    Command::all([
        render(),
        Command::notify_shell(Announce {
            message: MessageId::Saved,
        })
        .into(),
    ])
}
```

Put `render()` first. The generated
[`Core`](../part-4/typegen.md#the-generated-core) processes effects in order, so
the shell has the new view model before it gets the request to move the focus.

We don't announce the validation error. The error is part of the field, so the
screen reader can read it when the focus arrives there. With an announcement as
well, the user could hear the same message twice.

### Move the focus

The shell can have the new view model before its UI framework has updated the
screen. SwiftUI and Compose shells can store the target in the effect handler,
and let the view move the focus when it updates.

In SwiftUI, the focus of VoiceOver and the focus of the keyboard are separate,
so the view sets both:

```swift
// Swift
@MainActor
@Observable
final class SignInHandler {
    var requestedFocus: FocusTarget?
}

nonisolated extension SignInHandler: EffectHandler {
    func moveFocus(_ operation: MoveFocus) {
        let target = operation.target
        Task { @MainActor in requestedFocus = target }
    }
}

// In the view:
@AccessibilityFocusState private var accessibilityFocus: FocusTarget?
@FocusState private var keyboardFocus: FocusTarget?

// On the text field:
.accessibilityFocused($accessibilityFocus, equals: .email)
.focused($keyboardFocus, equals: .email)

// On the screen:
.onChange(of: handler.requestedFocus) { _, target in
    guard let target else { return }
    accessibilityFocus = target
    keyboardFocus = target
    handler.requestedFocus = nil
}
```

The Compose version uses a `FocusRequester`, which the text field gets through
`Modifier.focusRequester(emailFocus)`:

```kotlin
// Kotlin
// In the handler:
val requestedFocus = MutableStateFlow<FocusTarget?>(null)

override fun moveFocus(operation: MoveFocus) {
    requestedFocus.value = operation.target
}

// In the composable:
val requestedFocus by handler.requestedFocus.collectAsState()

LaunchedEffect(requestedFocus) {
    if (requestedFocus == FocusTarget.EMAIL) emailFocus.requestFocus()
    handler.requestedFocus.value = null
}
```

Both versions clear the target after they use it. Without that step, a second
request for the same target doesn't change the value, so the focus doesn't move.

On the web, the handler can find the element and focus it. Here, `domId` is a
function in the shell that gives the element id for a `FocusTarget`:

```typescript
// TypeScript
moveFocus(operation: MoveFocus): void {
    document.getElementById(domId(operation.target))?.focus();
}
```

This works if the element is already on the page. If the same update adds the
element or enables it, wait until the framework has updated the DOM (in React,
move the focus from an effect hook). An element that can't normally take the
focus, such as a heading, needs `tabindex="-1"`.

### Announce a message

SwiftUI has an API for announcements:

```swift
// Swift
func announce(_ operation: Announce) {
    AccessibilityNotification.Announcement(text(operation.message)).post()
}
```

On Android and the web, use a live region. This is an element whose text the
screen reader speaks when the text changes. (Android also has
`View.announceForAccessibility`, but it is deprecated from API level 36.)

```kotlin
// Kotlin
// In the handler:
val liveMessage = MutableStateFlow("")

override fun announce(operation: Announce) {
    liveMessage.value = text(operation.message)
}

// In the composable:
val liveMessage by handler.liveMessage.collectAsState()

Text(
    liveMessage,
    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
)
```

```html
<!-- HTML -->
<div id="status" role="status" class="visually-hidden"></div>
```

```typescript
// TypeScript
announce(operation: Announce): void {
    const region = document.getElementById("status");
    if (region) region.textContent = text(operation.message);
}
```

Keep the live region on the page at all times, because a screen reader can miss
a region that is added together with its message. To hide the region, clip it or
move it off the screen. Don't use `display: none` or `visibility: hidden`, which
also hide it from the screen reader.

A live region speaks when its text changes. If your app can announce the same
message twice in a row, clear the region between the two messages.

## User preferences

The shell reads the user's accessibility settings. Most of them change only how
the app looks: text size, contrast and colours, for example. Apply these in the
shell. The core doesn't need to know about them.

If a setting changes what the app does, send it to the core as an event. Reduced
motion can be one of these. Imagine a tour that shows each step for a few
seconds and then advances. For a user who prefers reduced motion, the tour waits
until they select "Next":

```rust,ignore
// Rust
#[derive(Facet, Serialize, Deserialize, Clone, Debug)]
#[repr(C)]
pub enum Event {
    ReducedMotionChanged(bool),
    StepShown,
    Next,
    // ...
}

// In `update`:
Event::ReducedMotionChanged(enabled) => {
    model.reduced_motion = enabled;
    render()
}
Event::StepShown if model.reduced_motion => render(),
// `schedule_advance` starts a timer with `crux_time`.
Event::StepShown => schedule_advance(),
```

The shell sends the event when it starts, and again when the setting changes. It
reads the setting from these places:

- **Apple:** `UIAccessibility.isReduceMotionEnabled` has the value, and
  `UIAccessibility.reduceMotionStatusDidChangeNotification` reports a change.
- **Android:** animations are off when `Settings.Global.ANIMATOR_DURATION_SCALE`
  is `0`. A `ContentObserver` reports a change.
- **Web:** `window.matchMedia("(prefers-reduced-motion: reduce)")` has the value,
  and its `change` event reports a change.

The shell still removes or shortens its own animations when the setting is on.

## Testing

Because the meaning is in the view model and the effects, you can test it in the
core with the same helpers as in
[Testing with managed effects](../part-2/testing-effects.md). This test submits
an email address that isn't valid, and then checks the focus request and the
state of the field:

```rust,ignore
// Rust
#[test]
fn invalid_email_shows_an_error_and_takes_focus() {
    let app = SignIn;
    let mut model = Model {
        started: true,
        email: "not-an-email".into(),
        ..Model::default()
    };

    app.update(Event::Submit, &mut model)
        .expect_render()
        .expect_only_move_focus_with(|op| {
            assert_eq!(op.target, FocusTarget::Email);
        });

    let email = app.view(&model).email;
    assert_eq!(email.error, Some(MessageId::EmailInvalid));
    assert!(!email.disabled);
}
```

You can test a preference in the same way. With reduced motion on, `StepShown`
only renders, and doesn't start a timer:

```rust,ignore
// Rust
#[test]
fn reduced_motion_stops_the_timer() {
    let app = SignIn;
    let mut model = Model {
        reduced_motion: true,
        ..Model::default()
    };

    app.update(Event::StepShown, &mut model).expect_only_render();
}
```

These tests can't tell you if a shell uses the state correctly, so test each
shell too. Automated checks find common problems, such as a control without a
label:

- **Apple:** call `performAccessibilityAudit()` on the `XCUIApplication` in a UI
  test.
- **Android:** check the semantics in Compose UI tests, for example with
  `assertIsNotEnabled()`. For screens that use views, enable the Espresso
  `AccessibilityChecks`.
- **Web:** run [axe](https://github.com/dequelabs/axe-core) on the rendered page,
  for example with `@axe-core/playwright`.

Then use the app yourself with VoiceOver, TalkBack or a browser screen reader.
An automated check can't tell you if the app makes sense when you hear it.

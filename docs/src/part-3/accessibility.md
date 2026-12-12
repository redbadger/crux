# Accessibility

A Crux shell is a real SwiftUI, Jetpack Compose, or HTML app. Its controls
already take part in VoiceOver, TalkBack, and the browser accessibility tree.
The shared core is where the meaning of those controls stays the same on every
platform: which field is invalid, which row is selected, whether a task is
loading, and whether a flow should advance on its own.

Accessibility stays in the controls the shell already builds. This chapter
adds no capability crate. Platform controls, semantic modifiers, and ARIA are
the shell's job. The core publishes the meaning, as view-model state and, for
a few one-shot moments, as effects.

## Why the architecture helps

Cross-platform toolkits that draw their own pixels, or that wrap UI in an
abstraction the platform accessibility tree cannot see, have to rebuild that
tree themselves. A control can look right and still have no role, no name, or
no value. The gaps show up late, and they differ on every operating system.

Crux keeps the UI in the platform's own toolkit, the same split described in
the [overview](../overview.md#native-ui):

- SwiftUI views and UIKit controls are what VoiceOver already knows how to
  read.
- Compose and Android views are what TalkBack already knows how to read.
- Semantic HTML (`button`, `label`, headings, landmarks) is what a browser
  exposes. ARIA fills in a role the HTML does not have. It is a poor
  substitute for the element that already has that role.

The core does not draw those controls, so it cannot paper over a missing
label. What it can do is hold the decision behind the label. Every shell then
maps one `ViewModel` and one set of effects, and a disabled submit button is
disabled for the same reason on iOS, Android, and the web.

## The core and the shell

Draw the line in the same place as for any other effect. The core owns the
intent. The shell owns the platform mechanism. See
[Managed effects](../part-2/effects.md).

The shared core owns:

- **Semantic state.** Loading, ready, submitting, disabled, expanded,
  selected, and progress are facts about the screen, so they belong in the
  `ViewModel`.
- **Validation and status.** Which rule failed, and whether that failure is an
  error the user must fix. The shell turns that into copy.
- **One-shot intents.** A screen-reader announcement, or a programmatic focus
  move, that should happen once and then be forgotten.
- **Preference-driven behaviour.** When a system setting changes what the app
  *does* (for example, a tour stops auto-advancing), the shell reports the
  setting as an `Event` and the core decides.

Each shell owns:

- **Native controls and semantic modifiers.** `Button`, `TextField`,
  `Modifier.semantics`, `accessibilityLabel`, and ARIA attributes.
- **Localization and formatting.** The words that are spoken and shown, and
  the locale's numbers, dates, and units.
- **Presentation.** Layout, Dynamic Type and font scale, contrast, and motion
  styling. A larger font or a different animation curve does not change the
  core's decisions, so the core never hears about it.

A string the shell would have to parse ("the red one is the error") is a sign
the meaning is still trapped in presentation. Give that meaning a field.

## Semantics in the view model

The `ViewModel` is the contract the shell renders. Derive `Facet` so
[type generation](../part-4/typegen.md#events-viewmodel-and-other-data-types)
can emit it, and keep label, hint, and error as separate fields. A shell can
then bind each one to the platform API for that role. An enum that crosses the
FFI needs `#[repr(C)]`.

Message ids, rather than finished sentences, keep localization in the shell.
The counter's view model carries a finished string because that app is not
localized. A screen reader needs the role either way: even a `String` label
must not be the only place an error exists.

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

/// One text field. `label`, `hint`, and `error` are message ids the shell
/// localizes. `disabled` is the control's enabled state.
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextFieldState {
    pub label: MessageId,
    pub hint: Option<MessageId>,
    pub error: Option<MessageId>,
    pub disabled: bool,
}

#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum MessageId {
    EmailLabel,
    EmailHint,
    EmailRequired,
    EmailInvalid,
    /// Spoken once after a save. The next view model does not retain it.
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

`view` projects the model into that shape. Shells read `ViewModel`.

```rust,ignore
// Rust
#[derive(Default)]
struct Model {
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

The same ids drive every shell. A short mapping of the email field:

```swift
// Swift
TextField(text(view.email.label), text: $draft)
    .accessibilityHint(view.email.hint.map(text) ?? "")
    .disabled(view.email.disabled)
if let error = view.email.error {
    Text(text(error))
}
```

```kotlin
// Kotlin
OutlinedTextField(
    value = draft,
    onValueChange = { core.update(Event.EditEmail(it)) },
    enabled = !view.email.disabled,
    isError = view.email.error != null,
    label = { Text(text(view.email.label)) },
    supportingText = { view.email.error?.let { Text(text(it)) } },
)
```

`Event.EditEmail` is the generated value for an ordinary `Event::EditEmail(String)`.
It is how the keystrokes reach the core. The accessibility mapping is the
`enabled`, `isError`, `label`, and `supportingText` arguments.

```html
<!-- HTML -->
<label for="email">Email</label>
<input
  id="email"
  type="email"
  aria-invalid="true"
  aria-describedby="email-hint email-error"
  disabled
/>
<p id="email-hint">Use your work address</p>
<p id="email-error">Enter a valid email address</p>
```

The HTML is one rendered state: the field is invalid and disabled, so the
shell has set `aria-invalid`, `aria-describedby`, and `disabled` from the view
model. The visible strings come from `text(messageId)`, one localization table
shared with the announcements below.

The other fields map just as directly:

- `status == Loading` is a `ProgressView`, a Compose `CircularProgressIndicator`,
  or `aria-busy="true"` on the region. The shell supplies the localized
  "Loading" name.
- `details_expanded` is `DisclosureGroup(isExpanded:)`, Compose's expandable
  semantics (`stateDescription`, or an expand/collapse action), or
  `aria-expanded` on the control that toggles the section.
- `selected` is `.isSelected`, `Modifier.selectable(selected = true)`, or
  `aria-selected`.
- `progress` is `ProgressView(value:total:)`,
  `ProgressBarRangeInfo(value, 0f..max)`, or `role="progressbar"` with
  `aria-valuenow`, `aria-valuemin`, and `aria-valuemax`. Pass the numbers
  through. The platform already exposes a progress value to the screen reader.

## Announcements and focus

Some moments are gone by the next view model. "Saved" is one. A focus move
after an invalid submit is another: the core wants it to happen once, and a
later render must not drag focus back after the user has moved on. Persistent
state is the wrong place for that.

Model both as local notifications. `#[operation(notify)]` means the shell is
told and never answers, which is what
[Building capabilities](../part-2/capabilities.md#notifications-and-streams)
describes. `Command::notify_shell` is the matching constructor from
[Managed effects](../part-2/effects.md). The doc comment is copied onto the
generated `EffectHandler` method.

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
```

Register them on the effect enum with `#[effect(facet_typegen)]`, next to
`Render`:

```rust,ignore
// Rust
#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    Announce(Announce),
    MoveFocus(MoveFocus),
}
```

An invalid submit records the error in the model, asks for a render, announces
the same message id the field now shows, and moves focus to that field.
`Command::all` emits the commands in the order you list them.
`Command::notify_shell` returns a builder, so convert it with `.into()`.

```rust,ignore
// Rust
Event::Submit => {
    if let Some(error) = validate_email(&model.email) {
        model.email_error = Some(error);
        Command::all([
            render(),
            Command::notify_shell(Announce { message: error }).into(),
            Command::notify_shell(MoveFocus {
                target: FocusTarget::Email,
            })
            .into(),
        ])
    } else {
        model.submitting = true;
        model.email_error = None;
        render()
    }
}
```

The sample emits the error in the view model and as an `Announce`, so a test
can see both. The note further down is about when that would make a screen
reader speak the same sentence twice, and when to keep only one of them.

[Type generation](../part-4/typegen.md#operation-kinds-and-the-effect-handler-api)
gives each variant a method whose signature is the operation kind. A
notification returns nothing, and the generated dispatcher does not resolve
it. `Render` is the exception the generated
[`Core`](../part-4/typegen.md#the-generated-core) handles itself. The two
methods you implement look like this:

```swift
// Swift
func announce(_ operation: Announce)
func moveFocus(_ operation: MoveFocus)
```

```kotlin
// Kotlin
fun announce(operation: Announce)
fun moveFocus(operation: MoveFocus)
```

```typescript
// TypeScript
announce(operation: Announce): void
moveFocus(operation: MoveFocus): void
```

C# is the same shape on `IEffectHandler`: `void Announce(Announce operation)`
and `void MoveFocus(MoveFocus operation)`.

`Core` walks the requests from `update` in order. It publishes the new view
when it sees `Render`, then dispatches what follows, so list `render()` first.
Publishing the view model is still earlier than the platform mounting the
control. Apply focus when the target is on screen, from the value the handler
stored:

```swift
// Swift
func moveFocus(_ operation: MoveFocus) {
    requestedFocus = operation.target
}

// In the view, once `core.view` has produced the field:
.onChange(of: handler.requestedFocus) { _, target in
    accessibilityFocus = target
    keyboardFocus = target
}
```

Use `@AccessibilityFocusState` with `.accessibilityFocused(_:equals:)` for
VoiceOver, and `@FocusState` for the keyboard. They are different systems. The
core only names the target.

```kotlin
// Kotlin
LaunchedEffect(requestedFocus) {
    if (requestedFocus == FocusTarget.EMAIL) emailFocus.requestFocus()
}
```

```typescript
// TypeScript
function moveFocus(operation: MoveFocus): void {
    document.getElementById(domId(operation.target))?.focus();
}
```

`domId` is the shell's map from the generated `FocusTarget` to an element id.
Apply it from `useEffect` (or once the node is mounted), because a focus call
in the same turn as `onView` can run before React commits the new tree.

On the web, a target that is not naturally focusable needs `tabindex="-1"`.

```admonish note title="Prefer a live region when the platform says so"
If the message is already in the view model, map it to the control and let
the platform announce the change. Compose uses
`Modifier.semantics { liveRegion = LiveRegionMode.Polite }` (or `Assertive`).
A view uses `android:accessibilityLiveRegion`. HTML uses an element that stays
mounted, with `role="status"` or `aria-live="polite"`. `role="alert"`
interrupts, and suits a new error better than a quiet confirmation.

`View.announceForAccessibility` is deprecated in API 36. Implement `announce`
by writing the localized string into a live region the shell owns, including
for a message the view model does not retain.

Speaking a string from `Announce` and from a live region in the same turn
reads it twice. Moving accessibility focus onto a field whose error just
appeared often reads that error already, so keep `Announce` for a message
focus will not include, such as `MessageId::Saved`.
```

A shell implementation that follows that note:

```swift
// Swift
func announce(_ operation: Announce) {
    AccessibilityNotification.Announcement(text(operation.message)).post()
}
```

```kotlin
// Kotlin
override fun announce(operation: Announce) {
    liveMessage.value = text(operation.message)
}

Text(
    liveMessage.value,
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

Clearing the live region before writing the next message lets a repeated
announcement fire again. Leave the region in the document. Creating it on
demand is unreliable. Hide it by clipping or positioning it off-screen.
`display: none` and `visibility: hidden` remove it from the accessibility
tree, so the announcement never fires.

## User preferences

Read the setting in the shell. What you do with it depends on whether the
screen would behave differently, or only look different.

**Presentation stays in the shell.** Dynamic Type, Android font scale, and
the browser's default font size are layout. High contrast and forced-colors
are paint. Animation curves are paint in time. The shell reads
`dynamicTypeSize`, font scale, `colorSchemeContrast`, `prefers-contrast`, and
the platform's animator scale, and adjusts its own styles. The core has no
event for these, and the view model has no font size and no colour.

**Behaviour comes back as an `Event`.** Reduced Motion is the usual case. An
onboarding tour that advances itself is a different product when the user has
asked for less motion: it waits for an explicit Next. The shell reports the
setting, and `update` stores it.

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

Event::ReducedMotionChanged(enabled) => {
    model.reduced_motion = enabled;
    render()
}

// The step is on screen. With Reduced Motion, wait for `Event::Next`.
// `schedule_advance` is the timer command for this flow (see `crux_time`).
Event::StepShown if model.reduced_motion => render(),
Event::StepShown => schedule_advance(),
```

Send the current value when the shell starts, and again whenever it changes:

- Apple: `UIAccessibility.isReduceMotionEnabled`, and
  `UIAccessibility.reduceMotionStatusDidChangeNotification`. The generated
  event is `core.update(.reducedMotionChanged(enabled))`.
- Android: `Settings.Global.ANIMATOR_DURATION_SCALE` (and
  `TRANSITION_ANIMATION_SCALE`) at `0` means animations are off. There is no
  single switch with the same name as iOS. `core.update(Event.ReducedMotionChanged(scale == 0f))`.
- Web: `window.matchMedia("(prefers-reduced-motion: reduce)")` and its
  `change` listener. Send the generated event the same way the shell sends
  every other event.

The shell still shortens or removes its own transitions when the setting is
on. That part is presentation. Skipping the timer is the core's part.

## Testing

Core tests check the intent you handed the shell. Enable the testing helpers
the way [Testing](../part-1/testing.md) describes (`crux_core` with the
`testing` feature), and use the `EffectTestExt` methods the `#[effect]` macro
generates. [Testing with managed effects](../part-2/testing-effects.md) shows
the same helpers resolving requests. A notification has nothing to resolve, so
the test only inspects it.

`expect_render`, `expect_announce_with`, and `expect_only_move_focus_with` each
take the next effect. The `_only_` form also checks that the command is
finished. The names are the effect variants in snake case, and the order is
the order of the `Command::all` array above. `use super::*` brings
`EffectTestExt` into scope in a child module.

```rust,ignore
// Rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_submit_sets_the_error_and_tells_the_shell() {
        let app = SignIn;
        let mut model = Model {
            started: true,
            email: "not-an-email".into(),
            ..Model::default()
        };

        let mut cmd = app.update(Event::Submit, &mut model);
        cmd.expect_render()
            .expect_announce_with(|op| {
                assert_eq!(op.message, MessageId::EmailInvalid);
            })
            .expect_only_move_focus_with(|op| {
                assert_eq!(op.target, FocusTarget::Email);
            });

        assert_eq!(
            app.view(&model),
            ViewModel {
                status: ScreenStatus::Ready,
                email: TextFieldState {
                    label: MessageId::EmailLabel,
                    hint: Some(MessageId::EmailHint),
                    error: Some(MessageId::EmailInvalid),
                    disabled: false,
                },
                details_expanded: false,
                selected: None,
                progress: None,
            }
        );
    }
}
```

`app.view(&model)` is the assertion for semantic state: status, the error id,
disabled, expanded, selected, and progress. The effect helpers are the
assertion for announcement and focus. A Reduced Motion test is the same shape.
After `Event::ReducedMotionChanged(true)`, `Event::StepShown` returns a command
you assert with `expect_only_render()` (or `is_done()`, when the core returns
`Command::done()` and the view does not change). Asserting that no timer
effect was requested is the whole point.

That is as far as a core test can go. It never runs VoiceOver, TalkBack, or a
browser accessibility tree, so each shell needs its own check that the mapped
controls expose the intent:

- **Apple.** Walk the screen with VoiceOver. Add an XCUITest accessibility
  audit (`XCUIApplication.performAccessibilityAudit()`).
- **Android.** Walk the screen with TalkBack. In Compose UI tests, assert the
  semantics you meant to set (`assertIsEnabled`, content description, selected,
  error, progress). Enable Espresso `AccessibilityChecks` on view-based
  screens.
- **Web.** Walk the screen with a screen reader, and run axe (for example
  `axe-core` in a component test, or `@axe-core/playwright`) against the
  rendered shell.

A passing core test with a control that is still a clickable `div`, or a
Compose node with an empty semantics tree, has not made the app accessible.
The core test locks the meaning. The shell test locks the platform mapping.

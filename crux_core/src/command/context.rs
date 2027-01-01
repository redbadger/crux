use std::future::Future;
use std::pin::Pin;

use std::sync::atomic::{self, Ordering};
use std::sync::{Arc, Weak};
use std::task::{Context, Poll};

use crossbeam_channel::{SendError, Sender};
use futures::channel::{mpsc, oneshot};
use futures::task::AtomicWaker;
use futures::{FutureExt as _, Stream, StreamExt};
use thiserror::Error;

use crate::capability::Operation;
use crate::core::RuntimeContextId;
use crate::{OperationKind, Request};

use super::executor::{JoinHandle, Task, TaskCompletion};
use super::observation::SpanGuard;

/// A context for sending events and effects and spawning tasks on a [`Command`](crate::Command).
///
/// You can clone a context and use it from another task. Sending an event or
/// effect through a saved context wakes the command's host.
///
/// A command cannot finish while any of its contexts are held. Drop saved
/// contexts when you no longer need them so the command can finish.
// ANCHOR: command_context
pub struct CommandContext<Effect, Event> {
    effects: Sender<CommandEffect<Effect>>,
    events: Sender<CommandEvent<Event>>,
    tasks: Sender<Task>,
    lifetime: Arc<ContextLifetime>,
}
// ANCHOR_END: command_context

// Only live contexts own this token. Deferred shell operations clone the
// waker alone so they don't keep the command open.
struct ContextLifetime {
    host_waker: Arc<AtomicWaker>,
}

impl ContextLifetime {
    // On a multithreaded runtime, another task can use this context outside a
    // run of the command's executor. Wake the host after enqueueing each output
    // so it polls the command again and sees the queued item.
    fn wake_host(&self) {
        self.host_waker.wake();
    }
}

impl Drop for ContextLifetime {
    fn drop(&mut self) {
        // The last context disappearing can make a pending stream complete.
        self.wake_host();
    }
}

pub(super) struct ContextBuilder<Effect, Event> {
    effects: Sender<CommandEffect<Effect>>,
    events: Sender<CommandEvent<Event>>,
    tasks: Sender<Task>,
    host_waker: Arc<AtomicWaker>,
    lifetime: Weak<ContextLifetime>,
}

impl<Effect, Event> ContextBuilder<Effect, Event> {
    pub(super) const fn new(
        effects: Sender<CommandEffect<Effect>>,
        events: Sender<CommandEvent<Event>>,
        tasks: Sender<Task>,
        host_waker: Arc<AtomicWaker>,
    ) -> Self {
        Self {
            effects,
            events,
            tasks,
            host_waker,
            lifetime: Weak::new(),
        }
    }

    pub(super) fn build(&mut self) -> CommandContext<Effect, Event> {
        // Command::spawn can start new work after all previous contexts have gone.
        let lifetime = self.lifetime.upgrade().unwrap_or_else(|| {
            let lifetime = Arc::new(ContextLifetime {
                host_waker: self.host_waker.clone(),
            });
            self.lifetime = Arc::downgrade(&lifetime);
            lifetime
        });

        CommandContext {
            effects: self.effects.clone(),
            events: self.events.clone(),
            tasks: self.tasks.clone(),
            lifetime,
        }
    }

    pub(super) fn has_live_contexts(&self) -> bool {
        if self.lifetime.strong_count() != 0 {
            return true;
        }

        // The count is a relaxed load. Synchronise with the drop of the last
        // context, so that the caller sees everything the contexts queued.
        atomic::fence(Ordering::Acquire);
        false
    }
}

/// Effect payload and the ID assigned by its update's command host.
/// Command composition preserves this attribution.
pub struct CommandEffect<Effect> {
    pub(crate) effect: Effect,
    /// None until this output crosses its update's command host; distinct from ROOT.
    pub(crate) parent_context_id: Option<RuntimeContextId>,
    // Present until dispatch for requests/streams; notifications have no waiter.
    dispatch_sender: Option<oneshot::Sender<Option<SpanGuard>>>,
}

impl<Effect> CommandEffect<Effect> {
    /// Whether the waiting side is alive. Notifications always pass through.
    pub(crate) fn is_pending(&self) -> bool {
        self.dispatch_sender
            .as_ref()
            .is_none_or(|sender| !sender.is_canceled())
    }

    /// Tell the effect it was dispatched to the Shell. Called by the core when processing
    /// queued effects. The `EffectLifecycle` on the other side of the channel transitions to
    /// `EffectLifecycle::AwaitingOutput`.
    ///
    /// This is also used to deliver a `SpanGuard` when observation is enabled.
    pub(crate) fn set_dispatched(self, guard: Option<SpanGuard>) -> Option<Effect> {
        if let Some(sender) = self.dispatch_sender {
            sender.send(guard).ok()?;
        }
        Some(self.effect)
    }

    pub(crate) fn map<NewEffect>(
        self,
        map: impl FnOnce(Effect) -> NewEffect,
    ) -> CommandEffect<NewEffect> {
        CommandEffect {
            effect: map(self.effect),
            parent_context_id: self.parent_context_id,
            dispatch_sender: self.dispatch_sender,
        }
    }
}

/// Event payload and the ID of the command which caused it.
/// This holds no command context and cannot extend or cancel executable work.
#[allow(clippy::redundant_pub_crate)]
pub(crate) struct CommandEvent<Event> {
    pub(crate) event: Event,
    pub(crate) caused_by: Option<RuntimeContextId>,
}

impl<Event> CommandEvent<Event> {
    pub(crate) fn into_event(self) -> Event {
        self.event
    }
}

// derive(Clone) wants Effect and Event to be clone which is not actually necessary
impl<Effect, Event> Clone for CommandContext<Effect, Event> {
    fn clone(&self) -> Self {
        Self {
            effects: self.effects.clone(),
            events: self.events.clone(),
            tasks: self.tasks.clone(),
            lifetime: self.lifetime.clone(),
        }
    }
}

impl<Effect, Event> CommandContext<Effect, Event> {
    /// Queue an effect, then wake the command's host.
    pub(super) fn queue_effect(
        &self,
        effect: CommandEffect<Effect>,
    ) -> Result<(), SendError<CommandEffect<Effect>>> {
        self.effects.send(effect)?;
        self.lifetime.wake_host();
        Ok(())
    }

    /// Queue an event, then wake the command's host.
    pub(super) fn queue_event(
        &self,
        event: CommandEvent<Event>,
    ) -> Result<(), SendError<CommandEvent<Event>>> {
        self.events.send(event)?;
        self.lifetime.wake_host();
        Ok(())
    }

    /// Create a one-off notification to the shell. This method returns immediately.
    ///
    /// If `Op` declares an [`Operation::KIND`], it must be
    /// [`OperationKind::Notify`]. The check is a post-monomorphisation constant
    /// evaluation, so a mismatch is reported when the code is built — by
    /// `cargo build`, `cargo test` or `cargo clippy --all-targets` — and not by
    /// `cargo check`.
    #[allow(clippy::missing_panics_doc)]
    pub fn notify_shell<Op>(&self, operation: Op)
    where
        Op: Operation,
        Effect: From<Request<Op>>,
    {
        const {
            assert!(
                matches!(Op::KIND, None | Some(OperationKind::Notify)),
                "this operation does not declare OperationKind::Notify; \
                 send it with request_from_shell or stream_from_shell instead"
            );
        }

        let request = Request::resolves_never(operation);

        self.queue_effect(CommandEffect {
            effect: request.into(),
            parent_context_id: None,
            dispatch_sender: None,
        })
        .expect("Command could not send notification, effect channel disconnected");
    }

    /// Create a one-off request for an operation. Returns a future which eventually resolves
    /// with the output of the operation provided by the shell.
    /// Use [`ShellRequest::state`] to check whether the request has been dispatched.
    ///
    /// # Cancellation behaviour
    ///
    /// The core does not send the request if this future is dropped before the core
    /// returns its effects to the shell. This occurs if the command is aborted, or if
    /// the future loses a `select`. For work that does not need an answer, use
    /// [`notify_shell`](Self::notify_shell).
    ///
    /// `ShellRequest` futures may never resolve, if the corresponding [`crate::RequestHandle`]
    /// is dropped by the shell. Such cases are detected by the Command and the owning task is aborted.
    /// That is to say - any `.await` point on a `ShellRequest` is a potential abort point for the
    /// enclosing future.
    ///
    /// A `ShellRequest` doesn't keep its command alive. If the command finishes or is
    /// dropped before the first poll, the request is not sent and the future doesn't resolve.
    ///
    /// If `Op` declares an [`Operation::KIND`], it must be
    /// [`OperationKind::Request`]. The check is a post-monomorphisation constant
    /// evaluation, so a mismatch is reported when the code is built — by
    /// `cargo build`, `cargo test` or `cargo clippy --all-targets` — and not by
    /// `cargo check`.
    #[allow(clippy::missing_panics_doc)]
    // ANCHOR: request_from_shell
    pub fn request_from_shell<Op>(&self, operation: Op) -> ShellRequest<Op::Output>
    where
        Op: Operation,
        Effect: From<Request<Op>> + Send + 'static,
    {
        const {
            assert!(
                matches!(Op::KIND, None | Some(OperationKind::Request)),
                "this operation does not declare OperationKind::Request; \
                 send it with notify_shell or stream_from_shell instead"
            );
        }

        let (output_sender, output_receiver) = mpsc::unbounded();

        let request = Request::resolves_once(operation, move |output| {
            // If the channel is closed, the associated task has been cancelled
            let _ = output_sender.unbounded_send(output);
        });

        let (dispatch_sender, dispatch_receiver) = oneshot::channel();
        let send_request = {
            let effect = request.into();
            let effects = self.effects.clone();
            let host_waker = self.lifetime.host_waker.clone();
            move || {
                let sent = effects.send(CommandEffect {
                    effect,
                    parent_context_id: None,
                    dispatch_sender: Some(dispatch_sender),
                });
                // If the command has gone, the rejected effect is dropped here,
                // which aborts the request.
                if sent.is_ok() {
                    host_waker.wake();
                }
            }
        };

        ShellRequest {
            inner: EffectLifecycle::new(send_request, output_receiver, dispatch_receiver),
        }
    }
    // ANCHOR_END: request_from_shell

    /// Request a stream of outputs from the shell. The stream yields an item
    /// each time the shell provides an output for the operation.
    /// Use [`ShellStream::state`] to check whether the stream has been dispatched.
    ///
    /// # Cancellation behaviour
    ///
    /// The core does not send the request if this stream is dropped before the core
    /// returns its effects to the shell. This occurs if the command is aborted, or if
    /// the stream loses a `select`. For work that does not need an answer, use
    /// [`notify_shell`](Self::notify_shell).
    ///
    /// When the shell drops the corresponding [`crate::RequestHandle`], the stream
    /// yields any remaining buffered items and then ends.
    ///
    /// A `ShellStream` doesn't keep its command alive. If the command finishes or is
    /// dropped before the first poll, the request is not sent and the stream ends.
    ///
    /// If `Op` declares an [`Operation::KIND`], it must be
    /// [`OperationKind::Stream`]. The check is a post-monomorphisation constant
    /// evaluation, so a mismatch is reported when the code is built — by
    /// `cargo build`, `cargo test` or `cargo clippy --all-targets` — and not by
    /// `cargo check`.
    #[allow(clippy::missing_panics_doc)]
    pub fn stream_from_shell<Op>(&self, operation: Op) -> ShellStream<Op::Output>
    where
        Op: Operation,
        Effect: From<Request<Op>> + Send + 'static,
    {
        const {
            assert!(
                matches!(Op::KIND, None | Some(OperationKind::Stream)),
                "this operation does not declare OperationKind::Stream; \
                 send it with notify_shell or request_from_shell instead"
            );
        }

        let (output_sender, output_receiver) = mpsc::unbounded();

        let request = Request::resolves_many_times(operation, move |output| {
            output_sender.unbounded_send(output).map_err(|_| ())?;

            // TODO: revisit the error handling in here
            Ok(())
        });

        let (dispatch_sender, dispatch_receiver) = oneshot::channel();
        let send_request = {
            let effect = request.into();
            let effects = self.effects.clone();
            let host_waker = self.lifetime.host_waker.clone();
            move || {
                let sent = effects.send(CommandEffect {
                    effect,
                    parent_context_id: None,
                    dispatch_sender: Some(dispatch_sender),
                });
                // If the command has gone, the rejected effect is dropped here,
                // which ends the stream.
                if sent.is_ok() {
                    host_waker.wake();
                }
            }
        };

        ShellStream {
            inner: EffectLifecycle::new(send_request, output_receiver, dispatch_receiver),
        }
    }

    /// Send an event which should be handed to the update function. This is used to communicate the result
    /// (or a sequence of results) of a command back to the app so that state can be updated accordingly.
    ///
    /// Sending queues the event for `App::update` without waiting for the app
    /// to handle it.
    #[allow(clippy::missing_panics_doc)]
    pub fn send_event(&self, event: Event) {
        self.queue_event(CommandEvent {
            event,
            caused_by: None,
        })
        .expect("Command could not send event, event channel disconnected");
    }

    /// Spawn a new task within the same command. The task will execute concurrently with other tasks within the
    /// command until it either concludes, is aborted, or until the parent command is aborted.
    ///
    /// Returns a `JoinHandle` which can be used as a future to await the completion of the task. It can also
    /// be used to abort the task.
    #[allow(clippy::missing_panics_doc)]
    // ANCHOR: spawn
    pub fn spawn<F, Fut>(&self, make_future: F) -> JoinHandle
    where
        F: FnOnce(Self) -> Fut,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.try_spawn(make_future)
            .expect("Command could not spawn task, tasks channel disconnected")
    }
    // ANCHOR_END: spawn

    /// Attempt to spawn a task within the same command, returning a handle for
    /// awaiting or aborting it.
    ///
    /// The closure is called even if the command has been dropped. In that case,
    /// its returned future is dropped without being polled, before this method
    /// returns. Side effects in the closure itself are not undone.
    ///
    /// Acceptance does not guarantee execution: an aborted command can accept
    /// the task and drop it when processing cancellation.
    ///
    /// # Errors
    ///
    /// Returns [`SpawnError`] if the command no longer exists to accept the task.
    pub fn try_spawn<F, Fut>(&self, make_future: F) -> Result<JoinHandle, SpawnError>
    where
        F: FnOnce(Self) -> Fut,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let (sender, receiver) = crossbeam_channel::unbounded();

        let ctx = self.clone();
        let future = make_future(ctx);

        let task = Task {
            aborted: Arc::default(),
            abort_waker: Arc::default(),
            future: future.boxed(),
            completion: TaskCompletion {
                finished: Arc::default(),
                join_handle_wakers: receiver,
            },
        };

        let handle = JoinHandle {
            finished: task.completion.finished.clone(),
            aborted: task.aborted.clone(),
            abort_waker: task.abort_waker.clone(),
            register_waker: sender,
        };

        self.tasks.send(task).map_err(|rejected| {
            // Run the rejected future's drop cleanup before returning the error.
            drop(rejected);
            SpawnError::CommandDropped
        })?;

        // spawn can be called outside of the run loop, we need to make
        // sure the host of this command knows to poll it again
        self.lifetime.wake_host();

        Ok(handle)
    }
}

/// A task could not be spawned because its command has been dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SpawnError {
    /// The command no longer exists to accept the task.
    #[error("cannot spawn a task on a dropped command")]
    CommandDropped,
}

/// The current state of a shell request or stream.
///
/// Read it with [`ShellRequest::state`] or [`ShellStream::state`]. The first
/// poll queues the effect. Forwarding it to a parent command leaves it queued
/// until the core dispatches it. When driving a command directly, taking the
/// effect from [`Command::effects`](super::Command::effects) or
/// [`Command::into_stream`](super::Command::into_stream) counts as dispatch.
///
/// Keep the request in a mutable variable to inspect it after awaiting it.
///
/// ```
/// use crux_core::{Command, Request, command::EffectState};
/// use crux_time::{Duration, TimerId, operation::NotifyAfter};
///
/// let mut command = Command::<Request<NotifyAfter>, ()>::new(|ctx| async move {
///     let mut timer = ctx.request_from_shell(NotifyAfter {
///         id: TimerId(1),
///         duration: Duration::from_secs(1),
///     });
///     assert_eq!(timer.state(), EffectState::ReadyToSend);
///     assert!(futures::poll!(&mut timer).is_pending());
///     assert_eq!(timer.state(), EffectState::Queued);
///     (&mut timer).await;
///     assert!(timer.state().is_dispatched());
///     assert!(timer.state().is_completed());
/// });
///
/// let mut request = command.effects().next().unwrap();
/// request.resolve(request.operation.id).unwrap();
/// assert!(command.is_done());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EffectState {
    /// The request or stream has not yet been polled.
    ReadyToSend,
    /// The command has queued the effect for dispatch.
    Queued,
    /// The effect was dispatched and can still yield an output.
    AwaitingOutput,
    /// The effect ended after dispatch, possibly without a reply.
    Done,
    /// The effect ended before dispatch.
    Aborted,
}

impl EffectState {
    /// Whether the effect was handed off for delivery to the shell.
    /// This does not imply the shell has processed it.
    #[must_use]
    pub const fn is_dispatched(self) -> bool {
        matches!(self, Self::AwaitingOutput | Self::Done)
    }

    /// Whether the effect can no longer yield an output. A request that ended
    /// without a reply still returns [`Poll::Pending`] when polled.
    #[must_use]
    pub const fn is_completed(self) -> bool {
        matches!(self, Self::Done | Self::Aborted)
    }
}

enum EffectLifecycle<T: Unpin + Send> {
    ReadyToSend {
        send_request: Box<dyn FnOnce() + Send>,
        outputs: mpsc::UnboundedReceiver<T>,
        dispatch_receiver: oneshot::Receiver<Option<SpanGuard>>,
    },
    // Fields drop in declaration order. In both Queued and AwaitingOutput,
    // keep outputs first so the channel closes before the span guard
    // notifies the observer that the effect has ended.
    Queued {
        outputs: mpsc::UnboundedReceiver<T>,
        dispatch_receiver: oneshot::Receiver<Option<SpanGuard>>,
    },
    AwaitingOutput {
        outputs: mpsc::UnboundedReceiver<T>,
        guard: Option<SpanGuard>,
    },
    Done,
    Aborted,
}

impl<T: Unpin + Send> EffectLifecycle<T> {
    fn new(
        send_request: impl FnOnce() + Send + 'static,
        outputs: mpsc::UnboundedReceiver<T>,
        dispatch_receiver: oneshot::Receiver<Option<SpanGuard>>,
    ) -> Self {
        Self::ReadyToSend {
            send_request: Box::new(send_request),
            outputs,
            dispatch_receiver,
        }
    }

    /// Queue the request for dispatch.
    fn send(&mut self) {
        // Move out the sending closure without allocating a placeholder channel.
        let Self::ReadyToSend {
            send_request,
            outputs,
            dispatch_receiver,
        } = std::mem::replace(self, Self::Aborted)
        else {
            unreachable!("cannot send");
        };

        *self = Self::Queued {
            outputs,
            dispatch_receiver,
        };

        send_request();
    }

    // Dispatch alone need not wake the task. Check for an acknowledgement
    // when an output arrives or the caller asks for the state.
    fn refresh_dispatch(&mut self) {
        let Self::Queued {
            dispatch_receiver, ..
        } = self
        else {
            return;
        };

        match dispatch_receiver.try_recv() {
            Ok(None) => {}
            Ok(Some(guard)) => {
                let Self::Queued { outputs, .. } = std::mem::replace(self, Self::Aborted) else {
                    unreachable!();
                };
                *self = Self::AwaitingOutput { outputs, guard };
            }
            Err(_) => *self = Self::Aborted,
        }
    }

    fn state(&mut self) -> EffectState {
        self.refresh_dispatch();
        match self {
            Self::ReadyToSend { .. } => EffectState::ReadyToSend,
            Self::Queued { .. } => EffectState::Queued,
            Self::AwaitingOutput { .. } => EffectState::AwaitingOutput,
            Self::Done => EffectState::Done,
            Self::Aborted => EffectState::Aborted,
        }
    }
}

/// Both `ShellRequest` and `ShellStream` consume this stream of outputs.
impl<T: Unpin + Send> Stream for EffectLifecycle<T> {
    type Item = T;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        match &mut *self {
            Self::ReadyToSend { outputs, .. } => {
                // Register the waker before sending the request.
                assert!(outputs.poll_next_unpin(cx).is_pending());
                self.send();
                Poll::Pending
            }
            Self::Queued { outputs, .. } | Self::AwaitingOutput { outputs, .. } => {
                let output = std::task::ready!(outputs.poll_next_unpin(cx));
                self.refresh_dispatch();
                match &*self {
                    Self::Aborted => return Poll::Ready(None),
                    Self::Queued { .. } if output.is_none() => *self = Self::Aborted,
                    Self::AwaitingOutput { .. } if output.is_none() => *self = Self::Done,
                    _ => {}
                }
                Poll::Ready(output)
            }
            Self::Done | Self::Aborted => Poll::Ready(None),
        }
    }
}

/// A stream returned by [`CommandContext::stream_from_shell`] that yields an item
/// each time the shell provides an output for the operation.
pub struct ShellStream<T: Unpin + Send> {
    inner: EffectLifecycle<T>,
}

impl<T: Unpin + Send> ShellStream<T> {
    /// Return the current effect state without consuming an output.
    ///
    /// This takes `&mut self` because reading a dispatch acknowledgement may
    /// transition the stream from [`EffectState::Queued`] to
    /// [`EffectState::AwaitingOutput`] before the shell sends the first item.
    pub fn state(&mut self) -> EffectState {
        self.inner.state()
    }
}

impl<T: Unpin + Send> Stream for ShellStream<T> {
    type Item = T;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<T>> {
        let output = std::task::ready!(self.inner.poll_next_unpin(cx));

        if output.is_some()
            && let EffectLifecycle::AwaitingOutput {
                guard: Some(guard), ..
            } = &self.inner
        {
            guard.observer.stream_item(guard.id);
        }

        Poll::Ready(output)
    }
}

/// A future returned by [`CommandContext::request_from_shell`] that resolves
/// with the shell's output for a one-off operation.
pub struct ShellRequest<T: Unpin + Send> {
    inner: EffectLifecycle<T>,
}

impl<T: Unpin + Send> ShellRequest<T> {
    /// Return the current effect state without consuming an output.
    ///
    /// This takes `&mut self` because reading a dispatch acknowledgement may
    /// transition the request from [`EffectState::Queued`] to
    /// [`EffectState::AwaitingOutput`] before the shell replies.
    pub fn state(&mut self) -> EffectState {
        self.inner.state()
    }
}

impl<T: Unpin + Send> Future for ShellRequest<T> {
    type Output = T;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let Some(output) = std::task::ready!(self.inner.poll_next_unpin(cx)) else {
            // A request without a reply stays pending, even on repeated polls.
            return Poll::Pending;
        };
        self.inner = EffectLifecycle::Done;
        Poll::Ready(output)
    }
}

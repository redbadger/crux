use std::future::Future;
use std::pin::{Pin, pin};

use std::sync::Arc;
use std::task::{Context, Poll};

use crossbeam_channel::Sender;
use futures::channel::{mpsc, oneshot};
use futures::future::Fuse;
use futures::stream::StreamFuture;
use futures::task::AtomicWaker;
use futures::{FutureExt as _, Stream, StreamExt};
use thiserror::Error;

use crate::capability::Operation;
use crate::core::RuntimeContextId;
use crate::{OperationKind, Request};

use super::executor::{JoinHandle, Task, TaskCompletion};
use super::observation::{SpanGuard, observe_request, observe_stream};

/// Context enabling tasks to communicate with the parent Command,
/// specifically submit effects, events and spawn further tasks
// ANCHOR: command_context
pub struct CommandContext<Effect, Event> {
    pub(crate) effects: Sender<CommandEffect<Effect>>,
    pub(crate) events: Sender<CommandEvent<Event>>,
    pub(crate) tasks: Sender<Task>,
    pub(crate) rc: Arc<()>,
    pub(crate) host_waker: Arc<AtomicWaker>,
}
// ANCHOR_END: command_context

/// Effect payload and the ID assigned by its update's command host.
/// Command composition preserves this attribution.
pub struct CommandEffect<Effect> {
    pub(crate) effect: Effect,
    /// None until this output crosses its update's command host; distinct from ROOT.
    pub(crate) parent_context_id: Option<RuntimeContextId>,
    // Present until dispatch for requests/streams; notifications have no waiter.
    guard_sender: Option<oneshot::Sender<SpanGuard>>,
}

impl<Effect> CommandEffect<Effect> {
    /// Whether the waiting side is alive. Notifications always pass through.
    pub(crate) fn is_pending(&self) -> bool {
        self.guard_sender
            .as_ref()
            .is_none_or(|sender| !sender.is_canceled())
    }

    /// Transfer the guard to the wait. Failure means it ended before dispatch;
    /// the returned guard must be dropped to balance the reported span start.
    pub(crate) fn set_guard(&mut self, guard: SpanGuard) -> Result<(), SpanGuard> {
        match self.guard_sender.take() {
            Some(sender) => sender.send(guard),
            None => Err(guard),
        }
    }

    pub(crate) fn into_effect(self) -> Effect {
        self.effect
    }

    pub(crate) fn map<NewEffect>(
        self,
        map: impl FnOnce(Effect) -> NewEffect,
    ) -> CommandEffect<NewEffect> {
        CommandEffect {
            effect: map(self.effect),
            parent_context_id: self.parent_context_id,
            guard_sender: self.guard_sender,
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
            rc: self.rc.clone(),
            host_waker: self.host_waker.clone(),
        }
    }
}

impl<Effect, Event> CommandContext<Effect, Event> {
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

        self.effects
            .send(CommandEffect {
                effect: request.into(),
                parent_context_id: None,
                guard_sender: None,
            })
            .expect("Command could not send notification, effect channel disconnected");
    }

    /// Create a one-off request for an operation. Returns a future which eventually resolves
    /// with the output of the operation provided by the shell.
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
    /// If `Op` declares an [`Operation::KIND`], it must be
    /// [`OperationKind::Request`]. The check is a post-monomorphisation constant
    /// evaluation, so a mismatch is reported when the code is built — by
    /// `cargo build`, `cargo test` or `cargo clippy --all-targets` — and not by
    /// `cargo check`.
    #[allow(clippy::missing_panics_doc)]
    // ANCHOR: request_from_shell
    pub fn request_from_shell<Op>(
        &self,
        operation: Op,
    ) -> impl Future<Output = Op::Output> + Send + Unpin + use<Op, Effect, Event>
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

        let (guard_sender, guard_receiver) = oneshot::channel();
        let send_request = {
            let effect = request.into();
            let effects = self.effects.clone();
            move || {
                effects
                    .send(CommandEffect {
                        effect,
                        parent_context_id: None,
                        guard_sender: Some(guard_sender),
                    })
                    .expect("Command could not send request effect, effect channel disconnected");
            }
        };

        observe_request(
            ShellRequest::new(Box::new(send_request), output_receiver),
            guard_receiver,
        )
    }
    // ANCHOR_END: request_from_shell

    /// Create a stream request for an operation. Returns a stream producing the
    /// with the output of the operation every time it is provided by the shell.
    ///
    /// # Cancellation behaviour
    ///
    /// The core does not send the request if this stream is dropped before the core
    /// returns its effects to the shell. This occurs if the command is aborted, or if
    /// the stream loses a `select`. For work that does not need an answer, use
    /// [`notify_shell`](Self::notify_shell).
    ///
    /// `ShellStream` futures may never resolve, if the corresponding [`crate::RequestHandle`]
    /// is dropped by the shell. Such cases are detected by the Command and the owning task is aborted.
    /// That is to say - any `.await` point on a `ShellRequest` is a potential abort point for the
    /// enclosing future.
    ///
    /// If `Op` declares an [`Operation::KIND`], it must be
    /// [`OperationKind::Stream`]. The check is a post-monomorphisation constant
    /// evaluation, so a mismatch is reported when the code is built — by
    /// `cargo build`, `cargo test` or `cargo clippy --all-targets` — and not by
    /// `cargo check`.
    #[allow(clippy::missing_panics_doc)]
    pub fn stream_from_shell<Op>(
        &self,
        operation: Op,
    ) -> impl Stream<Item = Op::Output> + Send + Unpin + use<Op, Effect, Event>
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

        let (guard_sender, guard_receiver) = oneshot::channel();
        let send_request = {
            let effect = request.into();
            let effects = self.effects.clone();
            move || {
                effects
                    .send(CommandEffect {
                        effect,
                        parent_context_id: None,
                        guard_sender: Some(guard_sender),
                    })
                    .expect("Command could not send stream effect, effect channel disconnected");
            }
        };

        observe_stream(
            ShellStream::new(send_request, output_receiver),
            guard_receiver,
        )
    }

    /// Send an event which should be handed to the update function. This is used to communicate the result
    /// (or a sequence of results) of a command back to the app so that state can be updated accordingly.
    ///
    /// Sending queues the event for `App::update` without waiting for the app
    /// to handle it.
    #[allow(clippy::missing_panics_doc)]
    pub fn send_event(&self, event: Event) {
        self.events
            .send(CommandEvent {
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
        self.host_waker.wake();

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

pub enum ShellStream<T: Unpin + Send> {
    ReadyToSend(Box<dyn FnOnce() + Send>, mpsc::UnboundedReceiver<T>),
    Sent(mpsc::UnboundedReceiver<T>),
    Done,
}

impl<T: Unpin + Send> ShellStream<T> {
    fn new(
        send_request: impl FnOnce() + Send + 'static,
        output_receiver: mpsc::UnboundedReceiver<T>,
    ) -> Self {
        Self::ReadyToSend(Box::new(send_request), output_receiver)
    }

    fn send(&mut self) {
        // Move out the sending closure without allocating a placeholder channel.
        let Self::ReadyToSend(send_request, output_receiver) = std::mem::replace(self, Self::Done)
        else {
            unreachable!("cannot send");
        };

        *self = Self::Sent(output_receiver);

        send_request();
    }
}

impl<T: Unpin + Send> Stream for ShellStream<T> {
    type Item = T;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match *self {
            Self::ReadyToSend(_, ref mut output_receiver) => {
                let poll = pin!(output_receiver).poll_next(cx);
                assert!(matches!(poll, Poll::Pending)); // we have not sent the request yet

                self.send();

                Poll::Pending
            }
            Self::Sent(ref mut output_receiver) => pin!(output_receiver).poll_next(cx),
            Self::Done => Poll::Ready(None),
        }
    }
}

pub struct ShellRequest<T: Unpin + Send> {
    inner: Fuse<StreamFuture<ShellStream<T>>>,
}

impl<T: Unpin + Send + 'static> ShellRequest<T> {
    fn new(
        send_request: impl FnOnce() + Send + 'static,
        output_receiver: mpsc::UnboundedReceiver<T>,
    ) -> Self {
        let inner = ShellStream::new(send_request, output_receiver)
            .into_future()
            .fuse();

        Self { inner }
    }
}

impl<T: Unpin + Send> Future for ShellRequest<T> {
    type Output = T;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.inner.poll_unpin(cx) {
            Poll::Ready((Some(output), _rest)) => Poll::Ready(output),
            Poll::Ready((None, _rest)) => Poll::Pending,
            Poll::Pending => Poll::Pending,
        }
    }
}

use futures::StreamExt;
use serde::{Deserialize, Serialize};

use crate::{Request, capability::Operation};

use super::super::{Command, EffectState};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum Op {
    Basic,
    Abort,
}

impl Operation for Op {
    type Output = usize;
}

enum Effect {
    Op(Request<Op>),
}

impl From<Request<Op>> for Effect {
    fn from(value: Request<Op>) -> Self {
        Self::Op(value)
    }
}

#[derive(Debug, PartialEq)]
enum Event {
    OpDone(usize),
    Ping,
}

fn command_with_abandoned_wait(stream: bool) -> Command<Effect, Event> {
    use futures::{FutureExt as _, future::poll_fn};
    use std::task::Poll;

    Command::new(move |ctx| async move {
        let mut wait = if stream {
            ctx.stream_from_shell(Op::Basic)
                .into_future()
                .map(|_| ())
                .left_future()
        } else {
            ctx.request_from_shell(Op::Basic).map(|_| ()).right_future()
        };
        poll_fn(|cx| {
            assert!(wait.poll_unpin(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        drop(wait);
        ctx.notify_shell(Op::Basic);
        ctx.send_event(Event::Ping);
    })
}

#[test]
fn effects_discards_abandoned_waits_and_preserves_notifications() {
    for stream in [false, true] {
        let mut command = command_with_abandoned_wait(stream);
        let effects: Vec<_> = command.effects().collect();
        assert_eq!(effects.len(), 1);
        let Effect::Op(request) = &effects[0];
        assert_eq!(request.handle.kind(), crate::OperationKind::Notify);
        assert_eq!(command.events().collect::<Vec<_>>(), [Event::Ping]);
        assert!(command.is_done());
    }
}

#[test]
fn stream_discards_abandoned_waits_and_preserves_other_outputs() {
    use crate::command::CommandOutput;

    for stream in [false, true] {
        let outputs = futures::executor::block_on(
            command_with_abandoned_wait(stream)
                .into_stream()
                .collect::<Vec<_>>(),
        );
        assert_eq!(outputs.len(), 2);
        assert!(matches!(outputs[0], CommandOutput::Event(Event::Ping)));
        let CommandOutput::Effect(Effect::Op(request)) = &outputs[1] else {
            panic!("expected notification");
        };
        assert_eq!(request.handle.kind(), crate::OperationKind::Notify);
    }
}

#[test]
fn context_spawn_returns_a_joinable_task() {
    let mut cmd = Command::new(|ctx| async move {
        let task_join = ctx.spawn(|ctx| async move {
            ctx.request_from_shell(Op::Basic).await;
        });

        task_join.await;

        ctx.send_event(Event::Ping);
    });

    assert!(cmd.events().next().is_none());

    let effect = cmd.effects().next().unwrap();
    let Effect::Op(mut request) = effect;

    request.resolve(1).expect("should resolve");

    let event = cmd.events().next().unwrap();

    assert_eq!(event, Event::Ping);

    assert!(cmd.is_done());
}

#[test]
fn all_join_handles_get_notified() {
    let mut cmd = Command::new(|ctx| async move {
        let task_join = ctx.spawn(|ctx| async move {
            ctx.request_from_shell(Op::Basic).await;
        });

        ctx.spawn({
            let task_join = task_join.clone();

            |ctx| async move {
                task_join.await;
                ctx.send_event(Event::OpDone(1));
            }
        });

        ctx.spawn({
            |ctx| async move {
                task_join.await;
                ctx.send_event(Event::OpDone(2));
            }
        });
    });

    assert!(cmd.events().next().is_none());

    let effect = cmd.effects().next().unwrap();
    let Effect::Op(mut request) = effect;

    request.resolve(1).expect("should resolve");

    let events: Vec<_> = cmd.events().collect();

    assert_eq!(events.len(), 2);

    assert_eq!(events[0], Event::OpDone(1));
    assert_eq!(events[1], Event::OpDone(2));

    assert!(cmd.is_done());
}

#[test]
fn awaiting_multiple_copies_of_handle_works() {
    let mut cmd = Command::new(|ctx| async move {
        let task_join = ctx.spawn(|ctx| async move {
            ctx.request_from_shell(Op::Basic).await;
        });

        let join_one = task_join.clone();
        let join_two = task_join.clone();
        let join_three = task_join.clone();

        futures::join!(join_one, join_two, join_three);

        ctx.send_event(Event::Ping);
    });

    assert!(cmd.events().next().is_none());

    let effect = cmd.effects().next().unwrap();
    let Effect::Op(mut request) = effect;

    request.resolve(1).expect("should resolve");

    let event = cmd.events().next().unwrap();

    assert_eq!(event, Event::Ping);

    assert!(cmd.is_done());
}

#[test]
fn tasks_can_be_aborted_immediately() {
    let mut cmd: Command<Effect, Event> = Command::new(|ctx| async move {
        let handle = ctx.spawn(|ctx| async move {
            ctx.request_from_shell(Op::Abort).await;
        });

        handle.abort();
    });

    // Need to poll at least once
    assert!(cmd.effects().next().is_none());
    assert!(cmd.events().next().is_none());

    // so has the whole command
    assert!(cmd.is_done());
}

#[test]
fn aborting_a_stream_task_stops_output_and_wakes_its_joiner() {
    let mut cmd = Command::new(|ctx| async move {
        let stream_handle = ctx.spawn(|ctx| async move {
            let mut stream = ctx.stream_from_shell(Op::Basic);

            while stream.next().await.is_some() {
                ctx.send_event(Event::Ping);
            }
        });

        ctx.spawn({
            let stream_handle = stream_handle.clone();
            |ctx| async move {
                ctx.request_from_shell(Op::Abort).await;

                stream_handle.abort();
            }
        });

        ctx.spawn(|ctx| async move {
            stream_handle.await;

            ctx.send_event(Event::OpDone(3));
        });
    });

    assert!(cmd.events().next().is_none());

    let mut effects: Vec<_> = cmd.effects().collect();

    let Effect::Op(mut stream_request) = effects.remove(0);
    let Effect::Op(mut abort_request) = effects.remove(0);

    assert_eq!(abort_request.operation, Op::Abort);
    assert_eq!(stream_request.operation, Op::Basic);

    for i in 1..10 {
        stream_request.resolve(i).expect("to resolve");
        let event = cmd.events().next().unwrap();

        assert_eq!(event, Event::Ping);
    }

    assert!(!cmd.is_done());

    abort_request.resolve(0).expect("to resolve");

    // Cancellation itself wakes the joiner; no further stream item is needed.
    assert_eq!(cmd.events().collect::<Vec<_>>(), [Event::OpDone(3)]);
    assert!(cmd.is_done());

    // A response to an already-dispatched request cannot resume the task.
    assert!(matches!(
        stream_request.resolve(1),
        Err(crate::ResolveError::FinishedMany)
    ));
    assert!(cmd.events().next().is_none());
}

#[test]
fn commands_can_be_aborted() {
    let mut cmd: Command<Effect, Event> = Command::all([
        Command::request_from_shell(Op::Basic).then_send(Event::OpDone),
        Command::request_from_shell(Op::Basic).then_send(Event::OpDone),
    ]);

    let handle = cmd.abort_handle();

    assert!(!cmd.was_aborted());

    let mut effects: Vec<_> = cmd.effects().collect();
    assert_eq!(effects.len(), 2);

    handle.abort();

    // Command is now finished
    assert!(cmd.is_done());
    assert!(cmd.was_aborted());

    // We can still resolve requests, but nothing happens

    let Effect::Op(mut first_request) = effects.remove(0);
    let Effect::Op(mut second_request) = effects.remove(0);

    first_request.resolve(1).expect("to resolve");
    second_request.resolve(2).expect("to resolve");

    assert!(cmd.events().next().is_none());
    assert!(cmd.effects().next().is_none());
}

#[test]
fn dropping_request_cancels_its_future() {
    let mut cmd: Command<Effect, Event> = Command::new(|ctx| async move {
        ctx.request_from_shell(Op::Basic).await;
        ctx.send_event(Event::Ping);
    });

    assert!(cmd.events().next().is_none());

    let Effect::Op(request) = cmd.effects().next().unwrap();
    drop(request);

    assert!(cmd.is_done());
}

#[test]
fn aborting_a_suspended_command_wakes_its_host() {
    let child: Command<Effect, Event> = Command::new(|ctx| async move {
        ctx.request_from_shell(Op::Basic).await;
        panic!("aborted command must not resume");
    });
    let abort = child.abort_handle();
    let mut cmd = Command::all([child]);

    let request = cmd.effects().next().unwrap();
    assert!(!cmd.is_done());

    abort.abort();

    // The host must poll and drop the aborted child without a shell response.
    assert!(cmd.is_done());
    drop(request);
}

#[test]
fn aborting_a_suspended_task_wakes_its_joiner() {
    let mut abort = None;
    let mut cmd: Command<Effect, Event> = Command::new(|ctx| {
        let handle = ctx.spawn(|ctx| async move {
            ctx.request_from_shell(Op::Basic).await;
            panic!("aborted task must not resume");
        });
        abort = Some(handle.clone());
        async move {
            handle.await;
            ctx.send_event(Event::Ping);
        }
    });

    let request = cmd.effects().next().unwrap();
    assert!(!cmd.is_done());

    let handle = abort.unwrap();
    handle.abort();

    // Running the command again must cancel the task and resume its joiner.
    assert_eq!(cmd.events().next(), Some(Event::Ping));
    assert!(handle.is_finished());
    assert!(cmd.is_done());
    drop(request);
}

#[test]
fn try_spawn_on_dropped_command_drops_the_future_without_polling() {
    let mut command: Command<(), ()> = Command::done();
    let context = command.context_builder.build();
    drop(command);

    let (sender, mut receiver) = futures::channel::oneshot::channel::<()>();
    let result = context.try_spawn(move |_| async move {
        let _sender = sender;
        panic!("a rejected task must never be polled");
    });

    assert!(result.is_err());
    assert!(
        receiver.try_recv().is_err(),
        "the rejected future must be dropped"
    );
}

#[test]
fn try_spawn_returns_a_joinable_task() {
    let mut command: Command<(), usize> = Command::new(|ctx| async move {
        let child = ctx
            .try_spawn(|ctx| async move {
                ctx.send_event(1);
            })
            .expect("command is alive");
        child.await;
        ctx.send_event(2);
    });

    assert_eq!(command.events().collect::<Vec<_>>(), [1, 2]);
    assert!(command.is_done());
}

/// A task in command `waiter` awaits a task in command `owner`. The abort of
/// `owner` cancels that task, so the waiter must resume.
#[test]
fn aborting_the_owner_wakes_a_join_handle_in_another_command() {
    let mut owner: Command<Effect, Event> = Command::done();
    let handle = owner.context_builder.build().spawn(|ctx| async move {
        ctx.request_from_shell(Op::Basic).await;
    });
    let request = owner.effects().next().expect("the task requests Op");

    let mut waiter: Command<Effect, Event> = Command::new({
        let handle = handle.clone();
        |ctx| async move {
            handle.await;
            ctx.send_event(Event::Ping);
        }
    });
    // The waiter polls the join handle, which registers its waker.
    assert_eq!(waiter.events().next(), None);

    owner.abort_handle().abort();
    assert!(owner.is_done());

    assert_eq!(
        waiter.events().next(),
        Some(Event::Ping),
        "the waiter did not resume"
    );
    assert!(handle.is_finished(), "the cancelled task is not finished");
    assert!(waiter.is_done());
    drop(request);
}

/// `try_spawn` accepts a task after the abort of the command and before the
/// command runs again. The command drops that task, so a waiter on its join
/// handle must resume.
#[test]
fn try_spawn_after_abort_wakes_a_join_handle_in_another_command() {
    let mut owner: Command<Effect, Event> = Command::new(|ctx| async move {
        ctx.request_from_shell(Op::Basic).await;
    });
    let request = owner.effects().next().expect("the task requests Op");
    let context = owner.context_builder.build();

    owner.abort_handle().abort();
    let handle = context
        .try_spawn(|_| async move {})
        .expect("the aborted command still accepts the task");
    drop(context);

    let mut waiter: Command<Effect, Event> = Command::new({
        let handle = handle.clone();
        |ctx| async move {
            handle.await;
            ctx.send_event(Event::Ping);
        }
    });
    // The waiter polls the join handle, which registers its waker.
    assert_eq!(waiter.events().next(), None);

    assert!(owner.is_done());

    assert_eq!(
        waiter.events().next(),
        Some(Event::Ping),
        "the waiter did not resume"
    );
    assert!(handle.is_finished(), "the dropped task is not finished");
    assert!(waiter.is_done());
    drop(request);
}

#[test]
fn dropping_owner_wakes_all_joiners_after_future_cleanup() {
    use futures::FutureExt;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    use std::task::{Context, Wake, Waker};

    struct Cleanup(Arc<AtomicBool>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    struct Waiter {
        cleaned: Arc<AtomicBool>,
        wakes: AtomicUsize,
    }
    impl Wake for Waiter {
        fn wake(self: Arc<Self>) {
            assert!(
                self.cleaned.load(Ordering::Acquire),
                "future must be dropped before waking joiners"
            );
            self.wakes.fetch_add(1, Ordering::Relaxed);
        }
    }

    for poll_task in [false, true] {
        let cleaned = Arc::new(AtomicBool::new(false));
        let cleanup = Cleanup(cleaned.clone());
        let mut owner: Command<Effect, Event> = Command::done();
        let mut first = owner.context_builder.build().spawn(move |ctx| async move {
            let _cleanup = cleanup;
            ctx.request_from_shell(Op::Basic).await;
        });
        let request = poll_task.then(|| owner.effects().next().expect("task requests Op"));
        let mut second = first.clone();
        let waiter = Arc::new(Waiter {
            cleaned,
            wakes: AtomicUsize::new(0),
        });
        let waker = Waker::from(waiter.clone());
        let mut cx = Context::from_waker(&waker);
        assert!(first.poll_unpin(&mut cx).is_pending());
        assert!(second.poll_unpin(&mut cx).is_pending());

        drop(owner);

        assert_eq!(waiter.wakes.load(Ordering::Relaxed), 2);
        assert!(first.is_finished());
        assert!(first.poll_unpin(&mut cx).is_ready());
        assert!(second.poll_unpin(&mut cx).is_ready());
        drop(request);
    }
}

fn command_checking_dispatch() -> (
    Command<Effect, Event>,
    futures::channel::oneshot::Sender<()>,
) {
    use futures::{FutureExt as _, channel::oneshot, future::poll_fn};
    use std::task::Poll;

    let (resume, gate) = oneshot::channel();
    let command = Command::<Effect, Event>::new(move |ctx| async move {
        let mut request = ctx.request_from_shell(Op::Basic);
        let mut stream = ctx.stream_from_shell(Op::Basic);
        assert_eq!(request.state(), EffectState::ReadyToSend);
        assert_eq!(stream.state(), EffectState::ReadyToSend);
        poll_fn(|cx| {
            assert!(request.poll_unpin(cx).is_pending());
            assert!(stream.poll_next_unpin(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        assert_eq!(request.state(), EffectState::Queued);
        assert_eq!(stream.state(), EffectState::Queued);
        gate.await.unwrap();
        assert_eq!(request.state(), EffectState::AwaitingOutput);
        assert_eq!(stream.state(), EffectState::AwaitingOutput);
        ctx.send_event(Event::Ping);
    });

    (command, resume)
}

#[test]
fn effects_marks_dispatch_before_the_shell_replies() {
    let (mut command, resume) = command_checking_dispatch();
    let effects: Vec<_> = command.effects().collect();
    assert_eq!(effects.len(), 2);
    resume.send(()).unwrap();
    assert_eq!(command.events().next(), Some(Event::Ping));
    drop(effects);
}

#[test]
fn into_stream_marks_dispatch_before_the_shell_replies() {
    use crate::command::CommandOutput;

    let (command, resume) = command_checking_dispatch();
    futures::executor::block_on(async {
        let mut outputs = command.into_stream();
        let first = outputs.next().await.unwrap();
        let second = outputs.next().await.unwrap();
        assert!(matches!(first, CommandOutput::Effect(_)));
        assert!(matches!(second, CommandOutput::Effect(_)));
        resume.send(()).unwrap();
        assert!(matches!(
            outputs.next().await,
            Some(CommandOutput::Event(Event::Ping))
        ));
    });
}

#[test]
fn discarding_a_queued_stream_aborts_it_before_dispatch() {
    let mut command = Command::<Effect, Event>::new(|ctx| async move {
        let mut stream = ctx.stream_from_shell(Op::Basic);
        assert_eq!(stream.next().await, None);
        assert_eq!(stream.state(), EffectState::Aborted);
        assert!(stream.state().is_completed());
        assert!(!stream.state().is_dispatched());
        assert_eq!(stream.next().await, None);
        ctx.send_event(Event::Ping);
    });

    drop(command.effects_with_context().next().unwrap());
    assert_eq!(command.events().next(), Some(Event::Ping));
}

#[test]
fn a_resolved_request_remembers_dispatch_after_completion() {
    let mut command = Command::<Effect, Event>::new(|ctx| async move {
        let mut request = ctx.request_from_shell(Op::Basic);
        assert!(!request.state().is_completed());
        let value = (&mut request).await;
        assert_eq!(request.state(), EffectState::Done);
        assert!(request.state().is_completed());
        assert!(request.state().is_dispatched());
        ctx.send_event(Event::OpDone(value));
    });

    let Effect::Op(mut request) = command.effects().next().unwrap();
    request.resolve(42).unwrap();
    assert_eq!(command.events().next(), Some(Event::OpDone(42)));
}

#[test]
fn discarding_a_queued_request_aborts_it_without_producing_a_reply() {
    use futures::{FutureExt as _, future::poll_fn};
    use std::task::Poll;

    let mut command = Command::<Effect, Event>::new(|ctx| async move {
        let mut request = ctx.request_from_shell(Op::Basic);
        poll_fn(|cx| {
            assert!(request.poll_unpin(cx).is_pending());
            if request.state() == EffectState::Queued {
                return Poll::Pending;
            }
            assert_eq!(request.state(), EffectState::Aborted);
            assert!(request.state().is_completed());
            assert!(!request.state().is_dispatched());
            assert!(request.poll_unpin(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        ctx.send_event(Event::Ping);
    });

    drop(command.effects_with_context().next().unwrap());
    assert_eq!(command.events().next(), Some(Event::Ping));
}

#[test]
fn an_ended_stream_remembers_dispatch_after_completion() {
    let mut command = Command::<Effect, Event>::new(|ctx| async move {
        let mut stream = ctx.stream_from_shell(Op::Basic);
        assert_eq!(stream.next().await, Some(42));
        assert_eq!(stream.state(), EffectState::AwaitingOutput);
        assert!(!stream.state().is_completed());
        assert_eq!(stream.next().await, None);
        assert_eq!(stream.state(), EffectState::Done);
        assert!(stream.state().is_completed());
        assert!(stream.state().is_dispatched());
        assert_eq!(stream.next().await, None);
        ctx.send_event(Event::Ping);
    });

    let Effect::Op(mut request) = command.effects().next().unwrap();
    request.resolve(42).unwrap();
    drop(request);
    assert_eq!(command.events().next(), Some(Event::Ping));
}

#[test]
fn forwarding_to_a_parent_keeps_the_child_request_queued_until_dispatch() {
    use futures::{FutureExt as _, channel::oneshot, future::poll_fn};
    use std::task::Poll;

    let (resume, forwarded) = oneshot::channel();
    let (resume_after_dispatch, dispatched) = oneshot::channel();
    let child = Command::<Effect, Event>::new(move |ctx| async move {
        let mut request = ctx.request_from_shell(Op::Basic);
        poll_fn(|cx| {
            assert!(request.poll_unpin(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        forwarded.await.unwrap();
        assert_eq!(request.state(), EffectState::Queued);
        dispatched.await.unwrap();
        assert_eq!(request.state(), EffectState::AwaitingOutput);
        ctx.send_event(Event::Ping);
    });

    let mut parent = Command::all([child]);
    // Run the parent to settle the child without draining the parent's effects.
    assert!(parent.events().next().is_none());
    resume.send(()).unwrap();
    let effect = parent.effects().next().unwrap();
    resume_after_dispatch.send(()).unwrap();
    assert_eq!(parent.events().next(), Some(Event::Ping));
    drop(effect);
}

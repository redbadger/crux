use std::{
    future::{self, Future},
    hint::black_box,
    pin::Pin,
    sync::mpsc::{self, TryRecvError},
    task::{Poll, Waker},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{Command, Request, capability::Operation, command::CommandContext};

struct ImmediateWake {
    wake_count: usize,
}

impl Future for ImmediateWake {
    type Output = usize;

    fn poll(mut self: Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> Poll<Self::Output> {
        if self.wake_count < 1 {
            Poll::Ready(self.wake_count)
        } else {
            self.wake_count -= 1;

            cx.waker().wake_by_ref();

            Poll::Pending
        }
    }
}

#[derive(PartialEq, Debug)]
enum Event {
    Count(usize),
}

#[derive(PartialEq, Clone, Serialize, Deserialize)]
struct Op;

impl Operation for Op {
    type Output = usize;
}

enum Effect {
    Effect(Request<Op>),
}

impl From<Request<Op>> for Effect {
    fn from(value: Request<Op>) -> Self {
        Self::Effect(value)
    }
}

#[test]
fn tasks_with_no_more_wakers_are_evicted() {
    let mut cmd = Command::request_from_shell(Op).then_send(Event::Count);

    let effect = cmd.effects().next().expect("should see effect");

    let Effect::Effect(request) = effect;

    assert!(!cmd.is_done());

    drop(request);

    assert!(cmd.is_done());
}

#[test]
fn tasks_which_wake_themselves_and_drop_wakers_are_not_evicted() {
    let mut cmd = Command::<Effect, Event>::new(|ctx| async move {
        let count = ImmediateWake { wake_count: 2 }.await;
        ctx.send_event(Event::Count(count));
    });

    assert_eq!(cmd.events().next(), Some(Event::Count(0)));

    assert!(cmd.is_done());
}

/// Hands its waker to another thread on every poll, until the time budget is spent.
struct WakeElsewhere {
    wakers: mpsc::Sender<Waker>,
    finish_at: Instant,
}

impl Future for WakeElsewhere {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> Poll<Self::Output> {
        if Instant::now() >= self.finish_at {
            return Poll::Ready(());
        }

        self.wakers
            .send(cx.waker().clone())
            .expect("the waking thread should be running");

        Poll::Pending
    }
}

/// Runs one task that another thread wakes repeatedly until `finish_at`. The task sends
/// an event when it completes, so the result is `None` if the executor evicted it.
fn run_task_woken_elsewhere(finish_at: Instant) -> Option<Event> {
    const MAX_DELAY: u32 = 64;
    const STALLED: Duration = Duration::from_secs(30);

    thread::scope(|scope| {
        let (wakers, received) = mpsc::channel::<Waker>();

        // The thread stops when the task drops its `Sender`.
        scope.spawn(move || {
            let mut delays = (0..MAX_DELAY).cycle();
            loop {
                match received.try_recv() {
                    Ok(waker) => {
                        for step in 0..delays.next().unwrap_or_default() {
                            black_box(step);
                        }
                        waker.wake();
                    }
                    Err(TryRecvError::Empty) => thread::yield_now(),
                    Err(TryRecvError::Disconnected) => break,
                }
            }
        });

        let mut cmd = Command::<Effect, Event>::new(|ctx| async move {
            WakeElsewhere { wakers, finish_at }.await;
            ctx.send_event(Event::Count(1));
        });

        loop {
            let event = cmd.events().next();
            if event.is_some() || cmd.is_done() {
                return event;
            }
            assert!(
                finish_at.elapsed() < STALLED,
                "the task wasn't polled again after a wake"
            );
            thread::yield_now();
        }
    })
}

// A wake on another thread can land while the executor decides if a task is abandoned.
// That window is a few nanoseconds long, so the test varies the delay before each wake
// and runs several tasks in parallel. If no wake lands in the window, the test passes.
// With separate reads of the flag and the reference count in `run_task`, the test fails
// in about 9 runs out of 10 on a 14-core Mac.
#[test]
fn tasks_woken_from_another_thread_are_not_evicted() {
    const TASKS: usize = 4;
    const BUDGET: Duration = Duration::from_secs(1);

    let finish_at = Instant::now() + BUDGET;

    let events = thread::scope(|scope| {
        [(); TASKS]
            .map(|()| scope.spawn(move || run_task_woken_elsewhere(finish_at)))
            .map(|task| task.join().expect("the task should not stall"))
    });

    assert!(
        events.iter().all(|event| *event == Some(Event::Count(1))),
        "the executor evicted a live task: {events:?}"
    );
}

#[test]
fn is_not_done_until_all_contexts_are_dropped() {
    let mut ctx = None;
    let mut cmd = Command::new(|cmd_ctx: CommandContext<(), ()>| {
        ctx = Some(cmd_ctx);
        future::ready(())
    });

    assert!(!cmd.is_done());

    drop(ctx);

    assert!(cmd.is_done());
}

#[test]
fn spawning_after_completion_tracks_all_saved_contexts() {
    let mut command = Command::<(), ()>::done();
    assert!(command.is_done());

    let mut saved = Vec::new();
    for _ in 0..2 {
        command.spawn(|ctx| {
            saved.push(ctx);
            future::ready(())
        });
    }

    assert!(!command.is_done());
    drop(saved.pop().unwrap());
    assert!(!command.is_done(), "the earlier context is still live");
    drop(saved);
    assert!(command.is_done());
}

#[test]
fn into_stream_yields_effects_then_events_and_terminates() {
    use crate::command::CommandOutput;
    use futures::StreamExt as _;

    let command = Command::<Effect, Event>::new(|ctx| async move {
        let count = ctx.request_from_shell(Op).await;
        ctx.send_event(Event::Count(count));
    });
    futures::executor::block_on(async move {
        let mut stream = command.into_stream();
        let Some(CommandOutput::Effect(Effect::Effect(mut request))) = stream.next().await else {
            panic!("expected request");
        };
        request.resolve(42).unwrap();
        assert!(matches!(
            stream.next().await,
            Some(CommandOutput::Event(Event::Count(42)))
        ));
        assert!(stream.next().await.is_none());
    });
}

mod pending_stream {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        task::{Context, Wake, Waker},
    };

    use futures::{FutureExt as _, StreamExt as _};

    use super::{Command, CommandContext, Effect, Event, Op};
    use crate::{
        OperationKind,
        command::{CommandOutput, EffectState},
    };

    struct WakeFlag(AtomicBool);

    impl Wake for WakeFlag {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    // The main task finishes on the first poll. Only the saved context keeps
    // the command open, so no other task can wake the stream for us.
    fn park_command() -> (
        CommandContext<Effect, Event>,
        impl FnOnce() -> Option<CommandOutput<Effect, Event>>,
    ) {
        let mut saved = None;
        let command = Command::new(|ctx| {
            saved = Some(ctx);
            std::future::ready(())
        });
        let mut stream = command.into_stream();
        let flag = Arc::new(WakeFlag(AtomicBool::new(false)));
        let waker = Waker::from(flag.clone());
        assert!(
            stream
                .poll_next_unpin(&mut Context::from_waker(&waker))
                .is_pending()
        );
        flag.0.store(false, Ordering::Relaxed);

        (saved.unwrap(), move || {
            // Polling unconditionally would deliver queued items even without a wake.
            assert!(
                flag.0.load(Ordering::Relaxed),
                "pending command stream was not woken"
            );
            stream
                .next()
                .now_or_never()
                .expect("stream should be ready after wake")
        })
    }

    #[test]
    fn spawning_a_task_wakes_the_stream() {
        let (ctx, next) = park_command();
        let _handle = ctx.spawn(|ctx| async move {
            ctx.send_event(Event::Count(42));
        });
        assert!(matches!(
            next(),
            Some(CommandOutput::Event(Event::Count(42)))
        ));
    }

    #[test]
    fn sending_an_event_wakes_the_stream() {
        let (ctx, next) = park_command();
        ctx.send_event(Event::Count(42));
        assert!(matches!(
            next(),
            Some(CommandOutput::Event(Event::Count(42)))
        ));
    }

    #[test]
    fn notifying_the_shell_wakes_the_stream() {
        let (ctx, next) = park_command();
        ctx.notify_shell(Op);
        let Some(CommandOutput::Effect(Effect::Effect(request))) = next() else {
            panic!("expected notification");
        };
        assert_eq!(request.handle.kind(), OperationKind::Notify);
    }

    #[test]
    fn polling_a_request_wakes_the_stream() {
        let (ctx, next) = park_command();
        let mut wait = ctx.request_from_shell(Op);
        assert!((&mut wait).now_or_never().is_none());
        let Some(CommandOutput::Effect(Effect::Effect(request))) = next() else {
            panic!("expected request");
        };
        assert_eq!(request.handle.kind(), OperationKind::Request);
    }

    #[test]
    fn polling_a_subscription_wakes_the_stream() {
        let (ctx, next) = park_command();
        let mut subscription = ctx.stream_from_shell(Op);
        assert!(subscription.next().now_or_never().is_none());
        let Some(CommandOutput::Effect(Effect::Effect(request))) = next() else {
            panic!("expected subscription");
        };
        assert_eq!(request.handle.kind(), OperationKind::Stream);
    }

    #[test]
    fn dropping_the_last_saved_context_wakes_the_stream_to_finish() {
        let (ctx, next) = park_command();
        drop(ctx);
        assert!(next().is_none());
    }

    #[test]
    fn concurrent_context_drops_wake_the_stream_to_finish() {
        let (ctx, next) = park_command();
        let other = ctx.clone();
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                barrier.wait();
                drop(other);
            });
            barrier.wait();
            drop(ctx);
        });
        assert!(next().is_none());
    }

    #[test]
    fn unpolled_shell_operations_do_not_keep_the_command_alive() {
        let (ctx, next) = park_command();
        let request = ctx.request_from_shell(Op);
        let subscription = ctx.stream_from_shell(Op);
        drop(ctx);
        assert!(next().is_none());
        drop((request, subscription));
    }

    #[test]
    #[ignore = "a forwarded output doesn't wake the stream, see #441"]
    fn forwarding_a_command_wakes_the_stream() {
        let (ctx, next) = park_command();
        let mut child = Box::pin(Command::event(Event::Count(42)).into_future(ctx.clone()));
        assert!((&mut child).now_or_never().is_some());
        // `ctx` is still live, so the wake is not from the drop of the last context.
        assert!(matches!(
            next(),
            Some(CommandOutput::Event(Event::Count(42)))
        ));
        drop(ctx);
    }

    #[test]
    #[ignore = "the request panics if its command has finished, see #773"]
    fn a_request_polled_after_the_command_finished_stays_pending() {
        let (ctx, next) = park_command();
        let mut request = ctx.request_from_shell(Op);
        drop(ctx);
        assert!(next().is_none());

        assert!((&mut request).now_or_never().is_none());
        assert_eq!(request.state(), EffectState::Aborted);
        assert!((&mut request).now_or_never().is_none());
    }

    #[test]
    #[ignore = "the subscription panics if its command has finished, see #773"]
    fn a_subscription_polled_after_the_command_finished_ends() {
        let (ctx, next) = park_command();
        let mut subscription = ctx.stream_from_shell(Op);
        drop(ctx);
        assert!(next().is_none());

        assert!(futures::executor::block_on(subscription.next()).is_none());
        assert_eq!(subscription.state(), EffectState::Aborted);
    }

    // The task is lost only if it is spawned after the command runs its tasks
    // and before the command checks for completion, so we try many times.
    #[test]
    #[ignore = "a task spawned during the completion check can be lost, see #773"]
    fn a_task_spawned_during_the_completion_check_runs() {
        const ATTEMPTS: usize = 20_000;

        let (contexts, received) = std::sync::mpsc::channel::<CommandContext<Effect, Event>>();
        let (results, ran) = std::sync::mpsc::channel();
        let spawner = std::thread::spawn(move || {
            for ctx in received {
                let has_run = Arc::new(AtomicBool::new(false));
                let flag = has_run.clone();
                // The future doesn't hold a context, so only the queued task
                // shows that the command has work to do.
                ctx.spawn(|_| async move { flag.store(true, Ordering::Release) });
                drop(ctx);
                results.send(has_run).unwrap();
            }
        });

        let lost = (0..ATTEMPTS)
            .filter(|_| {
                let mut command = Command::done();
                contexts.send(command.context_builder.build()).unwrap();
                while !command.is_done() {
                    std::hint::spin_loop();
                }
                !ran.recv().unwrap().load(Ordering::Acquire)
            })
            .count();

        drop(contexts);
        spawner.join().unwrap();
        assert_eq!(lost, 0, "tasks were lost in {ATTEMPTS} attempts");
    }
}

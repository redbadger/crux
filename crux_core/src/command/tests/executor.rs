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
#[ignore = "the executor can evict a live task, see #577"]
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

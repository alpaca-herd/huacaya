//! Control polls explicitly. No sleeps or scheduling guesses decide whether a
//! call is running, queued, still waiting to enter, or already cancelled.
use std::{
    cell::RefCell,
    num::NonZeroUsize,
    rc::Rc,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, ThreadId},
    time::Duration,
};

use compio::{runtime::Runtime, time::timeout};
use futures::{FutureExt, channel::oneshot, executor::block_on, poll};
use rig::tool::{Tool, ToolContext, ToolErrorKind, ToolExecutionError};
use rig_compio_tools::Limits;
#[cfg(feature = "rig-047")]
use rig_compio_tools::v047::{LocalTool, ToolProxy};
#[cfg(not(feature = "rig-047"))]
use rig_compio_tools::v048::{LocalTool, ToolProxy};
#[cfg(feature = "rig-047")]
use rig_core_047 as rig;
#[cfg(not(feature = "rig-047"))]
use rig_core_048 as rig;

type Gate = (usize, oneshot::Sender<()>);
type Answer = Result<usize, ToolExecutionError>;

struct Gated {
    owner: ThreadId,
    started: async_channel::Sender<Gate>,
    completed: Rc<RefCell<Vec<usize>>>,
}

impl Drop for Gated {
    fn drop(&mut self) {
        assert_eq!(self.owner, thread::current().id());
    }
}

impl LocalTool for Gated {
    const NAME: &'static str = "gated";
    type Args = usize;
    type Output = usize;

    fn description(&self) -> String {
        "Wait for the test to release this call".into()
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({"type":"integer"})
    }

    async fn call(&self, _: &mut ToolContext, id: usize) -> Answer {
        assert_eq!(self.owner, thread::current().id());
        let (release, gate) = oneshot::channel();
        self.started.try_send((id, release)).unwrap();
        gate.await
            .map_err(|_| ToolExecutionError::cancelled("gate lost"))?;
        assert_eq!(self.owner, thread::current().id());
        self.completed.borrow_mut().push(id);
        Ok(id)
    }
}

struct Host {
    proxy: ToolProxy<Gated>,
    started: async_channel::Receiver<Gate>,
    completed: Rc<RefCell<Vec<usize>>>,
}

impl Host {
    fn new(active: usize) -> Self {
        let (tx, started) = async_channel::unbounded();
        let completed = Rc::default();
        let proxy = ToolProxy::with_limits(
            Gated {
                owner: thread::current().id(),
                started: tx,
                completed: Rc::clone(&completed),
            },
            Limits {
                max_in_flight: NonZeroUsize::new(active).unwrap(),
                queue_capacity: NonZeroUsize::MIN,
            },
        )
        .unwrap();
        Self {
            proxy,
            started,
            completed,
        }
    }

    async fn gate(&self, expected: usize) -> oneshot::Sender<()> {
        let (id, tx) = self.started.recv().await.unwrap();
        assert_eq!(id, expected);
        tx
    }
}

fn call(proxy: &ToolProxy<Gated>, id: usize) -> impl Future<Output = Answer> + Send + 'static {
    let caller = proxy.clone();
    async move { caller.call(&mut ToolContext::new(), id).await }
}

fn closed(result: Answer) {
    let error = result.unwrap_err();
    assert_eq!(error.kind(), ToolErrorKind::Cancelled);
    assert_eq!(error.code(), Some("local_tool_closed"));
}

fn check(f: impl Future<Output = ()>) {
    Runtime::new().unwrap().block_on(async {
        timeout(Duration::from_secs(6), f)
            .await
            .expect("worker stuck");
    });
}

#[test]
fn dropping_running_queued_and_waiting_calls_leaves_no_effects() {
    check(async {
        let host = Host::new(1);
        let mut running = Box::pin(call(&host.proxy, 0));
        assert!(poll!(&mut running).is_pending());
        let mut first = host.gate(0).await;
        let mut queued = Box::pin(call(&host.proxy, 1));
        let mut waiting = Box::pin(call(&host.proxy, 2));
        assert!(poll!(&mut queued).is_pending());
        assert!(poll!(&mut waiting).is_pending());
        drop(waiting);
        drop(queued);
        drop(running);
        first.cancellation().await;
        let mut next = Box::pin(call(&host.proxy, 3));
        assert!(poll!(&mut next).is_pending());
        host.gate(3).await.send(()).unwrap();
        assert_eq!(next.await.unwrap(), 3);
        assert_eq!(*host.completed.borrow(), [3]);
    });
}

#[test]
fn close_drains_admitted_calls_and_rejects_a_sender_waiting_for_space() {
    check(async {
        let host = Host::new(1);
        let mut running = Box::pin(call(&host.proxy, 1));
        assert!(poll!(&mut running).is_pending());
        let first = host.gate(1).await;
        let mut queued = Box::pin(call(&host.proxy, 2));
        let mut waiting = Box::pin(call(&host.proxy, 3));
        assert!(poll!(&mut queued).is_pending());
        assert!(poll!(&mut waiting).is_pending());
        host.proxy.clone().close();
        assert!(host.proxy.is_closed());
        closed(waiting.await);
        closed(call(&host.proxy, 4).await);
        assert!(host.started.is_empty());
        first.send(()).unwrap();
        assert_eq!(running.await.unwrap(), 1);
        host.gate(2).await.send(()).unwrap();
        assert_eq!(queued.await.unwrap(), 2);
        assert!(host.started.recv().await.is_err());
        assert_eq!(*host.completed.borrow(), [1, 2]);
        assert_eq!(Rc::strong_count(&host.completed), 1);
    });
}

#[test]
fn two_slots_complete_out_of_order_without_mixing_replies() {
    check(async {
        let host = Host::new(2);
        let mut first = Box::pin(call(&host.proxy, 1));
        let mut second = Box::pin(call(&host.proxy, 2));
        let mut third = Box::pin(call(&host.proxy, 3));
        assert!(poll!(&mut first).is_pending());
        let a = host.gate(1).await;
        assert!(poll!(&mut second).is_pending());
        let b = host.gate(2).await;
        assert!(poll!(&mut third).is_pending());
        b.send(()).unwrap();
        assert_eq!(second.await.unwrap(), 2);
        host.gate(3).await.send(()).unwrap();
        assert_eq!(third.await.unwrap(), 3);
        assert!(poll!(&mut first).is_pending());
        a.send(()).unwrap();
        assert_eq!(first.await.unwrap(), 1);
        assert_eq!(*host.completed.borrow(), [2, 3, 1]);
    });
}

#[test]
fn a_polled_call_and_the_last_proxy_can_move_off_thread() {
    check(async {
        let host = Host::new(1);
        let mut pending = Box::pin(call(&host.proxy, 10));
        assert!(poll!(&mut pending).is_pending());
        let release = host.gate(10).await;
        let (done, observed) = oneshot::channel();
        let worker = thread::spawn(move || {
            assert!(Runtime::try_current().is_none());
            let id = block_on(pending).unwrap();
            drop(host.proxy);
            done.send(id).unwrap();
        });
        release.send(()).unwrap();
        assert_eq!(observed.await.unwrap(), 10);
        assert!(host.started.recv().await.is_err());
        worker.join().unwrap();
        assert_eq!(Rc::strong_count(&host.completed), 1);
        assert_eq!(*host.completed.borrow(), [10]);
    });
}

#[derive(Default)]
struct Signal(std::sync::atomic::AtomicBool);
impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[test]
fn runtime_drop_wakes_calls_even_if_owner_never_polls_the_queue() {
    use std::sync::atomic::Ordering::SeqCst;
    let owner = Runtime::new().unwrap();
    let host = owner.block_on(async { Host::new(1) });
    let signal = Arc::new(Signal::default());
    let waker = Waker::from(signal.clone());
    let mut cx = Context::from_waker(&waker);
    let mut queued = Box::pin(call(&host.proxy, 1));
    let mut blocked = Box::pin(call(&host.proxy, 2));
    assert!(matches!(queued.as_mut().poll(&mut cx), Poll::Pending));
    block_on(async { assert!(poll!(&mut blocked).is_pending()) });
    signal.0.store(false, SeqCst);
    drop(owner);
    assert!(signal.0.load(SeqCst));
    assert!(host.proxy.is_closed());
    closed(queued.now_or_never().unwrap());
    closed(blocked.now_or_never().unwrap());
    assert_eq!(Rc::strong_count(&host.completed), 1);
}

#[test]
fn owner_shutdown_drops_running_work_and_its_queue() {
    let owner = Runtime::new().unwrap();
    let host = owner.block_on(async { Host::new(1) });
    let mut running = Box::pin(call(&host.proxy, 1));
    let mut queued = Box::pin(call(&host.proxy, 2));
    let release = owner.block_on(async {
        assert!(poll!(&mut running).is_pending());
        let gate = timeout(Duration::from_secs(3), host.gate(1)).await.unwrap();
        assert!(poll!(&mut queued).is_pending());
        gate
    });
    drop(owner);
    assert!(release.is_canceled());
    closed(running.now_or_never().unwrap());
    closed(queued.now_or_never().unwrap());
    closed(call(&host.proxy, 3).now_or_never().unwrap());
    assert!(host.completed.borrow().is_empty());
    assert_eq!(Rc::strong_count(&host.completed), 1);
}

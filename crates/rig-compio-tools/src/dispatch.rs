//! The version-independent boundary. Only I and O cross threads.
use std::pin::pin;

use async_channel::{Receiver, Sender};
use compio::runtime::Runtime;
use futures_channel::oneshot;
use futures_util::{
    StreamExt,
    future::{Either, select},
    stream,
};

use crate::Limits;

pub(crate) struct Call<I, O> {
    input: I,
    reply: oneshot::Sender<O>,
}

// A closed async-channel retains queued entries as long as senders exist.
// Drop their reply senders on owner shutdown, even before the first poll.
struct Inbox<T>(Receiver<T>);

impl<T> Drop for Inbox<T> {
    fn drop(&mut self) {
        self.0.close();
        while self.0.try_recv().is_ok() {}
    }
}

pub(crate) fn start<I: Send + 'static, O: Send + 'static>(
    runtime: &Runtime,
    limits: Limits,
    invoke: impl AsyncFn(I) -> O + 'static,
) -> Sender<Call<I, O>> {
    let (tx, rx) = async_channel::bounded(limits.queue_capacity.get());
    let calls = stream::unfold(Inbox(rx), |inbox| async move {
        let call = inbox.0.recv().await.ok()?;
        Some((call, inbox))
    });

    runtime
        .spawn(async move {
            calls
                .for_each_concurrent(limits.max_in_flight.get(), |call| run(&invoke, call))
                .await;
        })
        .detach();
    tx
}

async fn run<I, O>(invoke: &impl AsyncFn(I) -> O, call: Call<I, O>) {
    let Call { input, mut reply } = call;
    // Poll cancellation first. Even a synchronous part of the user's
    // callback must not run for an already abandoned queued request.
    let work = async { invoke(input).await };
    if let Either::Right((output, _)) = select(reply.cancellation(), pin!(work)).await {
        let _ = reply.send(output);
    }
}

pub(crate) async fn submit<I, O>(tx: &Sender<Call<I, O>>, input: I) -> Option<O> {
    let (reply, rx) = oneshot::channel();
    tx.send(Call { input, reply }).await.ok()?;
    rx.await.ok()
}

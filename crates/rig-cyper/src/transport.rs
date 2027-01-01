use std::{
    future::Future,
    marker::PhantomData,
    num::NonZeroUsize,
    pin::pin,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender, bounded};
use bytes::Bytes;
use compio::runtime::Runtime;
use futures_channel::oneshot;
use futures_util::{
    Stream, StreamExt,
    future::{Either, select},
    stream::{self, BoxStream},
};
use http::{
    HeaderValue, Request, Response,
    header::{CONTENT_LENGTH, CONTENT_TYPE, TRANSFER_ENCODING},
    request::Parts,
};
use rustls_platform_verifier::BuilderVerifierExt;
use thiserror::Error;

/// A cloneable Rig HTTP client backed by a single Compio-local Cyper pool.
///
/// A live body occupies one in-flight slot until it ends or is dropped.
/// Dropping a request or body signals cancellation even during a pending read.
/// The server may already have accepted the request.
#[derive(Clone, Debug)]
pub struct CyperClient {
    jobs: Sender<Job>,
}

/// Options for a pool owned by the current Compio runtime. Configure and
/// build on the same thread because a custom resolver can be thread-local.
///
/// ```compile_fail,E0277
/// fn require_send<T: Send>(_: T) {}
/// require_send(rig_cyper::CyperClient::builder());
/// ```
#[must_use]
pub struct ClientBuilder {
    http: Result<cyper::ClientBuilder, BuildError>,
    _local: PhantomData<Rc<()>>,
    concurrency: NonZeroUsize,
    queue: NonZeroUsize,
    timeout: Option<Duration>,
}

/// An error that prevented the Compio-local transport from starting.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum BuildError {
    /// Construction took place outside an active Compio runtime.
    #[error("construct CyperClient inside a running Compio runtime")]
    NoRuntime,
    /// The configured timeout is too large for the platform clock.
    #[error("the configured timeout exceeds the platform clock range")]
    InvalidTimeout,
    /// Cyper could not initialize its client.
    #[error("could not build the Cyper client: {0}")]
    Client(#[from] cyper::Error),
}

fn validate_timeout(timeout: Option<Duration>) -> Result<(), BuildError> {
    if timeout.is_some_and(|d| Instant::now().checked_add(d).is_none()) {
        return Err(BuildError::InvalidTimeout);
    }
    Ok(())
}

// Respect an existing TLS provider. Otherwise select one for this client only,
// even if another dependency enables a second rustls provider.
fn http_builder() -> cyper::Result<cyper::ClientBuilder> {
    let provider = rustls::crypto::CryptoProvider::get_default()
        .cloned()
        .unwrap_or_else(|| Arc::new(rustls::crypto::aws_lc_rs::default_provider()));
    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_platform_verifier()?
        .with_no_client_auth();
    tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(cyper::Client::builder().use_rustls(Arc::new(tls)))
}

impl CyperClient {
    /// Start a transport on the current Compio runtime with default settings.
    pub fn new() -> Result<Self, BuildError> {
        Self::builder().build()
    }

    /// Configure the client before starting its local task.
    pub fn builder() -> ClientBuilder {
        const LIMIT: NonZeroUsize = NonZeroUsize::new(64).unwrap();
        ClientBuilder {
            http: http_builder().map_err(BuildError::Client),
            _local: PhantomData,
            concurrency: LIMIT,
            queue: LIMIT,
            timeout: None,
        }
    }

    pub(crate) async fn exchange(
        &self,
        request: Request<Bytes>,
    ) -> Result<Response<Body>, Failure> {
        let (reply, response) = oneshot::channel();
        self.jobs
            .send(Job { request, reply })
            .await
            .map_err(|_| Failure::Stopped)?;
        response.await.map_err(|_| Failure::Stopped)?
    }
}

impl ClientBuilder {
    /// Customize Cyper on the owner thread, for example with `|b| b.no_proxy()`.
    /// Redirects are always disabled to preserve statuses and protect provider headers.
    pub fn configure(
        mut self,
        configure: impl FnOnce(cyper::ClientBuilder) -> cyper::ClientBuilder,
    ) -> Self {
        self.http = self.http.map(configure);
        self
    }

    /// Limit simultaneous exchanges, including live response bodies. Default 64.
    pub fn max_in_flight(mut self, limit: NonZeroUsize) -> Self {
        self.concurrency = limit;
        self
    }

    /// Bound queued requests behind the active exchanges. Default 64.
    /// Additional senders wait asynchronously for room.
    pub fn queue_capacity(mut self, limit: NonZeroUsize) -> Self {
        self.queue = limit;
        self
    }

    /// Limit time to response headers and each subsequent demanded chunk.
    /// Time in the queue and between reads is excluded. By default there is no deadline.
    pub fn io_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Set Cyper's HTTP/1.1 and HTTP/2 pool idle timeout (default 90 seconds).
    /// The owner runtime checks periodically, so eviction can occur later.
    /// `None` keeps reuse but disables expiration. A zero duration skips
    /// periodic scans and can still expire entries on checkout.
    pub fn pool_idle_timeout(mut self, timeout: impl Into<Option<Duration>>) -> Self {
        let timeout = timeout.into();
        self.http = self.http.and_then(|b| {
            // Hyper computes the first deadline in a detached task.
            validate_timeout(timeout)?;
            Ok(b.pool_idle_timeout(timeout))
        });
        self
    }

    /// Limit idle connections per scheme, host and port. Defaults to unlimited.
    /// Zero disables pooling. Use [`Self::max_in_flight`] to cap active requests.
    pub fn pool_max_idle_per_host(self, max: usize) -> Self {
        self.configure(|b| b.pool_max_idle_per_host(max))
    }

    /// Start a local task on the current Compio runtime. No thread is created.
    pub fn build(self) -> Result<CyperClient, BuildError> {
        let runtime = Runtime::try_current().ok_or(BuildError::NoRuntime)?;
        let timeout = self.timeout;
        validate_timeout(timeout)?;
        let client = self
            .http?
            .redirect(cyper::redirect::Policy::none())
            .build()?;
        let (jobs, rx) = mailbox(self.queue.get());
        // This future, including every clone of the connector, is polled and
        // destroyed on the same runtime that constructed it.
        runtime
            .spawn(rx.for_each_concurrent(self.concurrency.get(), move |job| {
                serve(client.clone(), job, timeout)
            }))
            .detach();
        Ok(CyperClient { jobs })
    }
}

#[derive(Debug, Error)]
pub(crate) enum Failure {
    #[error("the owning Compio transport has stopped")]
    Stopped,
    #[error("expected an absolute HTTP(S) URI without user information")]
    InvalidUri,
    #[error("unsupported HTTP version {0:?}")]
    InvalidVersion(http::Version),
    #[error("invalid multipart boundary")]
    InvalidBoundary,
    #[error("timed out waiting for HTTP data")]
    Timeout,
    #[error("Cyper request failed: {0}")]
    Cyper(#[from] cyper::Error),
}

impl Failure {
    pub(crate) fn transient(&self) -> bool {
        matches!(
            self,
            Self::Timeout
                | Self::Cyper(
                    cyper::Error::Timeout
                        | cyper::Error::System(_)
                        | cyper::Error::Hyper(_)
                        | cyper::Error::HyperClient(_)
                )
        )
    }
}

type Reply<T> = oneshot::Sender<Result<T, Failure>>;

// A closed async-channel still holds its queued items while senders exist.
// The owner must drop pending reply addresses even if it never polled them.
struct Inbox<T>(Receiver<T>);

impl<T> Drop for Inbox<T> {
    fn drop(&mut self) {
        self.0.close();
        while self.0.try_recv().is_ok() {}
    }
}

fn mailbox<T>(capacity: usize) -> (Sender<T>, impl Stream<Item = T>) {
    let (tx, rx) = bounded(capacity);
    let items = stream::unfold(Inbox(rx), |inbox| async move {
        let item = inbox.0.recv().await.ok()?;
        Some((item, inbox))
    });
    (tx, items)
}

struct Job {
    request: Request<Bytes>,
    reply: Reply<Response<Body>>,
}

// Cyper extracts just the Hyper body. The connector, pooled sockets, and
// response extensions stay on the owner. Timers are local to Compio too.
pub(crate) enum Body {
    Direct {
        chunks: BoxStream<'static, cyper::Result<Bytes>>,
        _slot: oneshot::Sender<()>,
    },
    Timed(Sender<Reply<Option<Bytes>>>),
}

impl Body {
    pub(crate) async fn next(&mut self) -> Result<Option<Bytes>, Failure> {
        match self {
            Self::Direct { chunks, .. } => chunks.next().await.transpose().map_err(Failure::from),
            Self::Timed(pulls) => {
                let (tx, rx) = oneshot::channel();
                pulls.send(tx).await.map_err(|_| Failure::Stopped)?;
                rx.await.map_err(|_| Failure::Stopped)?
            }
        }
    }

    pub(crate) fn stream(self) -> impl Stream<Item = Result<Bytes, Failure>> + Send + 'static {
        stream::try_unfold(self, |mut body| async move {
            Ok(body.next().await?.map(|chunk| (chunk, body)))
        })
    }
}

// Cancellation must wake both a slow connect and a blocked body read. Poll
// cancellation first so a discarded queued request never starts network I/O.
async fn wait_for<T, U>(
    reply: &mut Reply<T>,
    timeout: Option<Duration>,
    work: impl Future<Output = Result<U, cyper::Error>>,
) -> Option<Result<U, Failure>> {
    let timed = async {
        match timeout {
            Some(d) => compio::time::timeout(d, work)
                .await
                .map_err(|_| Failure::Timeout)?,
            None => work.await,
        }
        .map_err(Failure::from)
    };
    match select(reply.cancellation(), pin!(timed)).await {
        Either::Left(_) => None,
        Either::Right((result, _)) => Some(result),
    }
}

async fn serve(client: cyper::Client, job: Job, timeout: Option<Duration>) {
    let Job { request, mut reply } = job;
    let (parts, bytes) = request.into_parts();
    if !matches!(
        parts.version,
        http::Version::HTTP_10 | http::Version::HTTP_11 | http::Version::HTTP_2
    ) {
        let _ = reply.send(Err(Failure::InvalidVersion(parts.version)));
        return;
    }
    if !matches!(parts.uri.scheme_str(), Some("http" | "https"))
        || parts.uri.host().is_none()
        || parts
            .uri
            .authority()
            .is_some_and(|a| a.as_str().contains('@'))
    {
        let _ = reply.send(Err(Failure::InvalidUri));
        return;
    }
    let send = async {
        client
            .request(parts.method, parts.uri.to_string())?
            .version(parts.version)
            .headers(parts.headers)
            .body(bytes)
            .send()
            .await
    };
    let mut response = match wait_for(&mut reply, timeout, send).await {
        None => return,
        Some(Err(err)) => {
            let _ = reply.send(Err(err));
            return;
        }
        Some(Ok(response)) => response,
    };
    let mut head = Response::new(());
    *head.status_mut() = response.status();
    *head.version_mut() = response.version();
    *head.headers_mut() = std::mem::take(response.headers_mut());
    if timeout.is_none() {
        // The response stream itself is Send. Retain a slot until EOF, error
        // or drop without forwarding its chunks through another queue.
        let (slot, released) = oneshot::channel();
        let body = Body::Direct {
            chunks: response.bytes_stream().boxed(),
            _slot: slot,
        };
        if reply.send(Ok(head.map(|()| body))).is_ok() {
            let _ = released.await;
        }
        return;
    }

    // Arm the owner runtime's timeout only after the consumer requests data.
    // Dropping a pending read closes its oneshot and wakes wait_for.
    let (pulls, requests) = mailbox(1);
    if reply.send(Ok(head.map(|()| Body::Timed(pulls)))).is_err() {
        return;
    }
    let mut requests = pin!(requests);
    while let Some(mut pull) = requests.next().await {
        let read = async { response.next().await.transpose() };
        let Some(chunk) = wait_for(&mut pull, timeout, read).await else {
            break;
        };
        let finished = !matches!(chunk, Ok(Some(_)));
        if pull.send(chunk).is_err() || finished {
            break;
        }
    }
}

// Rig's encoder preserves the caller's boundary, filenames and part ordering.
pub(crate) fn multipart(
    mut parts: Parts,
    (boundary, bytes): (String, Bytes),
) -> Result<Request<Bytes>, Failure> {
    if !(1..=70).contains(&boundary.len())
        || boundary.ends_with(' ')
        || !boundary
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"'()+_,-./:=? ".contains(&b))
    {
        return Err(Failure::InvalidBoundary);
    }
    let content_type = format!("multipart/form-data; boundary=\"{boundary}\"");
    parts.headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&content_type).map_err(|_| Failure::InvalidBoundary)?,
    );
    parts.headers.remove(TRANSFER_ENCODING);
    parts.headers.insert(CONTENT_LENGTH, bytes.len().into());
    Ok(Request::from_parts(parts, bytes))
}

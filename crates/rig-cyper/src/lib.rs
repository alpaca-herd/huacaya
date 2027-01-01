//! Run Rig model calls, streaming responses and multipart requests on Compio.
//!
//! Build a [`CyperClient`] on the running Compio executor that will own the
//! network connections. Pass it to a Rig provider's `connect` method. Clones
//! share one pool. Handles, request futures and response bodies can move to
//! other threads while the owner runtime continues driving I/O.
//!
//! # Rig interfaces
//!
//! - `rig-047` (default) targets Rig 0.47.2. Non-success responses become
//!   status errors with headers and up to 64 KiB of diagnostic body data.
//! - `rig-048` targets Rig 0.48.0-rc.5. It returns all HTTP statuses and
//!   delegates status policy to Rig. Both features can be enabled together.
//!
//! Disable Rig's default features to avoid selecting its bundled transport.
//! The following example uses the default interface.
//!
//! ```no_run
//! # #[cfg(feature = "rig-047")]
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! use rig::providers::openai::OpenAIConfig;
//! use rig_cyper::CyperClient;
//!
//! let provider = OpenAIConfig::from_env()?.connect(CyperClient::new()?);
//! let reply = provider.chat("gpt-4o-mini").call("Hello").await?;
//! println!("{}", reply.text());
//! # Ok(())
//! # }
//! ```
//!
//! # Backpressure and cancellation
//!
//! A response body occupies a [request slot](ClientBuilder::max_in_flight)
//! until it finishes or is dropped. Drop a pending request or a stream to
//! signal cancellation. [I/O timeouts](ClientBuilder::io_timeout) apply to
//! individual operations and exclude time spent in the queue.
//!
//! # Idle connections
//!
//! The owner runtime periodically evicts expired pool entries, even with
//! no further requests. Pool settings apply to all clones of the handle.
//!
//! ```
//! use rig_cyper::CyperClient;
//! use std::time::Duration;
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! compio::runtime::Runtime::new()?.block_on(async {
//!     let client = CyperClient::builder()
//!         .pool_idle_timeout(Duration::from_secs(30))
//!         .pool_max_idle_per_host(8)
//!         .build()?;
//!     # drop(client);
//!     # Ok::<_, rig_cyper::BuildError>(())
//! })?;
//! # Ok(())
//! # }
//! ```
//!
//! HTTPS uses Rustls and platform trust roots by default. Automatic redirects
//! are disabled. Point the provider at its final endpoint.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(not(any(feature = "rig-047", feature = "rig-048")))]
compile_error!("Select a Rig interface with the rig-047 or rig-048 feature.");

mod transport;
#[cfg(feature = "rig-047")]
mod v047;
#[cfg(feature = "rig-048")]
mod v048;

pub use cyper;
pub use transport::{BuildError, ClientBuilder, CyperClient};

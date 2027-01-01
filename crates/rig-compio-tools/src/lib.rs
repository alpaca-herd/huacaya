//! Thread-local tools for native Rig applications using Compio.
//!
//! The local tool and its future may be `!Send`. Only arguments, dispatch
//! context and the result need to cross the boundary to Rig.
//!
//! # Why a local tool?
//!
//! On native targets Rig rejects an `Rc` field even when the call returns
//! a perfectly movable future:
//!
//! ```compile_fail,E0277
//! # #[cfg(feature = "rig-047")] use rig_core_047 as rig;
//! # #[cfg(not(feature = "rig-047"))] use rig_core_048 as rig;
//! use rig::tool::{Tool, ToolContext, ToolExecutionError};
//! use std::{cell::RefCell, rc::Rc};
//!
//! struct ReadLink(Rc<RefCell<String>>);
//! impl Tool for ReadLink {
//!     const NAME: &'static str = "read_link";
//!     type Args = ();
//!     type Output = String;
//!     type Error = ToolExecutionError;
//!     fn description(&self) -> String { "Read the current link".into() }
//!     fn parameters(&self) -> serde_json::Value { serde_json::json!({"type":"object"}) }
//!     fn call(&self, _: &mut ToolContext, _: ())
//!         -> impl Future<Output = Result<String, ToolExecutionError>> + Send {
//!         std::future::ready(Ok(self.0.borrow().clone()))
//!     }
//! }
//! ```
//!
//! Conversely, this callback captures nothing. Its future alone violates
//! Rig's native bound. The `RefCell` borrow has already ended at the await.
//!
//! ```compile_fail
//! # #[cfg(feature = "rig-047")] use rig_core_047 as rig;
//! # #[cfg(not(feature = "rig-047"))] use rig_core_048 as rig;
//! use rig::{message::ToolName, tool::{DynamicTool, ToolOutput}};
//! use std::{cell::RefCell, rc::Rc};
//!
//! let _ = DynamicTool::new(ToolName::new("read_link").unwrap(), "Read a link",
//!     serde_json::json!({"type":"object"}), |_| Box::pin(async {
//!         let state = Rc::new(RefCell::new(1));
//!         let id = *state.borrow();
//!         std::future::pending::<()>().await;
//!         *state.borrow_mut() = id + 1;
//!         Ok(ToolOutput::text("done"))
//!     }));
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::num::NonZeroUsize;

mod dispatch;

#[cfg(not(any(feature = "rig-047", feature = "rig-048")))]
compile_error!("Select a Rig interface with the rig-047 or rig-048 feature.");

/// Admission limits shared by all clones of one proxy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Maximum concurrent calls to this tool, all on the same thread.
    /// Defaults to one so calls cannot interleave unless explicitly enabled.
    pub max_in_flight: NonZeroUsize,
    /// Number of additional queued calls. Further senders wait for space.
    pub queue_capacity: NonZeroUsize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_in_flight: NonZeroUsize::MIN,
            queue_capacity: NonZeroUsize::new(32).unwrap(),
        }
    }
}

/// Failure to install the local worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BuildError {
    /// Build the proxy inside the Compio runtime that owns the tool.
    #[error("a local tool requires a running Compio runtime")]
    NoRuntime,
    /// Rig requires a nonempty tool name.
    #[error("a local tool requires a nonempty name")]
    EmptyName,
}

/// Tool API for Rig 0.47.2.
#[cfg(feature = "rig-047")]
pub mod v047 {
    use rig_core_047 as rig;
    include!("tool.rs");
}

/// Tool API for Rig 0.48.0-rc.5.
#[cfg(feature = "rig-048")]
pub mod v048 {
    use rig_core_048 as rig;
    include!("tool.rs");
}

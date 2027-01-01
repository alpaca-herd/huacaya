use std::sync::Arc;

use async_channel::Sender;
use compio::runtime::Runtime;
pub use rig::{
    completion::ToolAnnotations,
    tool::{ToolContext, ToolExecutionError},
};
use rig::{
    completion::ToolDefinition,
    message::ToolName,
    tool::{IntoToolOutput, Tool},
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{BuildError, Limits, dispatch};

/// A typed tool owned and polled on one Compio thread.
///
/// The arguments follow Rig's native `Tool` contract. The returned future may
/// borrow the tool and the dispatch context across I/O. Release any dynamic
/// `RefCell` borrow before suspending so the host can keep using its state.
pub trait LocalTool: Sized + 'static {
    /// Name registered with Rig and advertised to the model.
    const NAME: &'static str;

    /// Owned arguments decoded by Rig before dispatch.
    type Args: DeserializeOwned + Send + Sync + 'static;

    /// Result returned to the caller and presented by Rig.
    type Output: IntoToolOutput + Send + 'static;

    /// Description exposed to the model.
    fn description(&self) -> String;

    /// JSON schema for the tool arguments.
    fn parameters(&self) -> Value;

    /// Hints for Rig's tool policies.
    fn annotations(&self) -> ToolAnnotations {
        ToolAnnotations::default()
    }

    /// Execute locally. The implementing tool itself need not be `Send` or `Sync`.
    fn call(
        &self,
        context: &mut ToolContext,
        args: Self::Args,
    ) -> impl Future<Output = Result<Self::Output, ToolExecutionError>>;
}

type Request<T> = (ToolContext, <T as LocalTool>::Args);
type Response<T> = (
    ToolContext,
    Result<<T as LocalTool>::Output, ToolExecutionError>,
);

/// A native Rig [`Tool`] backed by one local worker on the current Compio runtime.
///
/// Register with `AgentBuilder::tool`. Clones share the queue and worker.
/// No clone owns the local tool. Dropping a call future signals cancellation;
/// the owner must keep polling to observe it. This cannot undo completed I/O.
pub struct ToolProxy<T: LocalTool> {
    definition: Arc<ToolDefinition>,
    calls: Sender<dispatch::Call<Request<T>, Response<T>>>,
}

impl<T: LocalTool> Clone for ToolProxy<T> {
    fn clone(&self) -> Self {
        Self {
            definition: self.definition.clone(),
            calls: self.calls.clone(),
        }
    }
}

impl<T: LocalTool> ToolProxy<T> {
    /// Install the tool on this runtime. By default it processes one call at a time.
    pub fn new(tool: T) -> Result<Self, BuildError> {
        Self::with_limits(tool, Limits::default())
    }

    /// Install the tool with a bounded queue and explicit local concurrency.
    /// The description, schema and annotations are captured once, on this thread.
    pub fn with_limits(tool: T, limits: Limits) -> Result<Self, BuildError> {
        let runtime = Runtime::try_current().ok_or(BuildError::NoRuntime)?;
        let name = ToolName::new(T::NAME).map_err(|_| BuildError::EmptyName)?;
        let definition = ToolDefinition::new(name, tool.description(), tool.parameters())
            .with_annotations(tool.annotations());
        let calls = dispatch::start(&runtime, limits, async move |(mut context, args)| {
            let result = tool.call(&mut context, args).await;
            (context, result)
        });
        Ok(Self {
            definition: Arc::new(definition),
            calls,
        })
    }

    /// Stop admission on every clone. Already admitted calls may finish.
    pub fn close(&self) {
        self.calls.close();
    }

    /// Whether this proxy has stopped accepting calls.
    pub fn is_closed(&self) -> bool {
        self.calls.is_closed()
    }
}

impl<T: LocalTool> Tool for ToolProxy<T> {
    const NAME: &'static str = T::NAME;
    type Args = T::Args;
    type Output = T::Output;
    type Error = ToolExecutionError;

    fn description(&self) -> String {
        self.definition.description.clone()
    }

    fn parameters(&self) -> Value {
        self.definition.parameters.clone()
    }

    fn annotations(&self) -> ToolAnnotations {
        self.definition.annotations.clone()
    }

    async fn call(
        &self,
        context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        // The caller may reuse this context. A cancelled or rejected dispatch
        // never reaches accept_dispatch_result below.
        context.clear_dispatch_result();
        let (dispatched, result) = dispatch::submit(&self.calls, (context.for_dispatch(), args))
            .await
            .ok_or_else(|| {
                ToolExecutionError::cancelled("local tool worker stopped")
                    .with_code("local_tool_closed")
            })?;
        // Forward published facts on error too. Never overwrite inbound slots.
        context.accept_dispatch_result(dispatched);
        result
    }
}

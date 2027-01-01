use rig::tool::IntoToolOutput;
pub use rig::{
    completion::ToolAnnotations,
    tool::{ToolContext, ToolExecutionError},
};
use serde::de::DeserializeOwned;
use serde_json::Value;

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

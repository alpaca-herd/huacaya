//! Match Rig's dispatch semantics without sending local state to the caller.
use std::{cell::Cell, rc::Rc, sync::Arc};

use futures::poll;
use rig::{
    completion::ToolAnnotations,
    tool::{ContextValue, Tool, ToolContext, ToolErrorKind, ToolExecutionError, tool_definition},
};
#[cfg(feature = "rig-047")]
use rig_compio_tools::v047::{LocalTool, ToolProxy};
#[cfg(not(feature = "rig-047"))]
use rig_compio_tools::v048::{LocalTool, ToolProxy};
#[cfg(feature = "rig-047")]
use rig_core_047 as rig;
#[cfg(not(feature = "rig-047"))]
use rig_core_048 as rig;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, PartialEq, Deserialize, Serialize)]
struct Slot(u32);

impl ContextValue for Slot {
    const KEY: &'static str = "local_test.slot";
}

struct Annotated(Rc<Cell<u32>>);

impl LocalTool for Annotated {
    const NAME: &'static str = "inspect";
    type Args = bool;
    type Output = String;

    fn description(&self) -> String {
        "Inspect a local value".into()
    }

    fn parameters(&self) -> Value {
        json!({"type":"boolean"})
    }

    fn annotations(&self) -> ToolAnnotations {
        ToolAnnotations::default()
            .with_read_only(true)
            .with_open_world(false)
    }

    async fn call(&self, ctx: &mut ToolContext, fail: bool) -> Result<String, ToolExecutionError> {
        let Slot(input) = ctx.require::<Slot>()?;
        assert_eq!(ctx.result::<Slot>()?, None);
        let scope = ctx.scope::<u32>().unwrap();
        ctx.insert(Slot(999))?;
        self.0.set(self.0.get() + 1);
        ctx.insert_result(Slot(input + *scope + self.0.get()))?;
        if fail {
            return Err(ToolExecutionError::refused("policy denied").with_code("policy"));
        }
        Ok(input.to_string())
    }
}

#[compio::test]
async fn definition_inbound_slots_scopes_and_result_metadata_round_trip() {
    let state = Rc::new(Cell::new(0));
    let proxy = ToolProxy::new(Annotated(state.clone())).unwrap();
    let definition = tool_definition(&proxy);
    assert_eq!(definition.name, "inspect");
    assert_eq!(definition.description, "Inspect a local value");
    assert_eq!(definition.parameters, json!({"type":"boolean"}));
    assert!(definition.annotations.read_only());
    assert!(!definition.annotations.open_world());

    let scope = Arc::new(3u32);
    let mut ctx = ToolContext::new().with_scope(scope.clone());
    ctx.insert(Slot(5)).unwrap();
    ctx.insert_result(Slot(222)).unwrap();
    assert_eq!(proxy.call(&mut ctx, false).await.unwrap(), "5");
    assert_eq!(ctx.result::<Slot>().unwrap(), Some(Slot(9)));
    assert_eq!(ctx.require::<Slot>().unwrap(), Slot(5));

    let error = proxy.call(&mut ctx, true).await.unwrap_err();
    assert!(error.is_refusal());
    assert_eq!(error.kind(), ToolErrorKind::PermissionDenied);
    assert_eq!(error.model_feedback(), Some("policy denied"));
    assert_eq!(error.code(), Some("policy"));
    assert_eq!(ctx.result::<Slot>().unwrap(), Some(Slot(10)));
    assert_eq!(ctx.require::<Slot>().unwrap(), Slot(5));
    assert_eq!(state.get(), 2);
    assert_eq!(Arc::strong_count(&scope), 2);
}

#[compio::test]
async fn cancelled_and_rejected_calls_do_not_report_a_previous_dispatch_result() {
    let proxy = ToolProxy::new(Annotated(Rc::default())).unwrap();
    let mut ctx = ToolContext::new();
    ctx.insert(Slot(7)).unwrap();
    ctx.insert_result(Slot(123)).unwrap();
    let mut call = Box::pin(proxy.call(&mut ctx, false));
    assert!(poll!(&mut call).is_pending());
    drop(call);
    assert_eq!(ctx.result::<Slot>().unwrap(), None);
    ctx.insert_result(Slot(456)).unwrap();
    proxy.close();
    let error = proxy.call(&mut ctx, false).await.unwrap_err();
    assert_eq!(error.code(), Some("local_tool_closed"));
    assert_eq!(ctx.result::<Slot>().unwrap(), None);
    assert_eq!(ctx.require::<Slot>().unwrap(), Slot(7));
}

//! These assertions deliberately use the concrete future, before boxing or
//! type erasure. The compiler must distinguish an Rc that dies before the
//! suspension point from the same value carried across it.
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex},
};

use static_assertions::{assert_impl_all, assert_not_impl_any};

struct Counter(Rc<RefCell<usize>>);
assert_impl_all!(RefCell<usize>: Send);
assert_not_impl_any!(RefCell<usize>: Sync);
assert_not_impl_any!(Counter: Send, Sync);
assert_impl_all!(Arc<Mutex<usize>>: Send, Sync);
assert_not_impl_any!(Arc<Mutex<Counter>>: Send, Sync);

fn must_send<T: Send>(_: T) {}

// Two implementations match a Send type. For a !Send value only the first
// impl applies, so the compiler can infer the marker for an anonymous future.
trait CheckLocal<Marker> {
    fn must_be_local(&self) {}
}
impl<T> CheckLocal<()> for T {}
impl<T: Send> CheckLocal<u8> for T {}

#[test]
fn dropping_rc_before_the_await_is_a_send_control() {
    must_send(async {
        {
            let n = Rc::new(5);
            assert_eq!(*n, 5);
        }
        std::future::pending::<()>().await;
    });
    async fn retains_rc() {
        let n = Rc::new(5);
        std::future::pending::<()>().await;
        assert_eq!(*n, 5);
    }
    retains_rc().must_be_local();
}

macro_rules! check_interface {
    ($api:ident, $rig:ident) => {
        mod $api {
            use super::*;
            use $rig::tool::Tool;
            use rig_compio_tools::$api::{LocalTool, ToolContext, ToolExecutionError, ToolProxy};
            use rig_compio_tools::BuildError;

            assert_impl_all!(ToolProxy<Counter>: Tool, Send, Sync, Clone);

            impl LocalTool for Counter {
                const NAME: &'static str = "increment";
                type Args = ();
                type Output = usize;

                fn description(&self) -> String {
                    "Increment a local counter".into()
                }

                fn parameters(&self) -> serde_json::Value {
                    serde_json::json!({"type": "object"})
                }

                async fn call(&self, _: &mut ToolContext, (): ()) -> Result<usize, ToolExecutionError> {
                    let n = *self.0.borrow();
                    compio::time::sleep(std::time::Duration::from_millis(1)).await;
                    *self.0.borrow_mut() = n + 1;
                    Ok(n + 1)
                }
            }

            #[compio::test]
            async fn local_tool_future_is_not_send() {
                let state = Rc::new(RefCell::new(0));
                let local = Counter(state.clone());
                let mut ctx = ToolContext::new();
                let future = local.call(&mut ctx, ());
                future.must_be_local();
                assert_eq!(future.await.unwrap(), 1);
                assert_eq!(*state.borrow(), 1);

                let proxy = ToolProxy::new(local).unwrap();
                must_send(proxy.call(&mut ctx, ()));
                assert_eq!(proxy.clone().call(&mut ctx, ()).await.unwrap(), 2);
                assert_eq!(*state.borrow(), 2);
            }

            #[test]
            fn installation_needs_a_running_owner() {
                let tool = Counter(Rc::default());
                assert!(matches!(ToolProxy::new(tool), Err(BuildError::NoRuntime)));
            }
        }
    };
}

#[cfg(feature = "rig-047")]
check_interface!(v047, rig_core_047);
#[cfg(feature = "rig-048")]
check_interface!(v048, rig_core_048);

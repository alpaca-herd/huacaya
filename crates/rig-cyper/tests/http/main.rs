#[path = "../../examples/support/tcp.rs"]
mod tcp;

mod idle;
#[cfg(feature = "rig-048")]
mod rc;
#[cfg(feature = "rig-047")]
mod stable;

use rig_cyper::{BuildError, CyperClient};
use std::time::Duration;

fn client() -> CyperClient {
    CyperClient::builder()
        .configure(|b| b.no_proxy())
        .io_timeout(Duration::from_secs(3))
        .build()
        .unwrap()
}

#[test]
fn missing_runtime_is_a_build_error() {
    assert!(matches!(CyperClient::new(), Err(BuildError::NoRuntime)));
}

#[compio::test]
async fn overflowing_timeout_is_a_build_error() {
    assert!(matches!(
        CyperClient::builder().io_timeout(Duration::MAX).build(),
        Err(BuildError::InvalidTimeout)
    ));
    assert!(matches!(
        CyperClient::builder()
            .pool_idle_timeout(Duration::MAX)
            .build(),
        Err(BuildError::InvalidTimeout)
    ));
}

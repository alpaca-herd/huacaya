use compio::runtime::Runtime;
use rig_cyper::CyperClient;
use rig_cyper_bench::{Config, direct, run};
use std::time::Duration;

fn main() {
    let runtime = Runtime::new().unwrap();
    eprintln!("Compio {:?}", runtime.driver_type());
    runtime.block_on(async {
        let mut cfg = Config::args();
        if cfg.workload == "direct" {
            direct(cfg).await;
        } else {
            let mut builder = CyperClient::builder().configure(|c| c.no_proxy());
            if cfg.workload == "timed" {
                cfg.workload = "stream".into();
                builder = builder.io_timeout(Duration::from_secs(5));
            }
            let client = builder.build().unwrap();
            run(client, cfg, compio::time::sleep(Duration::from_millis(250))).await;
        }
    });
}

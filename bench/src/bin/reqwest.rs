use rig_cyper_bench::{Config, run};
use rig_reqwest::{ReqwestClient, reqwest};
use std::time::Duration;

fn main() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    eprintln!("Tokio current_thread");
    runtime.block_on(async {
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        run(ReqwestClient::from(http), Config::args(), async {
            tokio::time::sleep(Duration::from_millis(250)).await
        })
        .await;
    });
}

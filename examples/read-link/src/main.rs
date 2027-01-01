//! Run the same local tool with the Rig 0.47.2 HTTP interface.
#![forbid(unsafe_code)]

mod peer;
mod read_link;

use api::http_client::{Bytes, Error, HttpClientExt, Request};
use rig as api;
use rig_compio_tools::v047 as tools;
use rig_cyper::CyperClient;

async fn fetch(http: &CyperClient, url: &str) -> Result<Bytes, Error> {
    let req = Request::get(url).body(Bytes::new())?;
    http.send(req).await?.into_body().await
}

#[compio::main]
async fn main() {
    read_link::run().await;
}

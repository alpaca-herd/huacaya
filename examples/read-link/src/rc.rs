//! Run the same local tool with the Rig 0.48.0-rc.5 HTTP interface.
#![forbid(unsafe_code)]

mod peer;
mod read_link;

use api::http_client::{Bytes, Error, HttpClientExt, Request};
use rig_048 as api;
use rig_compio_tools::v048 as tools;
use rig_cyper::CyperClient;

async fn fetch(http: &CyperClient, url: &str) -> Result<Bytes, Error> {
    let req = Request::get(url).body(Bytes::new().into())?;
    let response = api::http_client::reject_non_success(http.send(req).await?).await?;
    response.into_body().read_all().await
}

#[compio::main]
async fn main() {
    read_link::run().await;
}

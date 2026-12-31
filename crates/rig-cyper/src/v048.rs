//! In Rig 0.48 the caller owns the status policy and consumes a unified body.
use futures_util::TryStreamExt;
use rig_http_048::http_client::{
    Error, HttpClientExt, Request, RequestBody, Response, ResponseBody,
};

use crate::{
    CyperClient,
    transport::{Failure, multipart},
};

impl From<Failure> for Error {
    fn from(error: Failure) -> Self {
        if error.transient() {
            Self::transient(error)
        } else {
            Self::permanent(error)
        }
    }
}

impl HttpClientExt for CyperClient {
    fn send(
        &self,
        req: Request<RequestBody>,
    ) -> impl Future<Output = Result<Response<ResponseBody>, Error>> + Send + 'static {
        let client = self.clone();
        async move {
            let (parts, body) = req.into_parts();
            let request = match body {
                RequestBody::Bytes(bytes) => Request::from_parts(parts, bytes),
                RequestBody::Multipart(form) => multipart(parts, form.encode())?,
            };
            Ok(client
                .exchange(request)
                .await?
                .map(|body| ResponseBody::stream(body.stream().map_err(Error::from))))
        }
    }
}

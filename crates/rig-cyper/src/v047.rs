//! Rig 0.47 delegates status rejection and diagnostic-body bounds to the transport.
use encoding_rs::{Encoding, UTF_8};
use futures_util::TryStreamExt;
use http::{HeaderMap, Request, Response, header::CONTENT_TYPE};
use rig_http::http_client::{
    BoxedStream, Bytes, Error, HttpClientExt, LazyBody, MultipartForm, Result, StreamingResponse,
};

use crate::{
    CyperClient,
    transport::{Body, Failure, multipart},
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
        req: Request<Bytes>,
    ) -> impl Future<Output = Result<Response<LazyBody>>> + Send + 'static {
        let client = self.clone();
        async move { Ok(success(&client, req).await?.map(lazy)) }
    }

    fn send_multipart(
        &self,
        req: Request<MultipartForm>,
    ) -> impl Future<Output = Result<Response<LazyBody>>> + Send + 'static {
        let client = self.clone();
        async move {
            let (parts, form) = req.into_parts();
            let request = multipart(parts, form.encode())?;
            Ok(success(&client, request).await?.map(lazy))
        }
    }

    fn send_streaming(
        &self,
        req: Request<Bytes>,
    ) -> impl Future<Output = Result<StreamingResponse>> + Send {
        let client = self.clone();
        async move {
            Ok(success(&client, req)
                .await?
                .map(|body| -> BoxedStream { Box::pin(body.stream().map_err(Error::from)) }))
        }
    }
}

fn lazy(mut body: Body) -> LazyBody {
    Box::pin(async move {
        let Some(first) = body.next().await? else {
            return Ok(Bytes::new());
        };
        let Some(second) = body.next().await? else {
            return Ok(first);
        };
        let mut all = [first, second].concat();
        while let Some(chunk) = body.next().await? {
            all.extend_from_slice(&chunk);
        }
        Ok(all.into())
    })
}

async fn success(client: &CyperClient, req: Request<Bytes>) -> Result<Response<Body>> {
    let response = client.exchange(req).await?;
    if response.status().is_success() {
        return Ok(response);
    }
    let (parts, body) = response.into_parts();
    let text = diagnostic(&parts.headers, body).await;
    Err(Error::non_success_with_details(
        parts.status,
        parts.headers,
        text,
    ))
}

async fn diagnostic(headers: &HeaderMap, mut body: Body) -> String {
    const LIMIT: usize = 64 * 1024;
    let mut bytes = Vec::new();
    let truncated = loop {
        match body.next().await {
            Ok(Some(chunk)) => {
                let room = LIMIT - bytes.len();
                bytes.extend_from_slice(chunk.get(..room).unwrap_or(&chunk));
                if chunk.len() > room {
                    break true;
                }
            }
            Err(error) if bytes.is_empty() => {
                return format!("failed to read error response body: {error}");
            }
            Ok(None) | Err(_) => break false,
        }
    };
    let mime = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<mime::Mime>().ok());
    let encoding = mime
        .as_ref()
        .and_then(|mime| mime.get_param(mime::CHARSET))
        .and_then(|label| Encoding::for_label(label.as_str().as_bytes()))
        .unwrap_or(UTF_8);
    let mut text = encoding.decode(&bytes).0.into_owned();
    if truncated {
        text.push_str("\n[Response body truncated after 64 KiB]");
    }
    text
}

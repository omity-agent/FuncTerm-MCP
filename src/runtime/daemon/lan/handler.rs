use super::{Dispatcher, ENDPOINT, INSTANCE, Launch, MIME, Request, RequestRejected, Settings};
use alloc::sync::Arc;
use anyhow::{Result, bail};
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    routing::post,
};
use core::net::SocketAddr;

#[derive(Clone)]
struct Service {
    settings: Arc<Settings>,
    dispatcher: Arc<Dispatcher>,
}

pub(crate) fn router(settings: Arc<Settings>, dispatcher: Arc<Dispatcher>) -> Result<Router> {
    let http = &settings.mcp.http;
    if http.path == ENDPOINT {
        bail!("MCP path conflicts with the remote tab endpoint");
    }
    Ok(Router::new()
        .route(ENDPOINT, post(handle).head(identify))
        .layer(DefaultBodyLimit::max(http.max_request_body_bytes))
        .with_state(Service {
            settings,
            dispatcher,
        }))
}

async fn identify(
    State(service): State<Service>,
    headers: HeaderMap,
) -> Result<[(&'static str, String); 1], StatusCode> {
    service.validate(&headers)?;
    Ok([(INSTANCE, service.dispatcher.remote.instance.clone())])
}

impl Service {
    fn validate(&self, headers: &HeaderMap) -> Result<(), StatusCode> {
        if headers.contains_key(header::ORIGIN) {
            return Err(StatusCode::FORBIDDEN);
        }
        let host = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<SocketAddr>().ok())
            .ok_or(StatusCode::BAD_REQUEST)?;
        let hosts = &self.settings.mcp.http.allowed_hosts;
        if !hosts.is_empty()
            && !hosts
                .iter()
                .any(|name| name == &host.ip().to_string() || name == &host.to_string())
        {
            return Err(StatusCode::FORBIDDEN);
        }
        Ok(())
    }
}
async fn handle(
    State(service): State<Service>,
    headers: HeaderMap,
    data: Bytes,
) -> Result<Vec<u8>, StatusCode> {
    service.validate(&headers)?;
    if headers
        .get(header::CONTENT_TYPE)
        .is_none_or(|value| value != MIME)
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let incoming: Request<Launch> =
        rmp_serde::from_slice(&data).map_err(|_error| StatusCode::BAD_REQUEST)?;
    let action = incoming
        .receive(&service.settings)
        .map_err(|_error| StatusCode::BAD_REQUEST)?;
    let result = service.dispatcher.local(action).await.map_err(|error| {
        if let Some(rejected) = error.downcast_ref::<RequestRejected>() {
            return rejected.to_string();
        }
        tracing::error!(%error, "remote tab request failed");
        "remote daemon could not complete the request".to_owned()
    });
    rmp_serde::to_vec(&result).map_err(|error| {
        tracing::error!(%error, "cannot encode remote response");
        StatusCode::INTERNAL_SERVER_ERROR
    })
}

use super::{McpServer, invocation::Backend};
use crate::foundation::config::Settings;
use crate::runtime::daemon::dispatch::Dispatcher;
use alloc::sync::Arc;
use anyhow::{Context as _, Result};
use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::Method,
    middleware::{self, Next},
    response::Response,
};
use core::net::SocketAddr;
use futures_util::{StreamExt as _, stream};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use tokio::{net::TcpListener, task::JoinHandle};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
pub(crate) struct HttpServer {
    address: SocketAddr,
    cancellation: CancellationToken,
    responses: TaskTracker,
    task: Option<JoinHandle<()>>,
}
impl HttpServer {
    pub(crate) async fn bind(settings: Settings, dispatcher: Arc<Dispatcher>) -> Result<Self> {
        let http = &settings.mcp.http;
        let listener = TcpListener::bind(http.bind_address)
            .await
            .with_context(|| {
                format!("failed to bind MCP HTTP listener at {}", http.bind_address)
            })?;
        let address = listener
            .local_addr()
            .context("failed to read MCP HTTP address")?;
        let cancellation = CancellationToken::new();
        let config = StreamableHttpServerConfig::default()
            .with_allowed_hosts(http.allowed_hosts.clone())
            .with_allowed_origins(http.allowed_origins.clone())
            .enforce_origin_validation()
            .with_max_request_body_bytes(http.max_request_body_bytes)
            .with_sse_retry(None)
            .with_cancellation_token(cancellation.clone());
        let mut sessions = LocalSessionManager::default();
        sessions.session_config.sse_retry = None;
        sessions.session_config.init_timeout = Some(settings.ipc.setup_timeout()?);
        let path = http.path.clone();
        let fix_privilege = http.fix_privilege;
        let output_mode = http.output_mode;
        let handler = McpServer::new(
            settings,
            fix_privilege,
            output_mode,
            Backend::Direct(dispatcher),
        )?;
        let service =
            StreamableHttpService::new(move || Ok(handler.clone()), Arc::new(sessions), config);
        let responses = TaskTracker::new();
        let router =
            Router::new()
                .route_service(&path, service)
                .layer(middleware::from_fn_with_state(
                    responses.clone(),
                    track_response,
                ));
        let shutdown = cancellation.clone();
        let task = tokio::spawn(async move {
            axum::serve(listener, router)
                .with_graceful_shutdown(shutdown.cancelled_owned())
                .await;
        });
        tracing::info!(%address, %path, "MCP HTTP listener ready without authentication");
        Ok(Self {
            address,
            cancellation,
            responses,
            task: Some(task),
        })
    }
    pub(crate) const fn address(&self) -> SocketAddr {
        self.address
    }
    pub(crate) async fn failure(&mut self) -> anyhow::Error {
        let Some(task) = self.task.as_mut() else {
            return anyhow::anyhow!("MCP HTTP task has already completed");
        };
        let result = task.await;
        self.task.take();
        match result {
            Ok(()) => anyhow::anyhow!("MCP HTTP listener stopped unexpectedly"),
            Err(error) => anyhow::Error::new(error).context("MCP HTTP task failed"),
        }
    }
    pub(crate) async fn stop(mut self, timeout: core::time::Duration, drain: bool) -> Result<()> {
        if drain {
            self.responses.close();
            tokio::time::timeout(timeout, self.responses.wait())
                .await
                .context("MCP HTTP responses did not finish before shutdown")?;
        }
        self.cancellation.cancel();
        if let Some(task) = self.task.as_mut() {
            tokio::time::timeout(timeout, task)
                .await
                .context("MCP HTTP shutdown timed out")?
                .context("MCP HTTP task failed during shutdown")?;
        }
        self.task.take();
        Ok(())
    }
}
async fn track_response(
    State(responses): State<TaskTracker>,
    request: Request,
    next: Next,
) -> Response {
    if request.method() != Method::POST {
        return next.run(request).await;
    }
    let active = responses.token();
    next.run(request).await.map(|body| {
        Body::from_stream(stream::unfold((body.into_data_stream(), active), |(mut data, token)| async move {
            data.next().await.map(|chunk| (chunk, (data, token)))
        }))
    })
}
impl Drop for HttpServer {
    fn drop(&mut self) {
        self.cancellation.cancel();
        if let Some(task) = self.task.as_ref() {
            task.abort();
        }
    }
}

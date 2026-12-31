mod arguments;
mod batch;
mod collection;
mod operations;
mod output;
mod streamable;
use crate::foundation::config::FixPrivilege;
use crate::foundation::config::OutputMode;
use crate::foundation::config::Settings;
use crate::runtime::daemon::dispatch::Dispatcher;
use crate::runtime::protocol::time_consumption;
use alloc::sync::Arc;
use anyhow::Result;
use output::internal_error;
use rmcp::{
    ErrorData, ServerHandler, ServiceExt as _,
    handler::server::{router::tool::ToolRouter, tool::ToolCallContext},
    model::{
        CacheScope, CallToolRequestParams, CallToolResponse, ListToolsResult,
        PaginatedRequestParams, ProtocolVersion, ResultType,
    },
    service::RequestContext,
    tool_handler,
};
pub(crate) use streamable::HttpServer;
#[derive(Clone)]
struct McpServer {
    settings: Arc<Settings>,
    dispatcher: Option<Arc<Dispatcher>>,
    fix_privilege: Option<FixPrivilege>,
    output_mode: Option<OutputMode>,
    tool_router: Arc<ToolRouter<Self>>,
}
#[tool_handler(router = self.tool_router)]
impl ServerHandler for McpServer {
    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<rmcp::RoleServer>,
    ) -> impl Future<Output = Result<ListToolsResult, ErrorData>> + Send + '_ {
        let cache_hints = context
            .protocol_version()
            .is_some_and(|version| version >= ProtocolVersion::V_2026_07_28);
        core::future::ready(Ok(ListToolsResult {
            result_type: Some(ResultType::COMPLETE),
            tools: self.tool_router.list_all(),
            meta: None,
            next_cursor: None,
            ttl_ms: cache_hints.then_some(0),
            cache_scope: cache_hints.then_some(CacheScope::Public),
        }))
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<rmcp::RoleServer>,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        let (response, processing) =
            time_consumption::capture(self.settings.diagnostics.processing_timing, async {
                let june_revision =
                    context.protocol_version() == Some(ProtocolVersion::V_2025_06_18);
                let call = ToolCallContext::new(self, request, context);
                if june_revision {
                    let route =
                        self.tool_router.map.get(call.name()).ok_or_else(|| {
                            rmcp::ErrorData::invalid_params("tool not found", None)
                        })?;
                    return (route.call)(call).await;
                }
                self.tool_router.call(call).await
            })
            .await
            .map_err(internal_error)?;
        output::processing(response?, processing)
    }
}
impl McpServer {
    fn new(
        settings: Settings,
        fix_privilege: Option<FixPrivilege>,
        output_mode: Option<OutputMode>,
        dispatcher: Option<Arc<Dispatcher>>,
    ) -> Result<Self> {
        let tool_router = operations::router(&settings.mcp, fix_privilege, output_mode)?;
        Ok(Self {
            settings: Arc::new(settings),
            dispatcher,
            fix_privilege,
            output_mode,
            tool_router: Arc::new(tool_router),
        })
    }
}
pub(crate) async fn run(
    settings: Settings,
    fix_privilege: Option<FixPrivilege>,
    output_mode: Option<OutputMode>,
) -> Result<()> {
    super::init_diagnostics(&settings.diagnostics.filter)?;
    McpServer::new(settings, fix_privilege, output_mode, None)?
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    Ok(())
}

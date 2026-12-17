use super::{Operation as _, schema, script};
use crate::foundation::config::FixPrivilege;
use crate::foundation::config::{McpSettings, OutputMode};
use crate::mcp::{
    McpServer,
    arguments::{
        FixedCommandInput, FixedNewTabOptions, ManualWriteInput, ManualWriteRequest, NewTabOptions,
        NewTabRequest, RunInput, RunRequest, ScriptRequest, ViewQuery, ViewRequest,
    },
    batch,
    collection::BatchOutput,
    output::{self, internal_error},
};
use anyhow::Result;
use core::time::Duration;
use rmcp::{
    ErrorData,
    handler::server::{
        router::tool::{ToolRoute, ToolRouter},
        tool::schema_for_output,
        wrapper::Parameters,
    },
    model::CallToolResult,
    tool,
};
pub(in crate::engine::mcp) fn router(
    settings: &McpSettings,
    fix_privilege: Option<FixPrivilege>,
    output_mode: Option<OutputMode>,
) -> Result<ToolRouter<McpServer>> {
    let new_tab = if fix_privilege.is_some() {
        ToolRoute::new(
            McpServer::fixed_new_tab_tool_attr(),
            McpServer::fixed_new_tab,
        )
    } else {
        ToolRoute::new(McpServer::new_tab_tool_attr(), McpServer::new_tab)
    };
    let run = if settings.single_parameter_run {
        ToolRoute::new(McpServer::script_run_tool_attr(), McpServer::script_run)
    } else if output_mode.is_some() {
        ToolRoute::new(McpServer::fixed_run_tool_attr(), McpServer::fixed_run)
    } else {
        ToolRoute::new(McpServer::run_tool_attr(), McpServer::run)
    };
    let tools = &settings.tools;
    let mut router = ToolRouter::new();
    for (mut route, description, list, hidden) in [
        (
            new_tab,
            &tools.new_tab,
            Some(NewTabOptions::LIST_PARAMETER),
            fix_privilege.map(|_| "elevated"),
        ),
        (
            ToolRoute::new(McpServer::manual_write_tool_attr(), McpServer::manual_write),
            &tools.manual_write,
            Some(ManualWriteInput::LIST_PARAMETER),
            None,
        ),
        (
            run,
            &tools.run,
            (!settings.single_parameter_run).then_some(RunInput::LIST_PARAMETER),
            output_mode.map(|_| "separate_output"),
        ),
        (
            ToolRoute::new(McpServer::view_tool_attr(), McpServer::view),
            &tools.view,
            Some(ViewQuery::LIST_PARAMETER),
            None,
        ),
    ] {
        schema::apply(
            &mut route.attr,
            description,
            list,
            hidden,
            settings.wait_timeout,
        )?;
        router.add_route(route);
    }
    Ok(router)
}
impl McpServer {
    #[tool(name = "new_tab", output_schema = schema_for_output::<BatchOutput<output::NewTabOutput<'static>>>())]
    async fn new_tab(
        &self,
        Parameters(request): Parameters<NewTabRequest<NewTabOptions>>,
    ) -> Result<CallToolResult, ErrorData> {
        batch::run(&self.settings, &self.backend, request.tabs, Duration::ZERO).await
    }
    #[tool(name = "new_tab", output_schema = schema_for_output::<BatchOutput<output::NewTabOutput<'static>>>())]
    async fn fixed_new_tab(
        &self,
        Parameters(request): Parameters<NewTabRequest<FixedNewTabOptions>>,
    ) -> Result<CallToolResult, ErrorData> {
        let mode = self
            .fix_privilege
            .ok_or_else(|| internal_error("MCP privilege mode is not fixed"))?;
        let entries = request
            .tabs
            .into_iter()
            .map(|entry| entry.with_privilege(mode.elevated()))
            .collect();
        batch::run(&self.settings, &self.backend, entries, Duration::ZERO).await
    }
    #[tool(name = "manual_write", output_schema = schema_for_output::<BatchOutput<output::ManualWriteOutput<'static>>>())]
    async fn manual_write(
        &self,
        Parameters(request): Parameters<ManualWriteRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        batch::run_timed(
            &self.settings,
            &self.backend,
            request.inputs,
            request.wait_timeout,
        )
        .await
    }
    #[tool(name = "run", output_schema = schema_for_output::<BatchOutput<output::RunOutput<'static>>>())]
    async fn run(
        &self,
        Parameters(request): Parameters<RunRequest<RunInput>>,
    ) -> Result<CallToolResult, ErrorData> {
        batch::run_timed(
            &self.settings,
            &self.backend,
            request.commands,
            request.wait_timeout,
        )
        .await
    }
    #[tool(name = "run", output_schema = schema_for_output::<BatchOutput<output::RunOutput<'static>>>())]
    async fn fixed_run(
        &self,
        Parameters(request): Parameters<RunRequest<FixedCommandInput>>,
    ) -> Result<CallToolResult, ErrorData> {
        let mode = self
            .output_mode
            .ok_or_else(|| internal_error("MCP output mode is not fixed"))?;
        let entries = request
            .commands
            .into_iter()
            .map(|entry| entry.with_output(mode.separate_output()))
            .collect();
        batch::run_timed(&self.settings, &self.backend, entries, request.wait_timeout).await
    }
    #[tool(name = "run", output_schema = schema_for_output::<BatchOutput<output::RunOutput<'static>>>())]
    async fn script_run(
        &self,
        Parameters(request): Parameters<ScriptRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        let separate_output = self.output_mode.map(OutputMode::separate_output);
        match script::parse(&request.script, separate_output) {
            Ok(parsed) => {
                batch::run_timed(
                    &self.settings,
                    &self.backend,
                    parsed.commands,
                    parsed.timeouts,
                )
                .await
            }
            Err(error) => Ok(batch::input_error(format!("{error:#}"))),
        }
    }
    #[tool(name = "view", output_schema = schema_for_output::<BatchOutput<output::ViewOutput<'static>>>())]
    async fn view(
        &self,
        Parameters(request): Parameters<ViewRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        batch::run_timed(
            &self.settings,
            &self.backend,
            request.queries,
            request.wait_timeout,
        )
        .await
    }
}

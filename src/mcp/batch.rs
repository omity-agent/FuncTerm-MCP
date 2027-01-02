use super::{
    McpServer,
    arguments::NewTabOptions,
    collection,
    operations::{BatchContext, Operation},
    output,
};
use crate::runtime::client::DaemonClient;
use crate::runtime::protocol::{Failure, Payload, RuntimeFailure};
use anyhow::Context as _;
use core::time::Duration;
use rmcp::{
    ErrorData,
    model::{CallToolResult, ContentBlock},
};
use std::{collections::HashSet, time::Instant};
type Response = Result<CallToolResult, ErrorData>;
impl McpServer {
    pub(super) async fn new_tabs(&self, entries: Vec<NewTabOptions>) -> Response {
        if let Err(message) = validate(&entries) {
            return Ok(input_error(message));
        }
        collection::tabs(self.dispatch_batch(entries, Duration::ZERO).await?)
    }
    pub(super) async fn run_timed<T>(
        &self,
        entries: Vec<T>,
        timeouts: impl IntoIterator<Item = f64>,
    ) -> Response
    where
        T: Operation,
    {
        let budget = match self.settings.mcp.wait_timeout.resolve(timeouts) {
            Ok(duration) => duration,
            Err(error) => return Ok(input_error(format!("{error:#}"))),
        };
        if let Err(message) = validate(&entries) {
            return Ok(input_error(message));
        }
        let results = self
            .dispatch_batch(entries, budget)
            .await?
            .into_iter()
            .map(|result| result.and_then(output::present))
            .collect::<Vec<_>>();
        if results.iter().any(|entry| {
            entry
                .as_ref()
                .is_ok_and(|output| output.document.has_images())
        }) {
            return crate::runtime::protocol::time_consumption::blocking(move || {
                Ok(collection::combine(results))
            })
            .await
            .map_err(super::internal_error)?;
        }
        collection::combine(results)
    }
    async fn dispatch_batch<T>(
        &self,
        entries: Vec<T>,
        budget: Duration,
    ) -> Result<Vec<anyhow::Result<Payload>>, ErrorData>
    where
        T: Operation,
    {
        let context = BatchContext::new(&self.settings);
        let requests = entries
            .into_iter()
            .map(|entry| entry.prepare(&context))
            .collect::<Vec<_>>();
        let mut first = if self.dispatcher.is_none() && requests.iter().any(Result::is_ok) {
            Some(
                DaemonClient::connect_or_start(&self.settings)
                    .await
                    .context(RuntimeFailure::Connect)
                    .map_err(super::internal_error)?,
            )
        } else {
            None
        };
        let started = Instant::now();
        let operations = requests.into_iter().map(|request| {
            let client = if request.is_ok() { first.take() } else { None };
            async move {
                let prepare = request?;
                let value = || prepare(budget.saturating_sub(started.elapsed()));
                if let Some(dispatcher) = self.dispatcher.as_ref() {
                    dispatcher
                        .execute(value())
                        .await
                        .map_err(Failure::into_error)
                } else {
                    let mut connection = match client {
                        Some(initial) => initial,
                        None => DaemonClient::connect(&self.settings)
                            .await
                            .context(RuntimeFailure::Connect)?,
                    };
                    connection.call(value()).await
                }
            }
        });
        Ok(futures_util::future::join_all(operations).await)
    }
}
pub(super) fn input_error(message: String) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}
fn validate<T>(entries: &[T]) -> Result<(), String>
where
    T: Operation,
{
    if entries.is_empty() {
        return Err(format!(
            "{} must contain at least one item",
            T::LIST_PARAMETER
        ));
    }
    let mut tab_ids = HashSet::new();
    for entry in entries {
        if let Some(tab_id) = entry.tab_id()
            && !tab_ids.insert(tab_id)
        {
            return Err(format!("batch contains duplicate tab_id: {tab_id}"));
        }
    }
    Ok(())
}

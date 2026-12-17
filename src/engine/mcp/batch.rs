use super::{collection, invocation::Backend, operations::Operation};
use crate::foundation::config::{Settings, WaitTimeoutSettings};
use core::time::Duration;
use rmcp::{
    ErrorData,
    model::{CallToolResult, ContentBlock, JsonObject},
};
impl WaitTimeoutSettings {
    pub(super) fn apply_schema(self, schema: &mut JsonObject) {
        schema.insert("default".to_owned(), self.default_within_limits().into());
        schema.insert("minimum".to_owned(), self.minimum.into());
        if let Some(maximum) = self.maximum {
            schema.insert("maximum".to_owned(), maximum.into());
        } else {
            schema.remove("maximum");
        }
    }
}
use std::{collections::HashSet, time::Instant};
pub(super) async fn run_timed<T>(
    settings: &Settings,
    backend: &Backend,
    entries: Vec<T>,
    timeouts: impl IntoIterator<Item = f64>,
) -> Result<CallToolResult, ErrorData>
where
    T: Operation,
{
    match settings.mcp.wait_timeout.resolve(timeouts) {
        Ok(budget) => run(settings, backend, entries, budget).await,
        Err(error) => Ok(input_error(format!("{error:#}"))),
    }
}
pub(super) async fn run<T>(
    settings: &Settings,
    backend: &Backend,
    entries: Vec<T>,
    budget: Duration,
) -> Result<CallToolResult, ErrorData>
where
    T: Operation,
{
    if let Err(message) = validate(&entries) {
        return Ok(input_error(message));
    }
    let requests = entries
        .into_iter()
        .map(|entry| entry.request(settings, budget))
        .collect::<Vec<_>>();
    if requests.iter().all(Result::is_err) {
        return collection::combine(
            requests
                .into_iter()
                .filter_map(Result::err)
                .map(Err)
                .collect(),
        );
    }
    let mut prepared = backend
        .prepare(settings)
        .await
        .map_err(super::internal_error)?;
    let started = Instant::now();
    let operations = requests.into_iter().map(|request| {
        let dispatched = request.map(|value| prepared.dispatch(settings, value, started));
        async move { T::output(dispatched?.await?) }
    });
    let results = futures_util::future::join_all(operations).await;
    if results.iter().any(|entry| {
        entry
            .as_ref()
            .is_ok_and(|output| !output.document.images.is_empty())
    }) {
        let collector = crate::runtime::protocol::time_consumption::current();
        return tokio::task::spawn_blocking(move || {
            crate::runtime::protocol::time_consumption::blocking(collector, || {
                Ok(collection::combine(results))
            })
        })
        .await
        .map_err(super::internal_error)?
        .map_err(super::internal_error)?;
    }
    collection::combine(results)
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

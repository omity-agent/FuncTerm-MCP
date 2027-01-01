use super::{internal_error, output::EntryOutput};
use crate::runtime::protocol::{RequestRejected, format::Document};
use rmcp::{
    ErrorData,
    model::{CallToolResult, ContentBlock},
    serde_json::Value,
};
use serde::Serialize;
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub(super) struct BatchOutput<T> {
    results: Vec<EntryResult<T>>,
}
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub(super) enum EntryResult<T> {
    Success { result: T },
    Failure { error: String },
}
pub(super) fn combine(
    entries: Vec<anyhow::Result<EntryOutput>>,
) -> Result<CallToolResult, ErrorData> {
    let count = entries.len();
    let mut results = Vec::with_capacity(count);
    let mut content = Vec::with_capacity(count);
    let mut failed = false;
    for (index, entry) in entries.into_iter().enumerate() {
        let (mut document, result) = match entry {
            Ok(output) => (output.document, output.value),
            Err(error) => {
                let RequestRejected(message) = error.downcast().map_err(internal_error)?;
                failed = true;
                (
                    Document::plain(message.clone()),
                    rmcp::serde_json::to_value(EntryResult::<Value>::Failure { error: message })
                        .map_err(internal_error)?,
                )
            }
        };
        if index + 1 < count && !document.text.ends_with('\n') {
            document.text.push('\n');
        }
        if document.has_images() {
            for (part, (mut text, image)) in document.segments().enumerate() {
                if part > 0 {
                    text = text
                        .strip_prefix("\r\n")
                        .or_else(|| text.strip_prefix('\n'))
                        .unwrap_or(text);
                }
                if image.is_some() {
                    text = text
                        .strip_suffix("\r\n")
                        .or_else(|| text.strip_suffix('\n'))
                        .unwrap_or(text);
                }
                if !text.is_empty() {
                    content.push(ContentBlock::text(text));
                }
                if let Some(picture) = image {
                    let encoded = picture.raster.png().map_err(internal_error)?;
                    content.push(ContentBlock::image(encoded, "image/png"));
                }
            }
        } else {
            content.push(ContentBlock::text(document.text));
        }
        results.push(result);
    }
    let structured = Value::Object(rmcp::model::JsonObject::from_iter([(
        "results".to_owned(),
        Value::Array(results),
    )]));
    let mut combined = CallToolResult::success(content);
    combined.structured_content = Some(structured);
    combined.is_error = Some(failed);
    Ok(combined)
}

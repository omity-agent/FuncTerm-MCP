use super::{internal_error, output::EntryOutput};
use crate::runtime::protocol::RequestRejected;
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
        let (mut text, images, result) = match entry {
            Ok(output) => (output.document.text, output.document.images, output.value),
            Err(error) => {
                let RequestRejected(message) = error.downcast().map_err(internal_error)?;
                failed = true;
                (
                    message.clone(),
                    Vec::new(),
                    rmcp::serde_json::to_value(EntryResult::<Value>::Failure { error: message })
                        .map_err(internal_error)?,
                )
            }
        };
        if index + 1 < count && !text.ends_with('\n') {
            text.push('\n');
        }
        if images.is_empty() {
            content.push(ContentBlock::text(text));
        } else {
            let mut start = 0;
            for image in images {
                if start < image.offset {
                    content.push(ContentBlock::text(text.get(start..image.offset).unwrap()));
                }
                let encoded = image.picture.raster.png().map_err(internal_error)?;
                content.push(ContentBlock::image(encoded, "image/png"));
                start = image.next_text_offset();
            }
            content.push(ContentBlock::text(text.get(start..).unwrap()));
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

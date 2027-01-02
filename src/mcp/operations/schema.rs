use crate::foundation::config::{ToolDescription, WaitTimeoutSettings};
use alloc::{borrow::Cow, collections::BTreeMap, sync::Arc};
use anyhow::{Context as _, Result, bail};
use rmcp::{
    model::{JsonObject, Tool},
    serde_json::Value,
};
use schemars::{
    Schema,
    transform::{RecursiveTransform, RestrictFormats, Transform as _},
};
pub(super) fn apply(
    tool: &mut Tool,
    description: &ToolDescription,
    list_parameter: Option<&str>,
    hidden_item: Option<&str>,
    timing: WaitTimeoutSettings,
) -> Result<()> {
    let name = tool.name.as_ref();
    let text = &description.description;
    tool.description = (!text.is_empty()).then(|| Cow::Owned(text.clone()));
    let parameters = if list_parameter.is_some() {
        &description.parameters
    } else {
        &description.single_parameter
    };
    let mut input_schema = tool.input_schema.as_ref().clone();
    let properties = input_schema
        .get_mut("properties")
        .and_then(Value::as_object_mut)
        .with_context(|| format!("MCP tool {name} input schema has no properties object"))?;
    apply_parameters(name, properties, parameters, None)?;
    if let Some(timeout) = properties.get_mut("wait_timeout") {
        let schema = timeout
            .as_object_mut()
            .with_context(|| format!("MCP tool {name} wait_timeout schema is not an object"))?;
        timing.apply_schema(schema);
    }
    if let Some(parameter) = list_parameter {
        let item_properties = properties
            .get_mut(parameter)
            .and_then(|schema| schema.pointer_mut("/items/properties"))
            .and_then(Value::as_object_mut)
            .with_context(|| {
                format!("MCP tool {name} {parameter} item schema has no properties object")
            })?;
        apply_parameters(
            &format!("{name}.{parameter}"),
            item_properties,
            &description.items,
            hidden_item,
        )?;
    }
    tool.input_schema = normalize_schema(input_schema, true)?;
    tool.output_schema = tool
        .output_schema
        .as_deref()
        .cloned()
        .map(|schema| normalize_schema(schema, false))
        .transpose()?;
    Ok(())
}
fn normalize_schema(schema: JsonObject, input: bool) -> Result<Arc<JsonObject>> {
    let mut normalized = Schema::from(schema);
    RestrictFormats::default().transform(&mut normalized);
    if input {
        RecursiveTransform(require_properties).transform(&mut normalized);
    }
    let Value::Object(object) = normalized.to_value() else {
        bail!("MCP tool schema is not an object");
    };
    Ok(Arc::new(object))
}
fn require_properties(schema: &mut Schema) {
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        let required = properties
            .keys()
            .filter(|name| {
                !matches!(
                    name.as_str(),
                    "wait_timeout" | "target_device" | "starting_shell"
                )
            })
            .cloned()
            .map(Value::String)
            .collect();
        schema.insert("required".to_owned(), Value::Array(required));
    }
}
fn apply_parameters(
    name: &str,
    properties: &mut JsonObject,
    descriptions: &BTreeMap<String, String>,
    hidden: Option<&str>,
) -> Result<()> {
    for key in descriptions.keys() {
        if Some(key.as_str()) != hidden && !properties.contains_key(key) {
            bail!("MCP tool {name} has an unknown parameter {key}");
        }
    }
    for (key, value) in properties {
        let description = descriptions.get(key).with_context(|| {
            format!("MCP tool {name} has no description configuration for parameter {key}")
        })?;
        let schema = value
            .as_object_mut()
            .with_context(|| format!("MCP tool {name} parameter {key} has an invalid schema"))?;
        set_description(schema, description);
    }
    Ok(())
}
fn set_description(parameter: &mut rmcp::serde_json::Map<String, Value>, description: &str) {
    if description.is_empty() {
        parameter.remove("description");
    } else {
        parameter.insert(
            "description".to_owned(),
            Value::String(description.to_owned()),
        );
    }
}
impl WaitTimeoutSettings {
    fn apply_schema(self, schema: &mut JsonObject) {
        schema.insert("default".to_owned(), self.default_within_limits().into());
        schema.insert("minimum".to_owned(), self.minimum.into());
        if let Some(maximum) = self.maximum {
            schema.insert("maximum".to_owned(), maximum.into());
        } else {
            schema.remove("maximum");
        }
    }
}

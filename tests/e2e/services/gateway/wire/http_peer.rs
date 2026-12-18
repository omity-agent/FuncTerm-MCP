use super::{
    assert_field, initialize_params, initialized_notification, request_message, tool_arguments,
};
use crate::support::TestGuard;
use core::time::Duration;
use reqwest::{
    Method, StatusCode,
    blocking::{Client, RequestBuilder, Response},
};
use rmcp::serde_json::{Value, json};
use sse_parse::SseParser;
use std::io::Read as _;
pub(in crate::e2e::services::gateway) struct HttpSession {
    client: Client,
    endpoint: String,
    version: String,
    session_id: String,
    sequence: u64,
}
impl HttpSession {
    pub(in crate::e2e::services::gateway) fn new(daemon: &TestGuard, version: &str) -> Self {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(40))
            .connect_timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let endpoint = format!("http://{}/mcp", daemon.http_address());
        let response = client
            .post(&endpoint)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .body(request_message("initialize", initialize_params(version), 0).to_string())
            .send()
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let session_id = response
            .headers()
            .get("Mcp-Session-Id")
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let initialized = decode(response, 0);
        assert_field(&initialized, "/result/protocolVersion", version);
        assert!(initialized.pointer("/result/capabilities/tools").is_some());
        let session = Self {
            client,
            endpoint,
            version: version.to_owned(),
            session_id,
            sequence: 0,
        };
        let notification = session
            .builder(Method::POST)
            .body(initialized_notification().to_string())
            .send()
            .unwrap();
        assert_eq!(notification.status(), StatusCode::ACCEPTED);
        assert!(notification.bytes().unwrap().is_empty());
        session
    }
    pub(super) fn builder(&self, method: Method) -> RequestBuilder {
        self.client
            .request(method, &self.endpoint)
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .header("Mcp-Session-Id", &self.session_id)
            .header("Mcp-Protocol-Version", &self.version)
    }
    pub(super) fn request(&mut self, method: &str, params: Value) -> Value {
        let _timer = crate::support::Timing::start(
            params.get("name").and_then(Value::as_str).unwrap_or(method),
        );
        self.sequence += 1;
        let message = request_message(method, params, self.sequence);
        let response = self
            .builder(Method::POST)
            .body(message.to_string())
            .send()
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        decode(response, self.sequence)
    }
    pub(in crate::e2e::services::gateway) fn call(
        &mut self,
        name: &str,
        arguments: Value,
    ) -> Value {
        self.request("tools/call", tool_arguments(name, arguments))
    }
}
fn decode(mut response: Response, id: u64) -> Value {
    let event_stream = response
        .headers()
        .get("Content-Type")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/event-stream");
    if !event_stream {
        let message: Value = rmcp::serde_json::from_str(&response.text().unwrap()).unwrap();
        assert_eq!(message.get("id"), Some(&json!(id)));
        return message;
    }
    let mut parser = SseParser::new();
    let mut buffer = [0_u8; 8192];
    loop {
        while let Some(event) = parser.next_event() {
            let message: Value = rmcp::serde_json::from_str(&event.data).unwrap();
            if message.get("id") == Some(&json!(id)) {
                return message;
            }
        }
        let length = response.read(&mut buffer).unwrap();
        assert!(
            length > 0,
            "SSE stream ended without JSON-RPC response {id}"
        );
        parser.feed(buffer.get(..length).unwrap());
    }
}

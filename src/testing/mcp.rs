//! Calls to the MCP endpoint as a client makes them, with a token of its own.

use laravel::Application;
use laravel::testing::{MakesHttpRequests, TestResponse};
use laravel_rust_mcp_access::{Access, McpHolder, NewToken, issue};
use serde_json::{Value, json};

use crate::mcp::Area;

/// A new MCP token of `holder` for these areas, in plain text.
pub async fn mcp_token(
    holder: &impl McpHolder<Area = Area>,
    areas: &[Area],
    read_only: bool,
) -> laravel::Result<String> {
    let new = NewToken {
        name: "Laptop".to_owned(),
        access: if read_only { Access::Read } else { Access::ReadWrite },
        areas: areas.to_vec(),
        expires_in_days: None,
    };

    Ok(issue(holder, new).await?.plain_text_token.expose().to_owned())
}

/// A JSON-RPC request to `/mcp` with the token, as a client of MCP 2026-07-28 sends it: its version and capabilities
/// in `_meta`, the version, method and tool mirrored in headers.
pub async fn mcp(app: &Application, token: &str, method: &str, params: Value) -> TestResponse {
    request(app, token, Headers::default(), method, params).await
}

/// [`mcp`] with `host` as the name the client reached the server under.
pub async fn mcp_at(app: &Application, host: &str, token: &str, method: &str, params: Value) -> TestResponse {
    let headers = Headers {
        host: Some(host),
        ..Headers::default()
    };
    request(app, token, headers, method, params).await
}

/// What the tool answers with these arguments: its `result`, such as `structuredContent` and `isError`.
///
/// # Panics
///
/// When the request itself fails, such as for an unknown tool.
pub async fn mcp_call(app: &Application, token: &str, tool: &str, arguments: Value) -> Value {
    call(app, token, Headers::default(), tool, arguments).await
}

/// [`mcp_call`] from a client that asks for this language, as a service account, which has none of its own, gets
/// its answers in.
///
/// # Panics
///
/// When the request itself fails, such as for an unknown tool.
pub async fn mcp_call_in(app: &Application, token: &str, language: &str, tool: &str, arguments: Value) -> Value {
    let headers = Headers {
        language: Some(language),
        ..Headers::default()
    };
    call(app, token, headers, tool, arguments).await
}

/// What a client sends beyond its token, when it sends it.
#[derive(Clone, Copy, Default)]
struct Headers<'a> {
    host: Option<&'a str>,
    language: Option<&'a str>,
}

async fn call(app: &Application, token: &str, headers: Headers<'_>, tool: &str, arguments: Value) -> Value {
    let response = request(
        app,
        token,
        headers,
        "tools/call",
        json!({ "name": tool, "arguments": arguments }),
    )
    .await;
    response.assert_ok();
    let answer = response.json();
    assert!(answer.get("error").is_none(), "{tool}: {answer}");

    answer["result"].clone()
}

async fn request(
    app: &Application,
    token: &str,
    headers: Headers<'_>,
    method: &str,
    mut params: Value,
) -> TestResponse {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let mut request = app
        .post("/mcp")
        .header("authorization", format!("Bearer {token}"))
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", method);
    if let Some(tool) = params["name"].as_str() {
        request = request.header("mcp-name", tool);
    }
    if let Some(host) = headers.host {
        request = request.header("host", host);
    }
    if let Some(language) = headers.language {
        request = request.header("accept-language", language);
    }

    request
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
        .await
}

/// The names of the tools the token sees.
pub async fn mcp_tools(app: &Application, token: &str) -> Vec<String> {
    tool_names(&mcp(app, token, "tools/list", json!({})).await)
}

/// [`mcp_tools`] at `host`.
pub async fn mcp_tools_at(app: &Application, host: &str, token: &str) -> Vec<String> {
    tool_names(&mcp_at(app, host, token, "tools/list", json!({})).await)
}

fn tool_names(listed: &TestResponse) -> Vec<String> {
    let response = listed.json();

    response["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

// Copyright (c) Vitaly Golik (mjojo)

//! Embedded Model Context Protocol (MCP) JSON-RPC 2.0 server (`feature = "mcp"`).
//!
//! Exposes a [`AgentHost`] over newline-delimited JSON-RPC 2.0 (stdio, arbitrary streams,
//! or a non-blocking TCP bridge [`McpTcpBridge`] for live desktop windows).

use crate::driver::{AgentHost, TimeTravelCmd};
use crate::error::AgentError;
use crate::tree::TargetSelector;
use hey_core::Modifiers;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::mpsc;
use std::time::Duration;

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// Encodes `bytes` as standard RFC 4648 Base64 (used for `image/png` MCP tool/resource payloads).
pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TABLE[((triple >> 18) & 0x3F) as usize]));
        out.push(char::from(TABLE[((triple >> 12) & 0x3F) as usize]));
        if chunk.len() > 1 {
            out.push(char::from(TABLE[((triple >> 6) & 0x3F) as usize]));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(char::from(TABLE[(triple & 0x3F) as usize]));
        } else {
            out.push('=');
        }
    }
    out
}

/// Embedded Model Context Protocol (MCP) JSON-RPC 2.0 server.
#[derive(Clone, Debug)]
pub struct McpServer {
    name: String,
    version: String,
}

impl Default for McpServer {
    fn default() -> Self {
        Self::new("hey-agent", env!("CARGO_PKG_VERSION"))
    }
}

impl McpServer {
    /// Creates an MCP server advertising `name` and `version`.
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self { name: name.into(), version: version.into() }
    }

    /// Processes a single JSON-RPC 2.0 line against `host`.
    ///
    /// Returns `Some(response_json)` for requests and parse errors, or `None` for notifications
    /// and blank lines.
    pub fn handle_line(&self, host: &mut dyn AgentHost, line: &str) -> Option<String> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                return Some(rpc_error(Value::Null, -32700, &format!("parse error: {e}")).to_string());
            }
        };
        self.handle_value(host, &req).map(|v| v.to_string())
    }

    /// Processes a parsed JSON-RPC 2.0 object against `host`.
    pub fn handle_value(&self, host: &mut dyn AgentHost, req: &Value) -> Option<Value> {
        let has_id = req.get("id").is_some();
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let Some(method) = req.get("method").and_then(Value::as_str) else {
            return has_id.then(|| rpc_error(id, -32600, "missing `method` string"));
        };
        // Notifications (no `id` field) do not receive a JSON-RPC response.
        if !has_id {
            return None;
        }
        let params = req.get("params").unwrap_or(&Value::Null);
        match method {
            "initialize" => Some(rpc_ok(
                id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {},
                        "resources": {}
                    },
                    "serverInfo": {
                        "name": self.name,
                        "version": self.version,
                    }
                }),
            )),
            "ping" => Some(rpc_ok(id, json!({}))),
            "tools/list" => Some(rpc_ok(id, json!({ "tools": Self::tool_schemas(host) }))),
            "tools/call" => Some(self.call_tool(host, id, params)),
            "resources/list" => Some(rpc_ok(
                id,
                json!({
                    "resources": [
                        {
                            "uri": "ui://tree",
                            "name": "Semantic UI Tree",
                            "description": "Compact semantic and accessibility tree of the current Hey UI frame",
                            "mimeType": "text/plain"
                        },
                        {
                            "uri": "ui://audit",
                            "name": "Accessibility & Layout Audit",
                            "description": "Live WCAG target/name/focus-order and layout clipping/overlap findings",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "ui://screenshot.png",
                            "name": "Deterministic Frame Screenshot",
                            "description": "Byte-deterministic CPU-rendered PNG of the current UI frame",
                            "mimeType": "image/png"
                        }
                    ]
                }),
            )),
            "resources/read" => Some(self.read_resource(host, id, params)),
            _ => Some(rpc_error(id, -32601, &format!("method not found: {method}"))),
        }
    }

    /// Serves newline-delimited JSON-RPC 2.0 requests from `reader` into `writer` until EOF.
    pub fn serve_io(&self, host: &mut dyn AgentHost, mut reader: impl BufRead, mut writer: impl Write) -> Result<(), AgentError> {
        let mut line = String::new();
        loop {
            line.clear();
            let n = reader.read_line(&mut line)?;
            if n == 0 {
                break;
            }
            if let Some(resp) = self.handle_line(host, &line) {
                writeln!(writer, "{resp}")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    /// Serves MCP over process `stdin` / `stdout` until EOF.
    pub fn serve_stdio(&self, host: &mut dyn AgentHost) -> Result<(), AgentError> {
        let stdin = std::io::stdin();
        let stdout = std::io::stdout();
        let reader = stdin.lock();
        let writer = stdout.lock();
        self.serve_io(host, reader, writer)
    }

    fn tool_schemas(host: &dyn AgentHost) -> Vec<Value> {
        let actions: Vec<Value> = host.list_actions().into_iter().map(|(n, d)| json!({ "name": n, "description": d })).collect();
        vec![
            json!({
                "name": "inspect_tree",
                "description": "Returns the compressed semantic UI tree with keys, roles, labels, bounds, and supported actions.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": {
                            "type": "string",
                            "enum": ["compact", "json"],
                            "description": "Output format (`compact` saves tokens; `json` returns full node objects)."
                        }
                    }
                }
            }),
            json!({
                "name": "click",
                "description": "Deterministically clicks the centre of a widget resolved by key, label, role:Role:Label, or a11y:id.",
                "inputSchema": {
                    "type": "object",
                    "required": ["target"],
                    "properties": {
                        "target": { "type": "string", "description": "Selector such as `inc`, `key:submit`, `label:Save`, or `a11y:4`." }
                    }
                }
            }),
            json!({
                "name": "type_text",
                "description": "Focuses an optional target widget, enters Unicode text, and optionally presses Enter.",
                "inputSchema": {
                    "type": "object",
                    "required": ["text"],
                    "properties": {
                        "target": { "type": "string", "description": "Optional selector of the input widget to click first." },
                        "text": { "type": "string", "description": "Text to insert." },
                        "submit": { "type": "boolean", "description": "Press Enter after typing." }
                    }
                }
            }),
            json!({
                "name": "press_key",
                "description": "Sends a keyboard KeyDown + KeyUp pair with optional modifiers.",
                "inputSchema": {
                    "type": "object",
                    "required": ["code"],
                    "properties": {
                        "code": { "type": "string", "description": "Key name such as `Enter`, `Tab`, `Escape`, `Backspace`, `ArrowDown`." },
                        "ctrl": { "type": "boolean" },
                        "shift": { "type": "boolean" },
                        "alt": { "type": "boolean" },
                        "logo": { "type": "boolean" }
                    }
                }
            }),
            json!({
                "name": "dispatch_action",
                "description": "Dispatches a registered MVU domain action directly into the runtime.",
                "availableActions": actions,
                "inputSchema": {
                    "type": "object",
                    "required": ["action"],
                    "properties": {
                        "action": { "type": "string" },
                        "payload": { "type": "object" }
                    }
                }
            }),
            json!({
                "name": "render_png",
                "description": "Renders the current UI headlessly via the byte-deterministic CPU renderer and returns base64 PNG + FNV-1a hash.",
                "inputSchema": { "type": "object", "properties": {} }
            }),
            json!({
                "name": "audit_a11y",
                "description": "Runs WCAG accessibility checks (names, 24px target size, keyboard focus, focus order) and layout overlap/clip lints.",
                "inputSchema": { "type": "object", "properties": {} }
            }),
            json!({
                "name": "time_travel",
                "description": "Navigates MVU snapshot history (`step`, `back`, `forward`, `start`, `live`) without re-running side effects.",
                "inputSchema": {
                    "type": "object",
                    "required": ["mode"],
                    "properties": {
                        "mode": { "type": "string", "enum": ["step", "back", "forward", "start", "live"] },
                        "index": { "type": "integer", "minimum": 0 }
                    }
                }
            }),
            json!({
                "name": "a2ui_stream",
                "description": "Streams A2UI JSONL deltas (begin/block/text/row/data/gate/end/remove) into the app's generative surface. Chunks may split lines; gated actions wait for the user's approval.",
                "inputSchema": {
                    "type": "object",
                    "required": ["jsonl"],
                    "properties": { "jsonl": { "type": "string" } }
                }
            }),
        ]
    }

    fn call_tool(&self, host: &mut dyn AgentHost, id: Value, params: &Value) -> Value {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return rpc_error(id, -32602, "missing tool `name`");
        };
        let args = params.get("arguments").unwrap_or(&Value::Null);
        match name {
            "inspect_tree" => {
                let tree = host.inspect_tree();
                let fmt = args.get("format").and_then(Value::as_str).unwrap_or("compact");
                let text = if fmt == "json" { tree.to_json().to_string() } else { tree.to_compact_text() };
                tool_text_ok(id, &text)
            }
            "click" => {
                let Some(raw) = args.get("target").and_then(Value::as_str) else {
                    return tool_err(id, "missing required string argument `target`");
                };
                match TargetSelector::parse(raw).and_then(|sel| host.click(&sel)) {
                    Ok(node) => tool_text_ok(
                        id,
                        &format!("Clicked {:?} (a11y={}, center={:.1},{:.1})", node.label, node.a11y_id, node.center().x, node.center().y),
                    ),
                    Err(e) => tool_err(id, &e.to_string()),
                }
            }
            "type_text" => {
                let Some(text) = args.get("text").and_then(Value::as_str) else {
                    return tool_err(id, "missing required string argument `text`");
                };
                let submit = args.get("submit").and_then(Value::as_bool).unwrap_or(false);
                let sel = match args.get("target").and_then(Value::as_str) {
                    Some(s) => match TargetSelector::parse(s) {
                        Ok(parsed) => Some(parsed),
                        Err(e) => return tool_err(id, &e.to_string()),
                    },
                    None => None,
                };
                match host.type_text(sel.as_ref(), text, submit) {
                    Ok(()) => tool_text_ok(id, &format!("Typed {} char(s) (submit={submit})", text.chars().count())),
                    Err(e) => tool_err(id, &e.to_string()),
                }
            }
            "press_key" => {
                let Some(code) = args.get("code").and_then(Value::as_str) else {
                    return tool_err(id, "missing required string argument `code`");
                };
                let mods = Modifiers {
                    ctrl: args.get("ctrl").and_then(Value::as_bool).unwrap_or(false),
                    shift: args.get("shift").and_then(Value::as_bool).unwrap_or(false),
                    alt: args.get("alt").and_then(Value::as_bool).unwrap_or(false),
                    logo: args.get("logo").and_then(Value::as_bool).unwrap_or(false),
                };
                let handled = host.press_key(code, mods);
                tool_text_ok(id, &format!("Pressed `{code}` (handled={handled})"))
            }
            "dispatch_action" => {
                let Some(action) = args.get("action").and_then(Value::as_str) else {
                    return tool_err(id, "missing required string argument `action`");
                };
                let payload = args.get("payload").unwrap_or(&Value::Null);
                match host.dispatch_action(action, payload) {
                    Ok(()) => tool_text_ok(id, &format!("Dispatched action `{action}`")),
                    Err(e) => tool_err(id, &e.to_string()),
                }
            }
            "a2ui_stream" => {
                let Some(jsonl) = args.get("jsonl").and_then(Value::as_str) else {
                    return tool_err(id, "missing required string argument `jsonl`");
                };
                match host.dispatch_action(crate::stream::A2UI_ACTION, &json!({ "jsonl": jsonl })) {
                    Ok(()) => tool_text_ok(id, &format!("Streamed {} byte(s) of A2UI", jsonl.len())),
                    Err(e) => tool_err(id, &e.to_string()),
                }
            }
            "render_png" => {
                let cap = host.render_png();
                let b64 = encode_base64(&cap.png);
                rpc_ok(
                    id,
                    json!({
                        "isError": false,
                        "content": [
                            {
                                "type": "image",
                                "data": b64,
                                "mimeType": "image/png"
                            },
                            {
                                "type": "text",
                                "text": format!("{}x{} px, frame_hash={:016x}, bytes={}", cap.width, cap.height, cap.frame_hash, cap.png.len())
                            }
                        ]
                    }),
                )
            }
            "audit_a11y" => {
                let report = host.audit_a11y();
                tool_text_ok(id, &report.to_json().to_string())
            }
            "time_travel" => {
                let Some(mode) = args.get("mode").and_then(Value::as_str) else {
                    return tool_err(id, "missing required string argument `mode`");
                };
                let cmd = match mode {
                    "step" => {
                        let Some(idx) = args.get("index").and_then(Value::as_u64) else {
                            return tool_err(id, "`mode: \"step\"` requires non-negative integer `index`");
                        };
                        TimeTravelCmd::Step(idx as usize)
                    }
                    "back" => TimeTravelCmd::Back,
                    "forward" => TimeTravelCmd::Forward,
                    "start" => TimeTravelCmd::Start,
                    "live" => TimeTravelCmd::Live,
                    other => return tool_err(id, &format!("unknown time_travel mode `{other}`")),
                };
                match host.time_travel(cmd) {
                    Ok((cursor, len)) => tool_text_ok(id, &format!("Time-travel cursor={cursor}/{len}")),
                    Err(e) => tool_err(id, &e.to_string()),
                }
            }
            other => rpc_error(id, -32602, &format!("unknown tool: {other}")),
        }
    }

    fn read_resource(&self, host: &mut dyn AgentHost, id: Value, params: &Value) -> Value {
        let Some(uri) = params.get("uri").and_then(Value::as_str) else {
            return rpc_error(id, -32602, "missing resource `uri`");
        };
        match uri {
            "ui://tree" => {
                let text = host.inspect_tree().to_compact_text();
                rpc_ok(
                    id,
                    json!({
                        "contents": [{ "uri": uri, "mimeType": "text/plain", "text": text }]
                    }),
                )
            }
            "ui://audit" => {
                let report = host.audit_a11y().to_json().to_string();
                rpc_ok(
                    id,
                    json!({
                        "contents": [{ "uri": uri, "mimeType": "application/json", "text": report }]
                    }),
                )
            }
            "ui://screenshot.png" => {
                let cap = host.render_png();
                rpc_ok(
                    id,
                    json!({
                        "contents": [{ "uri": uri, "mimeType": "image/png", "blob": encode_base64(&cap.png) }]
                    }),
                )
            }
            _ => rpc_error(id, -32602, &format!("unknown resource uri: {uri}")),
        }
    }
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn tool_text_ok(id: Value, text: &str) -> Value {
    rpc_ok(
        id,
        json!({
            "isError": false,
            "content": [{ "type": "text", "text": text }]
        }),
    )
}

fn tool_err(id: Value, message: &str) -> Value {
    rpc_ok(
        id,
        json!({
            "isError": true,
            "content": [{ "type": "text", "text": message }]
        }),
    )
}

/// Non-blocking TCP bridge allowing external MCP clients to control a live UI-thread [`AgentHost`].
///
/// A background listener accepts connections on `127.0.0.1`, reads JSON-RPC lines, forwards them
/// over a channel, optionally invokes a wake callback (e.g. `MsgSender::request_redraw`), and waits
/// for the UI thread to call [`McpTcpBridge::poll`].
pub struct McpTcpBridge {
    addr: SocketAddr,
    rx: mpsc::Receiver<(String, mpsc::Sender<Option<String>>)>,
    server: McpServer,
}

impl McpTcpBridge {
    /// Binds a loopback TCP MCP listener (pass `"127.0.0.1:0"` for an OS-assigned port) and spawns
    /// a lightweight accept loop.
    pub fn bind(addr: &str, server: McpServer, on_request: Option<Box<dyn Fn() + Send + Sync>>) -> Result<Self, AgentError> {
        let listener = TcpListener::bind(addr)?;
        let local_addr = listener.local_addr()?;
        let (tx, rx) = mpsc::channel::<(String, mpsc::Sender<Option<String>>)>();

        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx = tx.clone();
                if let Ok(mut writer) = stream.try_clone() {
                    let reader = BufReader::new(stream);
                    for line in reader.lines().map_while(Result::ok) {
                        let (reply_tx, reply_rx) = mpsc::channel();
                        if tx.send((line, reply_tx)).is_err() {
                            return;
                        }
                        if let Some(cb) = &on_request {
                            cb();
                        }
                        match reply_rx.recv_timeout(Duration::from_secs(15)) {
                            Ok(Some(resp)) => {
                                if writeln!(writer, "{resp}").is_err() || writer.flush().is_err() {
                                    break;
                                }
                            }
                            Ok(None) => {}
                            Err(_) => break,
                        }
                    }
                }
            }
        });

        Ok(Self { addr: local_addr, rx, server })
    }

    /// Local socket address (`127.0.0.1:<port>`) the bridge is listening on.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Processes all pending MCP requests queued since the previous poll; returns the number handled.
    pub fn poll(&self, host: &mut dyn AgentHost) -> usize {
        let mut count = 0;
        while let Ok((line, reply_tx)) = self.rx.try_recv() {
            let resp = self.server.handle_line(host, &line);
            let _ = reply_tx.send(resp);
            count += 1;
        }
        count
    }
}

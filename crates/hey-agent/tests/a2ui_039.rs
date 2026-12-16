// Copyright (c) Vitaly Golik (mjojo)

//! End-to-end verification of the `0.3.9` streaming `A2UI` protocol: chunked JSONL decoding,
//! incremental multi-widget surfaces over MCP, the Human-in-the-Loop approval gate (pause,
//! diff preview, resume on confirmation, drop on rejection), two-way field binding and bounds.

use hey_agent::{
    A2uiDelta, A2uiSession, ActionRegistry, AgentHost, GateDecision, GenBlock, GenEvent, JsonlDecoder, McpServer, RuntimeAgent,
    TargetSelector, A2UI_ACTION, MAX_LINE_BYTES,
};
use hey_core::{Insets, Size};
use hey_layout::Style;
use hey_shell::{App, Command, Runtime};
use hey_widgets::View;
use serde_json::{json, Value};

const STREAM: &str = r#"{"type":"begin","card":"deploy","title":"Deploy plan","trust":{"confidence":0.9}}
{"type":"block","card":"deploy","block":{"type":"paragraph","text":""}}
{"type":"text","card":"deploy","block":0,"delta":"Rolling out "}
{"type":"text","card":"deploy","block":0,"delta":"0.3.9 to 2 clusters."}
{"type":"block","card":"deploy","block":{"type":"table","headers":["Cluster","Status"],"rows":[]}}
{"type":"row","card":"deploy","block":1,"cells":["eu-1","Healthy"]}
{"type":"row","card":"deploy","block":1,"cells":["eu-2","Healthy"]}
{"type":"block","card":"deploy","block":{"type":"text_field","field_id":"note","label":"Release note","value":""}}
{"type":"data","card":"deploy","field":"note","value":"Streaming A2UI"}
{"type":"gate","card":"deploy","action":"apply","summary":"Scale eu-1 and eu-2 to 0.3.9","before":"replicas: 2\nversion: 0.3.8\n","after":"replicas: 3\nversion: 0.3.9\n"}
{"type":"block","card":"deploy","block":{"type":"kv","label":"Result","value":"Applied"}}
{"type":"end","card":"deploy"}
"#;

#[derive(Debug, Default)]
struct Model {
    session: A2uiSession,
    decisions: Vec<GateDecision>,
}

#[derive(Clone, Debug)]
enum Msg {
    Chunk(String),
    Ui(GenEvent),
}

fn update(m: &mut Model, msg: Msg) -> Command<Msg> {
    match msg {
        Msg::Chunk(c) => {
            m.session.feed(&c);
        }
        Msg::Ui(ev) => m.decisions.extend(m.session.handle_event(&ev)),
    }
    Command::none()
}

fn view(m: &Model) -> Vec<View<Msg>> {
    vec![View::container("surface", Style::column().padding(Insets::all(12.0)).gap(8.0), m.session.views(Msg::Ui))]
}

fn runtime() -> Runtime<Model, Msg> {
    App::new(Model::default()).update(update).view(view).build().expect("runtime builds")
}

fn actions() -> ActionRegistry<Msg> {
    let mut a = ActionRegistry::new();
    a.register_with_payload(A2UI_ACTION, "Streams A2UI JSONL", |v| {
        v.get("jsonl").and_then(Value::as_str).map(|s| Msg::Chunk(s.to_owned())).ok_or_else(|| "missing `jsonl`".to_owned())
    });
    a
}

/// Streams `text` through the MCP `a2ui_stream` tool in chunks of `n` chars (token-like splits).
fn stream_over_mcp(host: &mut dyn AgentHost, server: &McpServer, text: &str, n: usize) {
    let chars: Vec<char> = text.chars().collect();
    for (i, chunk) in chars.chunks(n).enumerate() {
        let jsonl: String = chunk.iter().collect();
        let req = json!({ "jsonrpc": "2.0", "id": i, "method": "tools/call", "params": { "name": "a2ui_stream", "arguments": { "jsonl": jsonl } } });
        let reply = server.handle_value(host, &req).expect("reply");
        assert!(reply["result"]["isError"] != json!(true), "{reply}");
    }
}

fn tree(host: &mut dyn AgentHost) -> String {
    host.inspect_tree().to_compact_text()
}

#[test]
fn mcp_stream_builds_a_surface_pauses_at_the_gate_and_resumes_on_approval() {
    let mut rt = runtime();
    let acts = actions();
    let server = McpServer::new("a2ui", "0.3.9");
    {
        let mut host = RuntimeAgent::new(&mut rt, Size::new(640.0, 900.0)).with_actions(&acts);
        // Part of the stream: the surface is mid-build and marked as streaming.
        let cut = STREAM.find(r#"{"type":"block","card":"deploy","block":{"type":"text_field""#).unwrap();
        stream_over_mcp(&mut host, &server, &STREAM[..cut + 20], 7);
        let t = tree(&mut host);
        assert!(t.contains("Rolling out 0.3.9 to 2 clusters."), "{t}");
        assert!(t.contains("eu-2 | Healthy"), "{t}");
        assert!(t.contains("Streaming..."), "{t}");
        // The rest, still in small chunks.
        stream_over_mcp(&mut host, &server, &STREAM[cut + 20..], 5);
        let t = tree(&mut host);
        assert!(t.contains("Approval required: apply"), "{t}");
        assert!(t.contains("Diff"), "diff preview: {t}");
        assert!(!t.contains("Applied"), "held behind the gate: {t}");
    }
    assert_eq!(rt.model().session.held(), 2);
    assert_eq!(rt.model().session.deck().text_value("deploy", "note"), Some("Streaming A2UI"));
    assert!(rt.model().session.errors().next().is_none(), "{:?}", rt.model().session.errors().collect::<Vec<_>>());
    {
        let mut host = RuntimeAgent::new(&mut rt, Size::new(640.0, 900.0)).with_actions(&acts);
        host.click(&TargetSelector::parse("key:a2ui:gate:approve").unwrap()).expect("approve button");
        let t = tree(&mut host);
        assert!(t.contains("Result: Applied"), "{t}");
        assert!(!t.contains("Approval required"), "{t}");
        assert!(!t.contains("Streaming..."), "card ended: {t}");
    }
    let m = rt.model();
    assert_eq!(m.decisions, vec![GateDecision { card: "deploy".into(), action: "apply".into(), approved: true }]);
    assert_eq!(m.session.outbox(), [r#"{"action":"apply","approved":true,"card":"deploy","type":"gate_result"}"#.to_owned()]);
}

#[test]
fn rejection_drops_the_gated_cards_follow_up_only() {
    let mut s = A2uiSession::new();
    s.feed(STREAM);
    s.feed("{\"type\":\"begin\",\"card\":\"other\",\"title\":\"Other\"}\n");
    assert!(s.pending_gate().is_some());
    assert_eq!(s.held(), 3);
    let d = s.resolve_gate(false).unwrap();
    assert!(!d.approved);
    assert!(s.pending_gate().is_none());
    let deploy = s.deck().cards().iter().find(|c| c.id == "deploy").unwrap();
    assert_eq!(deploy.blocks.len(), 3, "the `Result` block was dropped");
    assert!(s.is_streaming("deploy"), "its `end` was dropped too");
    assert!(s.deck().cards().iter().any(|c| c.id == "other"), "other cards still stream in");
}

#[test]
fn user_edits_flow_back_to_the_agent() {
    let mut s = A2uiSession::new();
    s.feed(STREAM);
    s.handle_event(&GenEvent::FieldEdited { card_id: "deploy".into(), field_id: "note".into(), value: "Edited".into() });
    s.handle_event(&GenEvent::Action { card_id: "deploy".into(), action_id: "dry_run".into() });
    assert_eq!(s.deck().text_value("deploy", "note"), Some("Edited"));
    assert_eq!(
        s.drain_outbox(),
        vec![
            r#"{"card":"deploy","field":"note","type":"data","value":"Edited"}"#.to_owned(),
            r#"{"action":"dry_run","card":"deploy","type":"action"}"#.to_owned()
        ]
    );
    // Approval for a card without a pending gate is ignored.
    assert!(s.handle_event(&GenEvent::Approval { card_id: "nope".into(), approved: true }).is_none());
    assert!(s.pending_gate().is_some());
}

#[test]
fn decoder_reassembles_arbitrary_splits_and_bounds_lines() {
    let mut d = JsonlDecoder::new();
    let mut lines = Vec::new();
    for ch in STREAM.split_inclusive(|_| true) {
        lines.extend(d.push(ch).into_iter().map(Result::unwrap));
    }
    assert_eq!(lines.len(), 12);
    assert!(lines.iter().all(|l| A2uiDelta::from_json(l).is_ok()));
    // CRLF, blank lines and a final line without a newline.
    let got: Vec<String> = d.push("{\"a\":1}\r\n\r\n{\"b\"").into_iter().map(Result::unwrap).collect();
    assert_eq!(got, vec!["{\"a\":1}".to_owned()]);
    assert_eq!(d.pending(), "{\"b\"");
    assert!(d.push(":2}").is_empty());
    assert_eq!(d.finish().as_deref(), Some("{\"b\":2}"));
    // An over-long line is reported once and skipped up to its newline; the next line survives.
    let big = "x".repeat(MAX_LINE_BYTES / 2 + 1);
    assert!(d.push(&big).is_empty());
    let r = d.push(&big);
    assert!(r.len() == 1 && r[0].is_err());
    assert!(d.push(&big).is_empty(), "still skipping");
    let r: Vec<String> = d
        .push(
            "tail
{\"ok\":1}
",
        )
        .into_iter()
        .map(Result::unwrap)
        .collect();
    assert_eq!(r, vec!["{\"ok\":1}".to_owned()]);
}

#[test]
fn validation_rejects_bad_deltas_without_stopping_the_stream() {
    assert!(A2uiDelta::from_json(r#"{"type":"exec","card":"c"}"#).is_err());
    assert!(A2uiDelta::from_json(r#"{"type":"text","card":"c","block":999,"delta":"x"}"#).is_err());
    assert!(A2uiDelta::from_json(r#"{"type":"begin","card":"","title":"t"}"#).is_err());
    let mut s = A2uiSession::new();
    let n = s.feed(concat!(
        "{\"type\":\"begin\",\"card\":\"c\",\"title\":\"T\"}\n",
        "not json\n",
        "{\"type\":\"text\",\"card\":\"c\",\"block\":0,\"delta\":\"x\"}\n",
        "{\"type\":\"block\",\"card\":\"ghost\",\"block\":{\"type\":\"text\",\"text\":\"y\"}}\n",
        "{\"type\":\"block\",\"card\":\"c\",\"block\":{\"type\":\"text\",\"text\":\"ok\"}}\n",
    ));
    assert_eq!(n, 2);
    assert_eq!(s.errors().count(), 3, "{:?}", s.errors().collect::<Vec<_>>());
    assert_eq!(s.deck().cards()[0].blocks, vec![GenBlock::Paragraph { text: "ok".into() }]);
}

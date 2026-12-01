// Copyright (c) Vitaly Golik (mjojo)

//! End-to-end integration tests for `hey-agent` (Phase 14: MCP server, Generative UI, Self-Healing).

use hey_agent::{
    encode_base64, ActionRegistry, AgentHost, ConfidenceLevel, GenEvent, GenerativeDeck, HealStrategy, McpServer, McpTcpBridge,
    RuntimeAgent, SelfHealingRunner, SemanticRecording, TargetSelector, UiPatch,
};
use hey_core::{fnv1a, Callback, Entry, Insets, Key, MouseButton, Recording, Size, UiEvent};
use hey_layout::Style;
use hey_shell::{App, Command, Runtime, ShellApp};
use hey_style::Variant;
use hey_widgets::{Button, Label, TextInput, View};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;

#[derive(Clone, Debug, Default)]
struct DemoModel {
    count: i64,
    notes: Vec<String>,
    draft: String,
    draft_gen: u32,
}

#[derive(Clone, Debug)]
enum DemoMsg {
    Inc,
    Dec,
    DraftChanged(String),
    SubmitDraft,
    AddBonus(i64),
}

fn demo_update(m: &mut DemoModel, msg: DemoMsg) -> Command<DemoMsg> {
    match msg {
        DemoMsg::Inc => m.count += 1,
        DemoMsg::Dec => m.count -= 1,
        DemoMsg::DraftChanged(s) => m.draft = s,
        DemoMsg::SubmitDraft => {
            let trimmed = m.draft.trim().to_owned();
            if !trimmed.is_empty() {
                m.notes.push(trimmed);
                m.draft.clear();
                m.draft_gen += 1;
            }
        }
        DemoMsg::AddBonus(v) => m.count += v,
    }
    Command::none()
}

fn demo_view(m: &DemoModel) -> Vec<View<DemoMsg>> {
    let count = m.count;
    let notes_summary = format!("Notes: {}", m.notes.join(", "));
    let draft = m.draft.clone();
    vec![View::container(
        "root",
        Style::column().padding(Insets::all(20.0)).gap(12.0),
        vec![
            View::leaf("heading", count, move |ui, p| Label::add(ui, p, &format!("Count: {count}"))),
            View::container(
                "controls",
                Style::row().gap(10.0),
                vec![
                    View::leaf("dec", (), |ui, p| Button::add(ui, p, "Decrease", Variant::Secondary, Callback::new(|()| DemoMsg::Dec))),
                    View::leaf("inc", (), |ui, p| Button::add(ui, p, "Increase", Variant::Primary, Callback::new(|()| DemoMsg::Inc))),
                ],
            ),
            View::leaf("note-label", (), |ui, p| Label::add(ui, p, "New note")),
            View::leaf("note-input", m.draft_gen, move |ui, p| {
                TextInput::add_submit(ui, p, &draft, 220.0, Callback::new(DemoMsg::DraftChanged), Callback::new(|_| DemoMsg::SubmitDraft))
            }),
            View::leaf("notes-list", notes_summary.clone(), move |ui, p| Label::add(ui, p, &notes_summary)),
        ],
    )]
}

fn build_demo_runtime() -> Runtime<DemoModel, DemoMsg> {
    App::new(DemoModel::default()).time_travel().update(demo_update).view(demo_view).build().expect("demo runtime builds")
}

#[test]
fn mcp_end_to_end_workflow_without_screenshots_and_tcp_bridge() {
    let mut rt = build_demo_runtime();
    let mut actions = ActionRegistry::new();
    actions.register("increment", "Increments the counter by 1", || DemoMsg::Inc);
    actions.register_with_payload("add_bonus", "Adds `amount` to the counter", |v| {
        let n = v.get("amount").and_then(Value::as_i64).ok_or_else(|| "missing integer `amount`".to_owned())?;
        Ok(DemoMsg::AddBonus(n))
    });

    let server = McpServer::new("demo-mcp", "0.1.0");
    let vp = Size::new(480.0, 360.0);

    // 1. Initialize + tools/list + semantic walkthrough over handle_value.
    {
        let mut host = RuntimeAgent::new(&mut rt, vp).with_actions(&actions);

        let init = server
            .handle_value(&mut host, &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }))
            .expect("initialize reply");
        assert_eq!(init["result"]["serverInfo"]["name"], "demo-mcp");

        // Notifications return None.
        assert!(server.handle_value(&mut host, &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());

        let tools =
            server.handle_value(&mut host, &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).expect("tools/list reply");
        let tool_names: Vec<&str> = tools["result"]["tools"]
            .as_array()
            .expect("tools array")
            .iter()
            .filter_map(|t| t.get("name").and_then(Value::as_str))
            .collect();
        assert!(tool_names.contains(&"inspect_tree"));
        assert!(tool_names.contains(&"click"));
        assert!(tool_names.contains(&"audit_a11y"));
        assert!(tool_names.contains(&"time_travel"));

        // Inspect semantic tree without screenshots.
        let tree_resp = server
            .handle_value(
                &mut host,
                &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "inspect_tree", "arguments": {} } }),
            )
            .expect("inspect_tree reply");
        let compact = tree_resp["result"]["content"][0]["text"].as_str().expect("compact tree text");
        assert!(compact.contains("key=\"inc\""));
        assert!(compact.contains("\"Count: 0\""));

        // Click by key (`inc`) twice + click by label (`label:Decrease`) once -> count == 1.
        for target in ["inc", "key:inc", "label:Decrease"] {
            let r = server
                .handle_value(
                    &mut host,
                    &json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "click", "arguments": { "target": target } } }),
                )
                .expect("click reply");
            assert_eq!(r["result"]["isError"], false, "failed clicking {target}: {r}");
        }

        // Type into `note-input` and submit with Enter.
        let typed = server
            .handle_value(
                &mut host,
                &json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": { "name": "type_text", "arguments": { "target": "note-input", "text": "ship phase 14", "submit": true } }
                }),
            )
            .expect("type_text reply");
        assert_eq!(typed["result"]["isError"], false);

        // Dispatch domain action (`add_bonus` +10) -> count == 11.
        let dispatched = server
            .handle_value(
                &mut host,
                &json!({
                    "jsonrpc": "2.0",
                    "id": 6,
                    "method": "tools/call",
                    "params": { "name": "dispatch_action", "arguments": { "action": "add_bonus", "payload": { "amount": 10 } } }
                }),
            )
            .expect("dispatch_action reply");
        assert_eq!(dispatched["result"]["isError"], false);

        // Accessibility & layout audit passes cleanly.
        let audit_resp = server
            .handle_value(
                &mut host,
                &json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": "audit_a11y", "arguments": {} } }),
            )
            .expect("audit_a11y reply");
        let audit_json: Value =
            serde_json::from_str(audit_resp["result"]["content"][0]["text"].as_str().expect("audit json")).expect("valid json");
        assert_eq!(audit_json["layout_count"], 0);

        // Render PNG tool returns valid PNG magic bytes in base64 (`iVBORw0KGgo`).
        let png_resp = server
            .handle_value(
                &mut host,
                &json!({ "jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": { "name": "render_png", "arguments": {} } }),
            )
            .expect("render_png reply");
        let b64 = png_resp["result"]["content"][0]["data"].as_str().expect("base64 png");
        assert!(b64.starts_with(&encode_base64(&[0x89, b'P', b'N', b'G'])[..5]));

        // Time-travel to start (`count == 0`), then back to live (`count == 11`).
        let rewind = server
            .handle_value(
                &mut host,
                &json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": "time_travel", "arguments": { "mode": "start" } } }),
            )
            .expect("time_travel start");
        assert_eq!(rewind["result"]["isError"], false);
    }
    assert_eq!(rt.model().count, 0);

    {
        let mut host = RuntimeAgent::new(&mut rt, vp).with_actions(&actions);
        let live = server
            .handle_value(
                &mut host,
                &json!({ "jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": { "name": "time_travel", "arguments": { "mode": "live" } } }),
            )
            .expect("time_travel live");
        assert_eq!(live["result"]["isError"], false);
    }
    assert_eq!(rt.model().count, 11);
    assert_eq!(rt.model().notes, vec!["ship phase 14".to_owned()]);

    // 2. Live loopback TCP bridge (`McpTcpBridge`).
    let bridge = McpTcpBridge::bind("127.0.0.1:0", server, None).expect("bind loopback MCP bridge");
    let addr = bridge.local_addr();
    let client_handle = std::thread::spawn(move || {
        let mut stream = TcpStream::connect(addr).expect("connect MCP client");
        writeln!(stream, "{}", json!({ "jsonrpc": "2.0", "id": 99, "method": "resources/read", "params": { "uri": "ui://tree" } }))
            .expect("write request");
        stream.flush().expect("flush");
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).expect("read response");
        line
    });

    // Poll UI-side bridge until the client request arrives and is answered.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let mut host = RuntimeAgent::new(&mut rt, vp).with_actions(&actions);
        if bridge.poll(&mut host) > 0 {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "timed out waiting for TCP MCP request");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let reply_line = client_handle.join().expect("client thread joins");
    let reply: Value = serde_json::from_str(&reply_line).expect("parse JSON-RPC response");
    let tree_txt = reply["result"]["contents"][0]["text"].as_str().expect("resource text");
    assert!(tree_txt.contains("Count: 11"));
}
#[derive(Clone, Debug, Default)]
struct GenAppModel {
    deck: GenerativeDeck,
    approved_cards: Vec<String>,
    last_action: Option<String>,
    pending_rollback: Option<usize>,
}

#[derive(Clone, Debug)]
enum GenAppMsg {
    ApplyPatch(UiPatch),
    DeckEvent(GenEvent),
}

fn gen_update(m: &mut GenAppModel, msg: GenAppMsg) -> Command<GenAppMsg> {
    match msg {
        GenAppMsg::ApplyPatch(p) => m.deck.apply_patch(p),
        GenAppMsg::DeckEvent(ev) => {
            m.deck.handle_event(&ev);
            match ev {
                GenEvent::Approval { card_id, approved: true } => m.approved_cards.push(card_id),
                GenEvent::Action { action_id, .. } => m.last_action = Some(action_id),
                GenEvent::Rollback { step, .. } => m.pending_rollback = Some(step),
                _ => {}
            }
        }
    }
    Command::none()
}

fn gen_view(m: &GenAppModel) -> Vec<View<GenAppMsg>> {
    vec![View::container("deck-root", Style::column().padding(Insets::all(16.0)).gap(12.0), m.deck.views(GenAppMsg::DeckEvent))]
}

#[test]
fn generative_ui_validation_trust_primitives_and_time_travel_rollback() {
    // 1. Reject unsafe / malformed schemas.
    assert!(UiPatch::from_json(r#"{"op":"exec_script","code":"rm -rf /"}"#).is_err());
    assert!(UiPatch::from_json(r#"{"op":"upsert_card","card":{"id":"","title":"Bad","blocks":[]}}"#).is_err());
    assert!(
        UiPatch::from_json(r#"{"op":"upsert_card","card":{"id":"c1","title":"BadConf","blocks":[],"trust":{"confidence":1.5}}}"#).is_err()
    );

    // 2. Valid rich generative card with provenance citations, approval gate, and rollback_step=0.
    let patch_json = r#"{
        "op": "upsert_card",
        "card": {
            "id": "deploy-1",
            "title": "Production Deployment Plan",
            "blocks": [
                { "type": "paragraph", "text": "Ready to roll out release 0.2.0 to 3 clusters." },
                { "type": "kv", "label": "Region", "value": "eu-central-1" },
                { "type": "progress", "label": "Canary health", "value": 0.92 },
                { "type": "table", "headers": ["Cluster", "Status"], "rows": [["eu-1", "Healthy"], ["eu-2", "Healthy"]] },
                { "type": "checkbox", "field_id": "notify", "label": "Notify Slack channel", "checked": true },
                { "type": "actions", "buttons": [{ "action_id": "dry_run", "label": "Dry Run", "variant": "secondary" }] }
            ],
            "trust": {
                "confidence": 0.91,
                "sources": [{ "title": "Cluster Telemetry", "uri": "metrics://eu-central-1" }],
                "requires_approval": true,
                "rollback_step": 0
            }
        }
    }"#;
    let patch = UiPatch::from_json(patch_json).expect("valid generative patch");
    if let UiPatch::UpsertCard(ref c) = patch {
        assert_eq!(c.trust.confidence, Some(ConfidenceLevel::High));
    }

    let mut rt = App::new(GenAppModel::default()).time_travel().update(gen_update).view(gen_view).build().expect("gen runtime builds");
    let vp = Size::new(640.0, 520.0);

    // Snapshot 0 is empty deck; send patch -> snapshot 1 has card.
    rt.sender().send(GenAppMsg::ApplyPatch(patch));
    rt.poll();

    {
        let mut agent = RuntimeAgent::new(&mut rt, vp);
        let tree = agent.inspect_tree();
        assert!(tree.to_compact_text().contains("Confidence: High"));
        assert!(tree.to_compact_text().contains("Source: Cluster Telemetry"));

        // Click custom action + Approve button via deterministic keys!
        agent.click(&TargetSelector::parse("key:gen:deploy-1:act:dry_run").expect("selector")).expect("click dry_run");
        agent.click(&TargetSelector::parse("key:gen:deploy-1:approve").expect("selector")).expect("click approve");
    }
    assert_eq!(rt.model().last_action.as_deref(), Some("dry_run"));
    assert_eq!(rt.model().approved_cards, vec!["deploy-1".to_owned()]);

    // Trigger built-in Rollback button -> rewinds runtime to snapshot 0 (before card & approval)!
    {
        let mut agent = RuntimeAgent::new(&mut rt, vp);
        agent.click(&TargetSelector::parse("key:gen:deploy-1:rollback").expect("selector")).expect("click rollback");
    }
    let rollback_target = rt.model().pending_rollback.expect("rollback event emitted");
    assert_eq!(rollback_target, 0);
    assert!(rt.seek(rollback_target));
    assert!(rt.model().approved_cards.is_empty());
    assert!(rt.model().deck.cards().is_empty());
}

#[derive(Clone, Debug, Default)]
struct CheckoutModel {
    submitted: u32,
    expedited: u32,
}

#[derive(Clone, Copy, Debug)]
enum CheckoutMsg {
    Submit,
    Expedite,
}

fn checkout_update(m: &mut CheckoutModel, msg: CheckoutMsg) -> Command<CheckoutMsg> {
    match msg {
        CheckoutMsg::Submit => m.submitted += 1,
        CheckoutMsg::Expedite => m.expedited += 1,
    }
    Command::none()
}

/// Baseline Layout v1: compact top-left column.
fn checkout_view_v1(_: &CheckoutModel) -> Vec<View<CheckoutMsg>> {
    vec![View::container(
        "root",
        Style::column().padding(Insets::all(8.0)).gap(6.0),
        vec![
            // Keyed button -> heals via `HealStrategy::ExactKey`.
            View::leaf("submit-order", (), |ui, p| {
                Button::add(ui, p, "Place Order", Variant::Primary, Callback::new(|()| CheckoutMsg::Submit))
            }),
            // Unkeyed / key-changed button -> heals via `HealStrategy::FuzzyRoleAndLabel`.
            View::leaf("legacy-key-v1", (), |ui, p| {
                Button::add(ui, p, "Express Shipping", Variant::Secondary, Callback::new(|()| CheckoutMsg::Expedite))
            }),
        ],
    )]
}

/// Evolved Layout v2: large padding + reordered row + renamed key & slightly tweaked label on 2nd button!
fn checkout_view_v2(_: &CheckoutModel) -> Vec<View<CheckoutMsg>> {
    vec![View::container(
        "root",
        Style::row().padding(Insets { top: 180.0, left: 210.0, right: 20.0, bottom: 20.0 }).gap(24.0),
        vec![
            View::leaf("renamed-key-v2", (), |ui, p| {
                Button::add(ui, p, "Express Shippings", Variant::Secondary, Callback::new(|()| CheckoutMsg::Expedite))
            }),
            View::leaf("submit-order", (), |ui, p| {
                Button::add(ui, p, "Confirm & Place Order", Variant::Primary, Callback::new(|()| CheckoutMsg::Submit))
            }),
        ],
    )]
}

#[test]
fn self_healing_recording_repairs_shifted_layout_and_fuzzy_labels() {
    let vp = Size::new(600.0, 400.0);

    // 1. Build baseline v1 and create a raw coordinate `Recording` clicking both buttons + hash checkpoint.
    let mut rt_v1_locate = App::new(CheckoutModel::default()).update(checkout_update).view(checkout_view_v1).build().expect("v1 builds");
    let tree_v1 = RuntimeAgent::new(&mut rt_v1_locate, vp).inspect_tree();
    let submit_pos = tree_v1.resolve(&TargetSelector::Key(Key::from("submit-order"))).expect("submit v1").center();
    let express_pos = tree_v1.resolve(&TargetSelector::Label("Express Shipping".into())).expect("express v1").center();

    let mut raw = Recording::new();
    raw.push_event(10, UiEvent::PointerMove { pos: submit_pos });
    raw.push_event(20, UiEvent::PointerDown { pos: submit_pos, button: MouseButton::Left });
    raw.push_event(30, UiEvent::PointerUp { pos: submit_pos, button: MouseButton::Left });
    raw.push_event(50, UiEvent::PointerMove { pos: express_pos });
    raw.push_event(60, UiEvent::PointerDown { pos: express_pos, button: MouseButton::Left });
    raw.push_event(70, UiEvent::PointerUp { pos: express_pos, button: MouseButton::Left });

    // Capture semantic anchors on v1.
    let mut rt_v1_cap = App::new(CheckoutModel::default()).update(checkout_update).view(checkout_view_v1).build().expect("v1 cap");
    let mut sem = SemanticRecording::capture(&raw, &mut rt_v1_cap, vp);
    assert_eq!(rt_v1_cap.model().submitted, 1);
    assert_eq!(rt_v1_cap.model().expedited, 1);
    let v1_hash = fnv1a(&rt_v1_cap.ui.render(vp).data);
    sem.steps.push(hey_agent::SemanticStep { ms: 80, entry: Entry::Hash(v1_hash), anchor: None });

    // 2. Confirm naive raw coordinate playback on Layout v2 completely misses both moved buttons!
    let mut rt_v2_naive = App::new(CheckoutModel::default()).update(checkout_update).view(checkout_view_v2).build().expect("v2 naive");
    let _ = rt_v2_naive.frame(vp);
    for (_, e) in &raw.entries {
        if let Entry::Event(ev) = e {
            let _ = ShellApp::event(&mut rt_v2_naive, ev.clone());
        }
    }
    assert_eq!(rt_v2_naive.model().submitted, 0, "old coordinates should miss moved v2 submit button");
    assert_eq!(rt_v2_naive.model().expedited, 0, "old coordinates should miss moved v2 express button");

    // 3. Run `SelfHealingRunner` on Layout v2 -> heals both clicks (`ExactKey` + `FuzzyRoleAndLabel`)!
    let mut rt_v2_healed = App::new(CheckoutModel::default()).update(checkout_update).view(checkout_view_v2).build().expect("v2 healed");
    let outcome = SelfHealingRunner::new().replay_or_heal(&sem, &mut rt_v2_healed, vp).expect("self-healing succeeds");

    assert!(outcome.was_healed);
    assert_eq!(rt_v2_healed.model().submitted, 1);
    assert_eq!(rt_v2_healed.model().expedited, 1);
    assert!(outcome.repairs.iter().any(|r| r.strategy == HealStrategy::ExactKey));
    assert!(outcome.repairs.iter().any(|r| r.strategy == HealStrategy::FuzzyRoleAndLabel));

    // 4. Verify the emitted healed `Recording` round-trips through text format and replays cleanly on Layout v2!
    let serialized = outcome.recording.to_text();
    let reparsed = Recording::parse(&serialized).expect("reparse healed recording");
    let mut rt_v2_verify = App::new(CheckoutModel::default()).update(checkout_update).view(checkout_view_v2).build().expect("v2 verify");
    for (_, entry) in &reparsed.entries {
        let _ = rt_v2_verify.frame(vp);
        match entry {
            Entry::Event(ev) => {
                let _ = ShellApp::event(&mut rt_v2_verify, ev.clone());
            }
            Entry::Hash(expected) => {
                let actual = fnv1a(&rt_v2_verify.ui.render(vp).data);
                assert_eq!(actual, *expected, "healed hash checkpoint matches bit-exactly");
            }
            _ => {}
        }
    }
    assert_eq!(rt_v2_verify.model().submitted, 1);
    assert_eq!(rt_v2_verify.model().expedited, 1);
}

// Copyright (c) Vitaly Golik (mjojo)

#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! `hey-agent`: AI-native & Agent-First capabilities for the Hey UI framework (Phase 14).
//!
//! 1. **Semantic UI Tree & Deterministic Driver ([`SemanticTree`], [`AgentHost`], [`RuntimeAgent`])**
//! 2. **Embedded MCP Server ([`McpServer`], [`McpTcpBridge`], `feature = "mcp"`)**
//! 3. **Safe Declarative Generative UI ([`GenerativeCard`], [`UiPatch`], [`GenerativeDeck`])**
//! 4. **Self-Healing Test Automation ([`SemanticRecording`], [`SelfHealingRunner`])**
//! 5. **Streaming `A2UI` generative surfaces ([`A2uiSession`], [`JsonlDecoder`]) with approval gates**
//!
//! # Example
//! ```rust
//! use hey_agent::{AgentHost, RuntimeAgent, TargetSelector};
//! use hey_core::{Callback, Size};
//! use hey_shell::{App, Command};
//! use hey_style::Variant;
//! use hey_widgets::{Button, View};
//!
//! let mut rt = App::new(0u32)
//!     .update(|n, ()| { *n += 1; Command::none() })
//!     .view(|_| vec![View::leaf("inc", (), |ui, p| {
//!         Button::add(ui, p, "+", Variant::Primary, Callback::new(|()| ()))
//!     })])
//!     .build()
//!     .unwrap();
//!
//! let mut agent = RuntimeAgent::new(&mut rt, Size::new(200.0, 100.0));
//! agent.click(&TargetSelector::parse("key:inc").unwrap()).unwrap();
//! assert_eq!(*rt.model(), 1);
//! ```

pub mod driver;
pub mod error;
pub mod generative;
pub mod healing;
#[cfg(feature = "mcp")]
pub mod mcp;
pub mod stream;
pub mod tree;

pub use driver::{audit_ui, ActionRegistry, AgentHost, AuditReport, FrameCapture, RuntimeAgent, TimeTravelCmd};
pub use error::AgentError;
pub use generative::{
    ConfidenceLevel, GenActionButton, GenBlock, GenEvent, GenerativeCard, GenerativeDeck, SourceAnchor, TrustMeta, UiPatch,
};
pub use healing::{
    label_similarity, HealEntry, HealOutcome, HealStrategy, SelfHealingRunner, SemanticAnchor, SemanticRecording, SemanticStep,
};
#[cfg(feature = "mcp")]
pub use mcp::{encode_base64, McpServer, McpTcpBridge};
pub use stream::{
    A2uiDelta, A2uiSession, ApprovalGate, GateDecision, JsonlDecoder, A2UI_ACTION, MAX_ERRORS, MAX_HELD_DELTAS, MAX_LINE_BYTES,
};
pub use tree::{format_key, parse_key_str, parse_role, role_name, AgentCapability, SemanticNode, SemanticTree, TargetSelector};

#[cfg(test)]
mod tests {
    use super::*;
    use hey_core::Key;
    use hey_widgets::Role;

    #[test]
    fn selector_parsing_covers_all_modes() {
        assert_eq!(TargetSelector::parse("key:save").unwrap(), TargetSelector::Key(Key::Name("save".into())));
        assert_eq!(TargetSelector::parse("key:#7").unwrap(), TargetSelector::Key(Key::Index(7)));
        assert_eq!(TargetSelector::parse("a11y:12").unwrap(), TargetSelector::A11yId(12));
        assert_eq!(TargetSelector::parse("label:Submit").unwrap(), TargetSelector::Label("Submit".into()));
        assert_eq!(
            TargetSelector::parse("role:Button:Apply").unwrap(),
            TargetSelector::RoleAndLabel { role: Role::Button, label: "Apply".into() }
        );
        assert!(TargetSelector::parse("   ").is_err());
    }

    #[test]
    fn similarity_and_base64_vectors() {
        assert!((label_similarity("Submit Order", "Submit Orders") - 0.9166).abs() < 0.02);
        assert!(label_similarity("Cancel", " completely unrelated ") < 0.35);
        #[cfg(feature = "mcp")]
        {
            assert_eq!(encode_base64(b""), "");
            assert_eq!(encode_base64(b"f"), "Zg==");
            assert_eq!(encode_base64(b"fo"), "Zm8=");
            assert_eq!(encode_base64(b"foo"), "Zm9v");
            assert_eq!(encode_base64(b"Hey UI"), "SGV5IFVJ");
        }
    }
}

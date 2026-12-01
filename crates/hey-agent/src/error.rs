// Copyright (c) Vitaly Golik (mjojo)

//! Typed error definitions for `hey-agent`.

use std::fmt;

/// Errors returned by semantic targeting, agent drivers, MCP transport, or generative UI parsing.
#[derive(Debug)]
#[non_exhaustive]
pub enum AgentError {
    /// No node matched the given selector in the current frame.
    TargetNotFound(String),
    /// Multiple nodes matched the selector when a unique target was required.
    AmbiguousTarget {
        /// Selector description.
        selector: String,
        /// Number of matching nodes.
        count: usize,
    },
    /// The matched widget is disabled and cannot be interacted with.
    DisabledTarget(String),
    /// A named domain action is not registered in [`crate::ActionRegistry`].
    ActionNotFound(String),
    /// Action payload failed validation or conversion.
    InvalidActionPayload {
        /// Action name.
        action: String,
        /// Validation error message.
        reason: String,
    },
    /// Declarative generative UI schema (`UiPatch` / `GenerativeCard`) rejected during validation.
    InvalidPatch(String),
    /// Time travel is not enabled on this runtime or the requested step is unavailable.
    TimeTravelUnavailable(String),
    /// JSON-RPC / MCP framing or protocol error.
    Protocol(String),
    /// Underlying I/O failure.
    Io(std::io::Error),
}

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TargetNotFound(s) => write!(f, "target not found: {s}"),
            Self::AmbiguousTarget { selector, count } => {
                write!(f, "ambiguous target `{selector}` matched {count} nodes")
            }
            Self::DisabledTarget(s) => write!(f, "target is disabled: {s}"),
            Self::ActionNotFound(a) => write!(f, "action not registered: {a}"),
            Self::InvalidActionPayload { action, reason } => {
                write!(f, "invalid payload for action `{action}`: {reason}")
            }
            Self::InvalidPatch(msg) => write!(f, "invalid generative UI patch: {msg}"),
            Self::TimeTravelUnavailable(msg) => write!(f, "time travel unavailable: {msg}"),
            Self::Protocol(msg) => write!(f, "MCP protocol error: {msg}"),
            Self::Io(e) => write!(f, "I/O error: {e}"),
        }
    }
}

impl std::error::Error for AgentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for AgentError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

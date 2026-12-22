//! Tier 2: Thin Agent Runtime Kernel.
//!
//! Provides compile-time Ports (`EventStore`, `LlmProvider`, `ToolRegistry`),
//! persistent SQLite append-only event sourcing, Cassette deterministic replay,
//! and isolated `Tokio` Session Actors communicating over bounded channels.

pub mod actor;
pub mod llm;
pub mod ports;
pub mod store_sqlite;
pub mod tools;

pub use actor::RuntimeCoordinator;
pub use llm::{CassetteLlmProvider, CassetteRule, OpenAiCompatConfig, OpenAiCompatProvider};
pub use ports::{EventStore, LlmDecision, LlmProvider, LlmToolCall};
pub use store_sqlite::SqliteEventStore;
pub use tools::ToolRegistry;

//! NovaLoop core.
//!
//! Currently contains only the analytical reference for the first prototype
//! problem (see `docs/prototype-spec.md`). No simulation engine, world model,
//! or LLM adapter exists yet, and none has been selected.

pub mod baseline;
pub mod design;
pub mod graph;
pub mod graph_link;
pub mod hypothesis;
pub mod normalize;
pub mod orchestrator;
pub mod proposal;
pub mod record;
pub mod reference;
pub mod units;
pub mod world;

# 0001: Implementation language

Status: **Accepted**. Rust.

## Problem

Phase 0 of the roadmap requires an implementation language and development environment. The choice affects the LLM adapter, the physics adapter, schema validation, units handling, and how contributors work.

## Requirements from the prototype

- Explicit, validated schemas between components
- Reliable units and dimensional checks
- A numerical path for a small ODE-based problem, with room for a heavier engine later
- Ability to call a compact LLM through a replaceable adapter
- Reproducible runs and structured experiment records
- Straightforward testing of schemas, conversions, state transitions, and adapters

## Options

| Option | Possible strengths | Possible costs |
|---|---|---|
| Python | Fast iteration, large numerical and ML ecosystem, simple schema and validation tooling | Runtime performance limits, packaging and environment management |
| Python with a native core later | Fast start, with a path to performance-critical parts | Two languages and a binding boundary to maintain |
| Rust | Strong type guarantees, good performance, good fit for strict interfaces | Smaller numerical and ML ecosystem, slower iteration on exploratory work |
| C++ | Direct access to many physics engines | Build complexity, slower iteration, higher maintenance cost |

These are general characteristics and have not been checked against the specific libraries NovaLoop would use. The comparison should be filled in with verified findings.

## Evidence needed before deciding

- Which physics engine is chosen (see 0002), since engine bindings may constrain the language
- Which LLM runtime is used for the compact model, and what interface it provides
- A small spike: implement the mass-spring-damper analytical reference and the world-state schema in the shortlisted languages, and compare the effort and clarity

## Outcome

**Decision:** Rust is the implementation language. Selected by the project owner on 2026-12-03, after reviewing the options above.

**Rationale (stated by the owner):** Rust reduces the compute and resources the system needs. If the project grows into a larger effort, the foundation should already be efficient, so the language is chosen with that possible expansion in mind rather than changed later.

**Consequences and trade-offs:**
- Candidate physics engines in 0002 must be reachable from Rust, through native Rust crates or an FFI boundary. Engine choice is still open.
- The compact-LLM adapter needs an interface usable from Rust. The model runtime is still open.
- Python-based numerical and ML tooling is not assumed. Where it is wanted, for example for analysis, it sits outside the core and talks to it through documented data formats.
- Strict types suit the explicit-schema and units principles, but exploratory iteration is slower than in a scripting language.
- The "evidence needed" spike for language comparison is no longer required before proceeding.

**Not decided by this record:** physics engine, LLM runtime, world-model representation, serialization format for experiment records.

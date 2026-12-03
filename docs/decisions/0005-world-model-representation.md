# 0005: World-model representation and scene linkage

Status: **Accepted** (owner, 2026-12-03): option B, property graph, MuJoCo-only scene linkage. Built in `novaloop-core::graph`. Revisit if a feature needs scene capabilities MuJoCo does not provide.

## Problem

Phase 3 needs a world model that the language model can read and propose changes to, that stays separate from the physics engine, and that maps to scene objects the simulator runs. The current `WorldState` is a small typed structure for one mass-spring-damper. It has versioned states and unit-checked quantities, but no relationships between entities, no provenance per property, and no link to simulator objects beyond a fixed conversion.

This record also covers the open Phase 0 item "compare candidate 3D frameworks", because the scene linkage depends on it. MuJoCo already provides the physics and a basic viewer. The open question is whether NovaLoop needs a separate scene or visualization layer, and what it would be.

## What the model must do

- Represent entities, their properties (with units), and relationships (attached to, contained in, constrained by).
- Version every change, so any state can be reproduced and diffed.
- Keep asserted facts, simulated values and observed values apart, as the architecture requires.
- Map each entity to a simulator object by a stable identifier and report mismatches.
- Be serializable to strict JSON for the language model, and validated before use, as proposals are today.

## Options

| | A. Typed Rust structs per domain, extended | B. Generic property graph (entities, typed relations, property maps) | C. External ontology or RDF store |
|---|---|---|---|
| Type safety | Highest, compile time | Runtime checks against a schema | Runtime checks |
| Adding a new kind of entity | Code change | Schema change | Ontology change |
| Fit for a language model to edit | Needs a schema per type | One uniform schema | Heavy for a compact model |
| Added dependencies | None | None | Large |
| Main risk | Grows rigid as domains are added | Weaker guarantees, so validation must carry more | Over-engineering for the current scope |

## Recommendation

Option B, implemented as a small property graph in `novaloop-core` with a schema that declares allowed entity kinds, property names, units, ranges and relation types. The mass-spring-damper becomes the first schema instance. Reasons: one uniform schema keeps proposals simple for a compact model, new domains add schema rather than code, and it needs no new dependency. The cost is that checks move from the compiler to the validator, so the validator needs thorough tests.

For scene linkage: no separate 3D framework for now. Each entity carries an optional simulator binding (engine, object id), and the MuJoCo adapter builds its model from the graph. Visualization uses MuJoCo's own viewer when needed. Revisit if a feature needs scene capabilities MuJoCo does not provide.

## Not checked

No external framework was researched for this record. The options above are described from the current code and the architecture document only. If you want a comparison of named 3D or scene frameworks, say so and I will research them before you decide.

## Decision

The owner chose option B with MuJoCo-only scene linkage, from a three-way choice (property graph, research frameworks first, typed structs).

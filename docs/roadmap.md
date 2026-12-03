# NovaLoop Roadmap

This roadmap prioritizes a verifiable end-to-end loop before adding model complexity or broad domain coverage.

## Phase 0: Foundations

- [x] Establish project purpose and initial architecture.
- [x] Define the distinction between world representation and physics simulation.
- [x] Define prediction, simulation result, and experimental observation as separate evidence categories.
- [ ] Agree on the first prototype problem and acceptance criteria.
- [x] Select initial implementation language (Rust, see `docs/decisions/0001-implementation-language.md`). Development environment details remain to be documented.
- [x] Compare candidate physics engines against the prototype requirements (Rapier and MuJoCo; MuJoCo selected, see `docs/decisions/0002-physics-engine-selection.md`).
- [ ] Compare candidate 3D frameworks.

**Exit criterion:** A documented, bounded prototype specification with measurable success criteria.

## Phase 1: Minimal physical loop

- [x] Implement a small, explicit world-state schema (`novaloop-core::world` and `units`; mass-spring-damper only, not the Phase 3 world model).
- [x] Implement a physics-engine adapter for one selected engine (`crates/novaloop-mujoco`, MuJoCo, mass-spring-damper only).
- [x] Run a deterministic baseline simulation without an LLM (fixed-step RK4 in `novaloop-core::baseline`, mass-spring-damper only; the reference for engine adapters).
- [x] Normalize simulation outputs into structured observations (`novaloop-core::normalize`).
- [x] Store complete experiment configurations and results (`novaloop-core::record`, JSON).
- [x] Validate results against an analytical solution (RK4 baseline, mass-spring-damper only: displacement, logarithmic decrement, peak interval; see `novaloop-core::record::Validation`). The MuJoCo adapter is validated the same way (RK4 integrator, all damping regimes).

**Exit criterion:** Reproducible simulation runs with validated inputs, outputs, units, and error reporting.

## Phase 2: Language-model integration

- [x] Define a structured proposal schema for the LLM (`novaloop-core::proposal`: strict JSON, parameter changes with units, rationale, assumptions, predictions, rejection conditions; JSON Schema for constrained decoding).
- [x] Implement a replaceable LLM adapter (`LlmAdapter` trait; `crates/novaloop-llm` for OpenAI-compatible servers, tested against a mock server only; not yet run against a real model, see decision 0003).
- [x] Validate and constrain model-generated proposals before execution (`proposal::validate` and `apply`: entity and parameter match, units, ranges, counts, text limits; all issues reported; input state never mutated).
- [x] Return normalized simulation feedback to the LLM (`orchestrator`: observations, notes, rejections and simulator failures go back as `Feedback`).
- [ ] Demonstrate multiple iterations in a bounded task. The loop (`orchestrator::run_settling_task`) is tested with a bisection stub and scripted replies on both the RK4 baseline and MuJoCo, and over HTTP against a mock server. It has not been run with a real language model, so this stays open.
- [x] Record every proposal, decision, and result (`ExperimentRecord::iterations` and `world_states`: raw model text, model identity, outcome of every request including model errors, unparseable and rejected replies; predictions kept apart from simulation runs).

**Exit criterion:** The LLM can propose a change, receive simulation feedback, and make a traceable revision.

## Phase 3: World-model development

- [x] Formalize entities, relationships, properties, and state transitions (`novaloop-core::graph`: schema-declared property graph, decision 0005; mass-spring-damper schema only).
- [x] Add versioned state updates (`apply`, `GraphHistory`: atomic transitions, any version rebuilt by replay, property diffs).
- [x] Connect world-model identities to 3D scene objects (`SimBinding` on entities; `novaloop-mujoco::reported_parameters` reads the compiled MuJoCo model back). Scene objects are MuJoCo bodies and joints; no separate 3D framework.
- [x] Define how observations update the represented world (`ObservationMap` and `observation_transitions`: simulated and observed values go to derived properties with provenance; unmapped names are reported, not dropped).
- [x] Evaluate consistency between the world model and simulator state (`check_consistency`: parameter readback from MuJoCo, missing bindings, unchecked properties; initial state is not read back).

**Exit criterion:** The system maintains a coherent, inspectable representation across multiple simulation iterations.

## Phase 4: Engineering workflows

- [ ] Define design variables, constraints, and objective functions.
- [ ] Add parameter sweeps and controlled experiment generation.
- [ ] Compare candidate designs using explicit metrics.
- [ ] Add optimization methods where justified.
- [ ] Test against reference engineering problems.

**Exit criterion:** A documented engineering task can be solved or improved with reproducible evidence.

## Phase 5: Scientific exploration

- [ ] Support explicit hypotheses and predicted outcomes.
- [ ] Generate discriminating simulation experiments.
- [ ] Track uncertainty, assumptions, and competing explanations.
- [ ] Compare model predictions with simulation and, where available, empirical data.
- [ ] Add domain-specific modules only after evaluation criteria are defined.

**Exit criterion:** The system can conduct a traceable simulation-based investigation without confusing simulated evidence with empirical validation.

## Non-goals for the first prototype

- General-purpose physical intelligence
- Autonomous control of real-world equipment
- Claims of scientific discovery without independent validation
- A custom physics engine
- Training a foundation model from scratch
- Supporting many simulation engines before one complete integration works

## Development rule

Prefer the smallest experiment that can falsify an architectural assumption. Add complexity only when a measured limitation requires it.

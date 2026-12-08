# NovaLoop Roadmap

This roadmap prioritizes a verifiable end-to-end loop before adding model complexity or broad domain coverage.

## Phase 0: Foundations

- [x] Establish project purpose and initial architecture.
- [x] Define the distinction between world representation and physics simulation.
- [x] Define prediction, simulation result, and experimental observation as separate evidence categories.
- [x] Agree on the first prototype problem and acceptance criteria (`docs/prototype-spec.md`, accepted by the owner 2026-12-03).
- [x] Select initial implementation language (Rust, see `docs/decisions/0001-implementation-language.md`). Development environment details remain to be documented.
- [x] Compare candidate physics engines against the prototype requirements (Rapier and MuJoCo; MuJoCo selected, see `docs/decisions/0002-physics-engine-selection.md`).
- [x] Compare candidate 3D frameworks. Closed without a comparison: the owner chose MuJoCo-only scene linkage in decision 0005, so no separate framework is needed. Reopen if a feature needs scene capabilities MuJoCo lacks.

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
- [x] Implement a replaceable LLM adapter (`LlmAdapter` trait; `crates/novaloop-llm` for OpenAI-compatible servers, tested against a mock server and run against the llama.cpp server with two real models, see `experiments/2026-12-real-model-run/`).
- [x] Validate and constrain model-generated proposals before execution (`proposal::validate` and `apply`: entity and parameter match, units, ranges, counts, text limits; all issues reported; input state never mutated).
- [x] Return normalized simulation feedback to the LLM (`orchestrator`: observations, notes, rejections and simulator failures go back as `Feedback`).
- [x] Demonstrate multiple iterations in a bounded task. Run on 2026-12-08 with Qwen2.5-1.5B-Instruct and Qwen3-4B-Instruct-2507 (Q4_K_M, llama.cpp, CPU): 6 to 8 iterations per run, every proposal, reply and simulation recorded, all proposals within limits (`experiments/2026-12-real-model-run/`). The revisions are traceable but poor: neither model reached the 1.4 s target (best 1.488 s), the 1.5B model repeated itself, and the 4B model raised damping past the target. That run also showed that feedback did not name the simulated damping value; this is now fixed (feedback carries the applied change, a goal check and repeat detection, and one failed model reply no longer ends the run).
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

- [x] Define design variables, constraints, and objective functions (`novaloop-core::design`: bounded graph parameters, limits on simulated observations, minimize, maximize, target, or minimize a variable).
- [x] Add parameter sweeps and controlled experiment generation (`sweep_grid`: deterministic full-factorial grid, linear or log spacing, capped at 10,000 evaluations).
- [x] Compare candidate designs using explicit metrics (`rank` and `comparison`: feasibility, then score, with per-constraint margins).
- [x] Add optimization methods where justified (`optimize_1d`: grid then golden-section for one variable; `optimize_coordinate`: the same line search one variable at a time for several variables, checked on a two-variable target problem against the closed form; neither proves a global optimum).
- [x] Test against reference engineering problems (two problems on the mass-spring-damper, checked against scans of the closed-form solution: smallest damping that settles within 2.0 s, and fastest settling over a damping range; baseline simulator only).

**Exit criterion:** A documented engineering task can be solved or improved with reproducible evidence.

## Phase 5: Scientific exploration

- [x] Support explicit hypotheses and predicted outcomes (`novaloop-core::hypothesis`: hypotheses assert graph parameters with assumptions; `predict` simulates them per experiment).
- [x] Generate discriminating simulation experiments (`rank_experiments`: worst-case pairwise separation in standard deviations; experiments that cannot be predicted are reported, not dropped). Candidate experiments are supplied by the caller, not invented.
- [x] Track uncertainty, assumptions, and competing explanations (parameter sigma propagated by one-sigma finite differences; assumptions carried onto predictions; relative support across the hypothesis set, with notes when none or several fit).
- [x] Compare model predictions with simulation and, where available, empirical data (`assess`: every data point is labeled simulated or empirical and each claim says which; tested with synthetic data only, so no empirical comparison has been made).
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

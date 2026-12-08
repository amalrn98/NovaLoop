# NovaLoop

**A modular architecture that connects a compact language model, a world model, and 3D physics simulation through a recursive feedback loop.**

[![CI](https://github.com/amalrn98/NovaLoop/actions/workflows/ci.yml/badge.svg)](https://github.com/amalrn98/NovaLoop/actions/workflows/ci.yml)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)

> **Research prototype.** NovaLoop is built to test whether this loop can be made sound, traceable and safe to iterate. It is not a finished product. The current work hardens the core feedback loop on one small physical system; capability depends heavily on the language model plugged into it, and only small models on a CPU have been tried so far.

NovaLoop is a research and engineering project. A compact language model proposes hypotheses and design changes. A world model holds a structured description of the system. A physics simulator evaluates the proposal under explicit conditions. The results come back as structured feedback, and the language model revises its next proposal.

The project has two connected aims:

- **Physical-world reasoning.** Investigate how language-based reasoning can work with explicit representations and simulated physical behaviour to reason about objects, properties, relationships, constraints, and changes of state.
- **Engineering and scientific work.** Use the same feedback cycle to formulate hypotheses, test designs, compare outcomes, investigate failure modes, and improve candidate solutions.

## Status

NovaLoop is public and open source under the Apache License 2.0. It is an early research prototype: the full pipeline is built and tested on one small system (a mass-spring-damper) with simulated inputs. The loop has been run against two small real language models on a CPU (see [First real-model run](#first-real-model-run)). No empirical data has been used. Treat results as simulation results, not validated findings.

NovaLoop is at an early prototype stage. What exists and what does not:

| Area | State |
|---|---|
| Analytical reference for the first problem (mass-spring-damper) | Implemented and tested |
| World-state schema with validation | Implemented and tested |
| Deterministic baseline solver (fixed-step RK4, no physics engine) | Implemented, validated against the analytical solution |
| Feedback normalizer (units, diagnostics, derived observations) | Implemented and tested |
| Experiment records (prediction, simulation, observation, validation kept separate; JSON round trip) | Implemented and tested |
| Physics-engine adapter (MuJoCo) | Implemented for the mass-spring-damper and validated against the analytical solution ([decision 0002](docs/decisions/0002-physics-engine-selection.md)) |
| LLM adapter | HTTP adapter for OpenAI-compatible servers. Tested against a mock server and run against the llama.cpp server with two small models; supports both `response_format` schema forms |
| Orchestrator for the bounded Phase 2 task (choose damping to reach a settling time) | Implemented and tested with a stub and scripted replies; run with two real models. Feedback names the simulated change, its distance from the goal, and repeats; a single failed model reply is reported back instead of ending the run |
| World model (schema-checked property graph with provenance, versioned history, simulator bindings, consistency check) | Implemented and tested for the mass-spring-damper ([decision 0005](docs/decisions/0005-world-model-representation.md)) |
| Engineering workflows (design variables, constraints, sweeps, ranking, 1-D and coordinate-search optimizers) | Implemented and tested against closed-form reference problems on the baseline simulator; the 1-D problem is also checked on MuJoCo |
| Scientific exploration (hypotheses, predictions with uncertainty, discriminating experiments, evidence-labeled comparison) | Implemented and tested on simulated data only; no empirical data has been used |
| 3D/spatial layer | No separate layer; scene objects are MuJoCo bodies and joints |
| Link between the model-loop record and the world graph | `graph_link::run_settling_task_on_graph` takes a graph and updates it live: each simulated iteration is committed to the graph before the next request, and the graph must match the simulated state or the run stops. Afterwards the history is rebuilt from the record and must equal the live one. The model still receives the Phase 1 world state derived from the graph |

To try a real model, see [docs/running-with-a-model.md](docs/running-with-a-model.md).

The implementation language is Rust and the physics engine is MuJoCo. The language model runs as a separate server behind an HTTP adapter; the first model is Qwen3-4B-Instruct-2507 (provisional), and there is no separate 3D framework.

## First real-model run

On 2026-12-08 the settling-time task ran against Qwen2.5-1.5B-Instruct and Qwen3-4B-Instruct-2507, both 4-bit quantized, on the llama.cpp server on a 4-CPU machine. Records, printed output and analysis are in [experiments/2026-12-real-model-run/](experiments/2026-12-real-model-run/).

| Model | Iterations | Closest settling time (target 1.4 s ± 5 %) | Behaviour |
|---|---|---|---|
| Qwen2.5-1.5B | 6 and 8 | 0.575 s | Alternated between two values |
| Qwen3-4B | 8 and 8 | 1.488 s | Revised every iteration, kept raising damping past the target |

What this shows: the loop works end to end with a real model. Every reply was valid JSON within the limits, and every proposal, prediction and simulation was recorded. What it does not show: what a capable model can do. These are small models on a CPU, chosen to test the plumbing. The run also exposed a gap in the loop itself: feedback did not say which damping produced each result. That gap is now closed (see the status table); the run predates the fix.

## How the loop works

1. **Set an objective.** A user or higher-level process defines a problem, question, design goal, or hypothesis.
2. **Reason.** The language model interprets the objective and proposes a structured hypothesis, action, experiment, or design change.
3. **Represent.** The world model describes the relevant entities, geometry, properties, relationships, constraints, and current state.
4. **Construct and simulate.** The spatial layer maps the representation into a 3D scene, and a physics engine evaluates it under specified initial conditions.
5. **Observe.** The system collects measurements, state changes, events, solver diagnostics, and uncertainty.
6. **Translate feedback.** A feedback layer converts simulator output into structured information and keeps units, provenance, assumptions, and warnings.
7. **Revise and iterate.** The language model examines the results and revises its hypothesis, requests a change to the world representation, or proposes another simulation.

The loop runs under explicit iteration, resource, and stopping limits. Every iteration is recorded: what was proposed, what was simulated, what was observed, and why the next iteration happened.

## Components

The world model and the physics engine are separate parts. The world model describes the system. The engine computes its behaviour.

| Component | Responsibility | Not assumed to do |
|---|---|---|
| **Compact LLM** | Interpret objectives, reason over structured state and feedback, propose actions or design changes. | Act as the numerical physics solver or invent missing physical data. |
| **World model** | Represent entities, identity, geometry, relationships, properties, constraints, and current state. | Replace the simulator. |
| **Spatial and 3D layer** | Manage geometry, coordinate frames, scene construction, and the mapping between represented and simulated objects. | Treat visual plausibility as physical correctness. |
| **Physics engine** | Compute behaviour of a configured system under defined assumptions. | Show that the assumptions match the real world. |
| **Feedback layer** | Convert raw outputs into structured observations for the reasoning system. | Hide solver warnings, failed runs, missing values, or uncertainty. |
| **Orchestrator** | Coordinate components, validate proposals, manage loop state, enforce limits, record iterations. | Pass unchecked model output to the simulator. |
| **Experiment records** | Track configurations, results, and comparisons with analytical, benchmark, or empirical references. | Present an unverified result as validated. |

Components talk through documented interfaces. The LLM, world model, physics engine, and 3D framework should be replaceable independently where practical. See [docs/architecture.md](docs/architecture.md).

## Design principles

- **Separate reasoning, representation, and computation.** The model proposes and interprets, the world model represents, the engine computes.
- **Keep the loop explicit.** Each iteration has identifiable inputs, proposals, state changes, outputs, and a recorded result.
- **Keep evidence provenance.** Model-generated claims, simulator outputs, analytical references, and physical measurements are stored as different things.
- **Make physical quantities unambiguous.** Record units, coordinate frames, sign conventions, initial and boundary conditions, and solver settings.
- **Validate before execution.** Check schemas, ranges, dimensions, constraints, and resource limits before accepting a model-generated proposal.
- **Keep failures.** A failed or non-convergent run is reported as a failure, not dropped or treated as a result.
- **Prefer reproducibility.** Record enough configuration and state to reproduce each run.
- **Stay inspectable.** Assumptions, parameter changes, and experiment choices can be reviewed by a person.
- **Build modularly, validate narrowly.** Demonstrate one complete, measurable loop before adding domains, engines, or model types.

## Evidence and validation

NovaLoop keeps three kinds of information separate:

1. **Prediction.** A model-generated expectation made before the relevant simulation or experiment.
2. **Simulation result.** Output of a specified simulator, with recorded inputs, assumptions, and numerical settings.
3. **Experimental observation.** A measurement from a physical experiment or another identified empirical source.

A simulation tests the consequences of its configured assumptions. It does not show that those assumptions describe the physical world. Agreement with an analytical solution validates an implementation within the scope of that test case. Empirical claims need experimental evidence.

## First prototype: mass-spring-damper

The first problem is a one-dimensional mass-spring-damper, `m x'' + c x' + k x = 0`, which has a closed-form solution for all damping regimes. The [prototype specification](docs/prototype-spec.md) defines the physical system, baseline case, outputs, and acceptance criteria.

Current results against the analytical solution, baseline case `m=1 kg, k=100 N/m, c=2 N s/m, x0=0.1 m, v0=0`:

- Maximum displacement error of the RK4 baseline is about 3e-11 m at a 1 ms step.
- The MuJoCo adapter, with its RK4 integrator at a 1 ms step, meets the same tolerances in the undamped, underdamped, critical and overdamped cases. MuJoCo's other integrators do not at that step (see decision 0002).
- Damping observations (logarithmic decrement, peak interval) match the analytical values to within 1.3e-4 relative error at a 10 ms step and 1.6e-7 at a 1 ms step.
- Acceptance tolerances are 1e-3 of the initial displacement for the trajectory and 1e-3 relative for damping observations.

This validates the baseline implementation for this problem. It says nothing about other systems or about physical hardware.

The first prototype does not aim to establish general physical intelligence, replace experimental validation, or control real equipment.

## Repository layout

```
crates/novaloop-core/     Rust library
  src/reference.rs        Analytical mass-spring-damper solution
  src/baseline.rs         Fixed-step RK4 baseline and comparison to the reference
  src/world.rs            World-state schema and validation
  src/units.rs            Units and quantities
  src/normalize.rs        Feedback normalizer
  src/record.rs           Experiment records and JSON serialization
  src/proposal.rs         LLM proposal schema, validation, adapter trait
  src/orchestrator.rs     Bounded loop: propose, validate, simulate, feed back, record
crates/novaloop-mujoco/   MuJoCo adapter (needs the MuJoCo C library)
crates/novaloop-llm/      HTTP adapter for OpenAI-compatible LLM servers
scripts/setup-mujoco.sh   Downloads and verifies the MuJoCo library
docs/
  architecture.md         Components, data flow, interfaces
  roadmap.md              Phased plan
  prototype-spec.md       First problem and acceptance criteria
  handoff.md              Current state and next steps (read first when resuming)
  working-agreement.md    How decisions are made on this project
  decisions/              Decision records
experiments/              Recorded runs with real models
.github/workflows/ci.yml  Format, lint, test
.github/workflows/real-model-run.yml  Runs the task against real models on a GitHub-hosted CPU runner
```

## Getting started

Requires a recent stable Rust toolchain (developed with Rust 1.97). The MuJoCo binding needs Rust 1.95 or newer. No minimum supported version has been set for the core crate.

Core crate only (no C library needed):

```
cargo test
```

Whole workspace, including the MuJoCo adapter (Linux x86_64):

```
eval "$(scripts/setup-mujoco.sh)"      # downloads MuJoCo 3.17.0 to ./.mujoco and checks its SHA-256
cargo test --workspace
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
```

CI runs the last three commands plus the library setup on every push to `main` and every pull request.

## Roadmap

| Phase | Focus | State |
|---|---|---|
| 0 | Foundations: language, problem, schemas | Done |
| 1 | Minimal physical loop without an LLM | Done for the prototype problem |
| 2 | Language-model integration through a structured proposal interface | Done: schema, validation, HTTP adapter, orchestrator, recording, and a first run with real models (target not reached) |
| 3 | World-model development | Done for the prototype schema |
| 4 | Engineering workflows | Done for the prototype problem |
| 5 | Scientific exploration | Mechanisms done; domain modules deliberately not started |

Details and non-goals are in [docs/roadmap.md](docs/roadmap.md).

## Decisions

Significant choices are written down as decision records in [docs/decisions](docs/decisions/README.md).

| Record | Topic | Status |
|---|---|---|
| [0001](docs/decisions/0001-implementation-language.md) | Implementation language | Accepted: Rust |
| [0002](docs/decisions/0002-physics-engine-selection.md) | Physics engine | Accepted: MuJoCo |
| [0003](docs/decisions/0003-llm-runtime.md) | Language-model runtime | Accepted: server process over HTTP |
| [0004](docs/decisions/0004-model-choice.md) | First compact language model | Accepted: Qwen3-4B-Instruct-2507, provisional until run |
| [0005](docs/decisions/0005-world-model-representation.md) | World-model representation | Accepted: property graph, MuJoCo only |

Open questions include the model, the 3D framework, the compact-LLM runtime, how state updates and identity mapping are represented, and what evidence is required before expanding to another physical domain. An unresolved option is not an adopted decision.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [working agreement](docs/working-agreement.md) first. In short: keep changes small and reviewable, document significant dependency or architecture choices before adopting them, keep docs, tests, and roadmap status consistent, and do not claim something is validated if it has only been implemented.

## License

Apache License 2.0. See [LICENSE](LICENSE).

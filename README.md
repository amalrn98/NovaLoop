# NovaLoop

**A modular intelligence architecture connecting compact language models, world models, and 3D physical simulation through recursive feedback.**

NovaLoop explores a system in which a compact language model reasons about objectives, hypotheses, and possible actions; a world model maintains a structured representation of the environment; and a physics simulator evaluates proposed changes under explicit conditions. Results are translated into structured feedback and returned to the reasoning system, which can revise its representation, assumptions, and next proposal.

The project has two connected aims:

- **Physical-world reasoning:** investigate how language-based reasoning can work with explicit representations and simulated physical behaviour to reason about objects, properties, relationships, constraints, and changes in state.
- **Engineering and scientific work:** use the same feedback cycle to formulate hypotheses, test designs, compare outcomes, investigate failure modes, and improve candidate solutions.

NovaLoop is a research and engineering project. Its architecture should make the boundary between language-based reasoning, world representation, numerical simulation, and empirical evidence explicit.

## The central idea

The system operates as a controlled, recursive loop:

1. **Set an objective.** A user or higher-level process defines a problem, question, design goal, or hypothesis.
2. **Reason.** A compact LLM interprets the objective and proposes a structured hypothesis, action, experiment, or design change.
3. **Represent.** The world model describes the relevant entities, geometry, properties, relationships, constraints, and current state.
4. **Construct and simulate.** The spatial layer maps the representation into a 3D scene, and a physics engine evaluates it under specified initial conditions and constraints.
5. **Observe.** The system collects measurements, state changes, events, solver diagnostics, and relevant uncertainty.
6. **Translate feedback.** A feedback layer converts simulator outputs into structured information while preserving units, provenance, assumptions, and warnings.
7. **Revise and iterate.** The LLM examines the results and can revise its hypothesis, request a change to the world representation, or propose another simulation.

The loop continues under explicit iteration, resource, and stopping limits. It should be possible to inspect what was proposed, what was simulated, what was observed, and why the next iteration occurred.

## The roles of the main components

The distinction between the world model and the physics engine is fundamental to the project.

| Component | Responsibility | What it should not be assumed to do |
|---|---|---|
| **Compact LLM** | Interpret objectives, reason over structured state and feedback, formulate hypotheses, and propose actions or design changes. | Serve as the authoritative numerical physics solver or silently invent missing physical data. |
| **World model** | Represent entities, identity, geometry, relationships, properties, constraints, and the current state of the system. | Be conflated with the simulator that computes physical behaviour. |
| **Spatial and 3D layer** | Manage geometry, coordinate frames, scene construction, and mappings between represented entities and simulated objects. | Treat visual plausibility as proof of physical correctness. |
| **Physics engine** | Compute behaviour for a configured physical system under defined assumptions and conditions. | Establish that the simulated assumptions match the real world. |
| **Feedback layer** | Convert raw outputs into structured observations that the reasoning system can use. | Hide solver warnings, failed runs, missing values, or uncertainty. |
| **Orchestrator** | Coordinate components, validate proposals, manage loop state, enforce limits, and record each iteration. | Allow unconstrained model output to become simulator input or consequential action. |
| **Evaluation and experiment records** | Track configurations, results, metrics, and comparisons against analytical, benchmark, or empirical references. | Treat an unverified result as validated evidence. |

These components should communicate through explicit, documented interfaces. The LLM, world-model implementation, physics engine, and 3D framework should be replaceable independently where practical.

## Architectural principles

- **Separate reasoning, representation, and computation.** Language-based reasoning proposes and interprets. The world model represents the system. The physics engine computes simulated behaviour.
- **Keep the loop explicit.** Every iteration should have identifiable inputs, proposals, state changes, outputs, and a recorded result.
- **Preserve evidence provenance.** Distinguish model-generated claims, simulator outputs, analytical references, and measurements from physical experiments.
- **Make physical quantities unambiguous.** Record units, coordinate frames, sign conventions, initial conditions, boundary conditions, and relevant solver settings.
- **Validate before execution.** Check schemas, parameter ranges, dimensions, constraints, and resource limits before accepting a model-generated proposal.
- **Preserve failures and diagnostics.** A failed or non-convergent simulation is an outcome to report, not a result to silently discard or reinterpret as valid.
- **Prefer reproducibility.** Record enough configuration and state information to understand and, where possible, reproduce each run.
- **Keep humans able to inspect the process.** Important assumptions, parameter changes, experiment choices, and consequential operations should be reviewable.
- **Build modularly, validate narrowly.** Demonstrate one complete and measurable loop before expanding the number of domains, engines, or model types.

## Evidence and validation

NovaLoop must keep three categories of information separate:

1. **Prediction:** a model-generated expectation or claim made before the relevant simulation or experiment.
2. **Simulation result:** an output produced by a specified simulator using recorded inputs, assumptions, and numerical settings.
3. **Experimental observation:** a measurement obtained from a physical experiment or another identified empirical source.

A simulation can test the consequences of its configured assumptions. It does not, by itself, prove that those assumptions accurately describe the physical world. Agreement with an analytical solution or benchmark validates a particular implementation or test case within the benchmark's scope. Empirical claims require appropriate experimental evidence.

## Initial development direction

The first prototype should demonstrate one complete, constrained, reproducible loop. It should be small enough that its behaviour can be understood and its outputs checked independently.

A simple mechanical system, such as a mass-spring system or a loaded beam, is a candidate starting point. The specific problem and acceptance criteria remain to be agreed. The initial sequence should establish a reliable simulation and evaluation path before introducing LLM-driven iteration:

1. Define the physical problem, variables, units, assumptions, and measurable success criteria.
2. Create an explicit representation of the initial world state.
3. Run a deterministic baseline simulation through an engine adapter.
4. Normalize and record outputs, diagnostics, and configuration.
5. Compare results with an analytical solution or trusted benchmark.
6. Add the compact LLM through a structured proposal interface.
7. Return validated simulation feedback to the LLM and demonstrate traceable iterative revisions.
8. Expand the world model and engineering workflow only when the prototype demonstrates a need.

The first prototype is not intended to establish general physical intelligence, replace experimental validation, or automate control of real-world equipment.

## Current architecture and roadmap

The architecture and development plan are documented separately:

- [Architecture overview](docs/architecture.md): component responsibilities, proposed data flow, interface principles, evidence distinctions, prototype boundary, and unresolved architecture choices.
- [Roadmap](docs/roadmap.md): staged development from foundations and a minimal physical loop through language-model integration, world-model development, engineering workflows, and scientific exploration.

These documents describe the current working direction. Proposed components and diagrams are not evidence that those components have already been implemented.

## Technology choices and open questions

The implementation language is Rust ([decision record](docs/decisions/0001-implementation-language.md)). NovaLoop is intentionally not committed to a particular LLM provider, world-model technique, physics engine, or rendering framework at this stage. These choices should follow a documented comparison against the first prototype's requirements.

Among the questions still to resolve are:

- Which physical problem provides the clearest first validation target?
- What are the minimum world-state and proposal schemas?
- Which physics engine and 3D framework best fit the selected problem, given the Rust implementation language?
- How should state updates, identity mapping, and experiment history be represented?
- What uncertainty information can each component provide, and how should it be communicated?
- Which parts of the world model should initially be explicit and deterministic, and where might learned representations become useful?
- What evidence and acceptance criteria are required before expanding to another physical domain?

Do not present an unresolved option as an adopted project decision. Record the reasoning and trade-offs when a choice is made.

## Development and contribution guidance

Contributors and coding agents should treat this README, the architecture overview, and the roadmap as the project's current source of direction.

Before making changes:

- Read the relevant project documentation and inspect the existing repository and implementation.
- Identify whether a statement is an established principle, an agreed decision, a proposal, or an open question.
- Preserve the separation between the LLM, world model, spatial layer, physics engine, feedback, and orchestration responsibilities.
- Prefer small, reviewable changes that support a stated prototype requirement.
- Do not introduce a framework, service, model dependency, or physics engine solely because it is familiar or convenient. Explain why it is needed and what alternatives were considered.
- Do not silently change the project scope, redefine its central concept, or turn a proposed design into an assumed requirement.
- For significant architectural or dependency choices, document the problem, options, trade-offs, and consequences before treating the choice as settled.
- Keep implementation, documentation, tests, and roadmap status consistent. Mark work complete only when it exists and has been checked.
- Add tests for schemas, conversions, units, validation, state transitions, and adapter behaviour where applicable.
- Report what changed, what was tested, what remains incomplete, and any assumptions or risks. Never claim that a simulation or feature was validated if it was only implemented or executed once.

When information is missing, inspect the repository and documentation first. If a decision materially affects the architecture or project direction and cannot be derived from the existing material, surface the question rather than inventing the user's intent.

## Repository status

NovaLoop is in the architecture and prototyping stage. The repository contains project documentation, the Apache License 2.0, a Rust workspace, and an analytical reference solution for the first prototype problem (a mass-spring-damper, see [prototype specification](docs/prototype-spec.md)). No simulator or physics engine, world model, or LLM adapter is implemented. No particular model, physics engine, or 3D framework should be described as selected until that decision has been made and documented.

## Building and testing

```
cargo test
```

The workspace has been built and tested with Rust 1.75 only; a minimum supported version has not been set.

## License

NovaLoop is distributed under the Apache License 2.0. See [LICENSE](LICENSE).

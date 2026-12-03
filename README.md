# NovaLoop

**A modular intelligence architecture for physical-world reasoning, scientific exploration, and engineering design.**

NovaLoop explores a closed-loop system in which a compact language model reasons about objectives and experiments, a world model represents the environment, and a 3D physics simulator evaluates proposed actions. Simulation results are translated back into structured feedback so the reasoning system can revise its hypotheses, plans, and designs.

The goal is to build a reusable framework that connects language-based reasoning with physically grounded models and measurable outcomes.

## Core idea

1. **Reason:** An LLM interprets an objective and proposes a hypothesis, action, or design.
2. **Represent:** The world model maintains the relevant entities, geometry, properties, constraints, and current state.
3. **Simulate:** A physics engine evaluates the proposed configuration under defined conditions.
4. **Observe:** The system collects measurements, events, and simulation diagnostics.
5. **Feedback:** A feedback layer converts results into structured information the LLM can inspect.
6. **Iterate:** The LLM updates its reasoning and proposes another experiment or design revision.

This loop supports both physical-world understanding and practical engineering workflows.

## Architectural principles

- **Separate representation from simulation.** The world model describes the system and its state; the physics engine computes behaviour.
- **Keep claims traceable.** Distinguish model predictions, simulated results, and experimentally validated observations.
- **Use explicit interfaces.** LLMs, world models, physics engines, and 3D backends should be replaceable independently.
- **Measure before claiming.** Record assumptions, units, initial conditions, solver settings, and outputs.
- **Start narrow, design for extension.** Validate the loop on a small physical system before expanding domains.
- **Keep humans in control.** Make experiments, parameter changes, and consequential actions inspectable.

## Initial scope

The first prototype should demonstrate one complete loop on a constrained engineering problem. A simple mechanical system, such as a loaded beam or a mass-spring system, is a useful candidate because its inputs and outputs can be measured and checked.

The initial prototype is not intended to claim general physical understanding or replace experimental validation.

## Proposed system components

| Component | Responsibility |
|---|---|
| LLM adapter | Convert objectives and observations into structured reasoning and proposed actions |
| World model | Represent entities, relationships, properties, constraints, and state |
| Spatial layer | Manage geometry, coordinate frames, and 3D scene descriptions |
| Physics adapter | Configure and execute simulations through a selected engine |
| Feedback layer | Normalize measurements, events, uncertainty, and diagnostics |
| Orchestrator | Manage the loop, execution order, limits, and stopping conditions |
| Evaluation | Compare predictions and outcomes against known analytical or experimental references |
| Experiment records | Preserve configurations, assumptions, outputs, and iteration history |

See [the architecture overview](docs/architecture.md) and [the roadmap](docs/roadmap.md).

## Repository status

NovaLoop is at the architecture and prototyping stage. Specific model providers, world-model techniques, simulation engines, and 3D frameworks have intentionally not been selected yet.

## Contributing

Early contributions should focus on clarifying interfaces, defining measurable prototype requirements, and validating the feedback loop. See the roadmap before proposing implementation choices.

## License

NovaLoop is distributed under the Apache License 2.0. See [LICENSE](LICENSE).

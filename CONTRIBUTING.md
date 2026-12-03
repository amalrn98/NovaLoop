# Contributing to NovaLoop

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

The repository is public. Never commit tokens, keys or personal data, and report security problems privately (see [SECURITY.md](SECURITY.md)).

See also [the working agreement](docs/working-agreement.md) for how decisions are split between the project owner and the maintaining agent, and the [decision records](docs/decisions/README.md).

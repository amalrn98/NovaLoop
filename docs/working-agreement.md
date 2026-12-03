# Working Agreement

How work on this repository is divided between the project owner and Claude. Adopted 2026-12-03.

## Scope of autonomy

Claude may pick up roadmap work, make micro-level decisions, open pull requests, and merge them. The project owner is called in for macro-level strategic decisions.

## Micro-level (Claude decides)

- Module and crate layout, naming, internal APIs, and refactors
- Test design, and numeric tolerances within the bounds set by `docs/prototype-spec.md`
- Field-level details of schemas and record formats inside an already agreed direction
- Small, well-understood dependencies with permissive licenses, with the reason stated in the PR
- Tooling: formatting, linting, CI, scripts
- Documentation, and updates to status that reflect verified work

## Macro-level (ask the project owner first)

- Choosing the physics engine, LLM runtime or provider, or 3D framework (records 0002 and later)
- Choosing the world-model representation approach, or adopting learned components
- Adding a heavyweight, copyleft, or hard-to-replace dependency
- Changing the project scope, the central concept, the roadmap phases, or the non-goals
- Anything that affects evidence and validation claims, or that touches real-world equipment
- Changing the license, the repository visibility, or access
- Anything irreversible or hard to undo
- Any case where the right choice depends on the owner's intent and cannot be derived from the repository

When unsure which level a decision belongs to, treat it as macro.

## Pull request rules

- One focused change per branch and PR. No direct pushes to `main`.
- Before merging: `cargo test`, `cargo clippy --all-targets -- -D warnings`, and `cargo fmt --check` pass.
- The PR description states what changed, what was checked, what was not checked, and any assumptions.
- Roadmap items are ticked only when the work exists and has been checked.
- Results are described as validated only when compared against the stated reference, within the stated scope.
- Open decisions stay marked Open until the owner accepts them. Decisions made by Claude under this agreement are recorded in the PR description or in a decision record.

## Record keeping

- Decision records live in `docs/decisions/`.
- Rationale that only the owner can give is left as a marked placeholder and not invented.
- Every working session ends with an entry in the session log of `docs/handoff.md`, added in the session's last PR. The owner asked for this on 2026-12-03.

# Handoff and Current State

Read this first when picking the project up in a new session. It is kept short and updated whenever state changes. Last updated 2026-12-03.

## What exists

- `crates/novaloop-core`: units, world state, reference solution, baseline simulator, normalizer, experiment records, proposal schema and validation, orchestrator loop. Runs without any C library.
- `crates/novaloop-mujoco`: MuJoCo adapter (pinned `mujoco-rs`, MuJoCo C library fetched by `scripts/setup-mujoco.sh`).
- `crates/novaloop-llm`: OpenAI-compatible HTTP adapter and `examples/settling_task.rs`.
- Branches `spike/rapier` and `spike/mujoco` hold the engine comparison code. They are not merged on purpose.

Phases 0 to 2 are built and tested with mocks. No real language model has been run. See `docs/roadmap.md` for the exact checkboxes.

## Decisions

| Record | Outcome |
|---|---|
| 0001 | Rust |
| 0002 | MuJoCo |
| 0003 | Model behind an OpenAI-compatible HTTP server; llama.cpp first |
| 0004 | Qwen3-4B-Instruct-2507, provisional until a real run |
| 0005 | Proposed: world-model representation and scene linkage. Owner has not decided. |

## Waiting on the owner

1. Real-model run: follow `docs/running-with-a-model.md` (0.8B smoke test, then the 4B model) and send back `record.json` plus the hardware used. This closes the last open Phase 2 item and confirms which `response_format` form the server enforces.
2. Review `docs/prototype-spec.md` (still marked Draft) so the Phase 0 item "agree on the first prototype problem and acceptance criteria" can be ticked.
3. Decide 0005 before any Phase 3 code is written. The working agreement lists the world-model approach and 3D framework as macro decisions.
4. "Compare candidate 3D frameworks" in Phase 0 is still open and is folded into 0005. The Rapier and MuJoCo comparison was for physics engines, not scene frameworks.

## How work is done here

- Rules are in `docs/working-agreement.md`: micro decisions are Claude's, macro decisions go to the owner.
- One branch and PR per change. CI runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test --workspace`. Merge only after the checks on the PR's own head commit are green.
- Plain `cargo test` covers the core crate only. To test the MuJoCo adapter locally, run `scripts/setup-mujoco.sh <dir>` and export the variable it prints.
- Roadmap boxes are ticked only for work that exists and was checked. Results are called validated only against the stated reference.
- Writing style requested by the owner: plain, direct prose, no em dashes.

## Environment notes

- GitHub pushes and pull request creation need a token the owner provides per session. Settings such as repository description and topics were blocked for the agent and were set by the owner.
- Outbound network from the agent sandbox is limited to package registries and GitHub, so model downloads and real-model runs happen on the owner's machine.

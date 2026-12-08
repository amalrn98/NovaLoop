# Handoff and Current State

Read this first when picking the project up in a new session. It is kept short and updated whenever state changes. At the end of every working session, add an entry to the session log below in the same PR as that session's last change.

## What exists

The repository is public and open source (owner, 2026-12-03). Do not commit tokens, local paths or personal data. `SECURITY.md` gives the private reporting route.

- `crates/novaloop-core`: units, world state, reference solution, baseline simulator, normalizer, experiment records, proposal schema and validation, orchestrator loop, and the Phase 3 to 5 modules: `graph` (world model), `design` (engineering workflows), `hypothesis` (scientific exploration). Runs without any C library.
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
| 0005 | Property-graph world model, MuJoCo-only scene linkage (owner chose, 2026-12-03) |

## Waiting on the owner

1. Real-model run: follow `docs/running-with-a-model.md` (0.8B smoke test, then the 4B model) and send back `record.json` plus the hardware used. This closes the last open Phase 2 item and confirms which `response_format` form the server enforces.
2. Phase 5 "domain-specific modules" is deliberately not started: it needs evaluation criteria first, which are the owner's to set.
3. Everything in Phases 3 to 5 is tested on the mass-spring-damper with simulated data. Nothing has been checked against empirical data or a second physical system.
4. Revoke the GitHub token when the owner ends the session.

## How work is done here

- Rules are in `docs/working-agreement.md`: micro decisions are Claude's, macro decisions go to the owner.
- One branch and PR per change. CI runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test --workspace`. Merge only after the checks on the PR's own head commit are green.
- Plain `cargo test` covers the core crate only. To test the MuJoCo adapter locally, run `scripts/setup-mujoco.sh <dir>` and export the variable it prints.
- Roadmap boxes are ticked only for work that exists and was checked. Results are called validated only against the stated reference.
- Writing style requested by the owner: plain, direct prose, no em dashes.

## Environment notes

- GitHub pushes and pull request creation need a token the owner provides per session. Settings such as repository description and topics were blocked for the agent and were set by the owner.
- Outbound network from the agent sandbox is limited to package registries and GitHub, so model downloads and real-model runs happen on the owner's machine.

## Session log

### 2026-12-08 (session 2, cleanups and live graph)

- Done: removed the committed `MUJOCO_LOG.TXT` and ignored it; fixed stale status lines in the README and prototype spec. Added `orchestrator::StepHook` and `run_settling_task_with_hook`; `graph_link::GraphHook` commits each simulated iteration to the world graph while the loop runs. `run_settling_task_on_graph` now uses it and also checks the live history equals the replay of the record. Started a separate cloud session on branch `claude/real-model-run` for the real-model run on CPU.
- Verified: core tests (99) and clippy on the core and LLM crates. New tests: the graph holds each accepted damping value at the iteration it was simulated, rejected replies add no version, and a refusing hook stops the run with the step kept in the record.
- Not verified: MuJoCo crate tests were not run in this session (its code is unchanged and uses the unchanged `run_settling_task`).
- Still open: the model is still given the Phase 1 world state, not the graph itself. Changing what the model sees changes the prompt, so it should wait for the real-model results.

### 2026-12-03 (session 1, remaining items and public release)

- Done: `run_settling_task_on_graph` (graph in, record and checked graph history out). `optimize_coordinate` for several variables, with a two-variable reference problem checked against the closed form. A second graph schema (`two_mass_chain`) showing the graph is not tied to one system. SECURITY.md, README and CONTRIBUTING updated for the public repository.
- Verified: all tests, fmt and clippy in CI. No token or secret appears in the repository files or history (searched for token prefixes).
- Not verified or not done: the loop internals still run on the Phase 1 world state, so the graph is built from the record afterwards. The second schema has no simulator, so it shows the schema and history machinery only, not a second physical system. A code of conduct was not added (the owner can choose one). Real model, empirical data and domain modules remain open.
- First thing next session: the real-model run (`docs/running-with-a-model.md`), then decide what the results change.

### 2026-12-03 (session 1, connecting the phases)

- Done: owner confirmed the prototype spec (now Accepted) and the 3D framework item (closed, MuJoCo only). `graph_link::replay_into_graph` rebuilds an experiment record as graph versions and checks each step against the record. Phase 4 optimizer and Phase 5 predictions and experiment ranking checked on MuJoCo against the baseline. Phase 0 is complete.
- Verified: replay on baseline and MuJoCo runs, including a record with unparseable and rejected requests; a graph for another system and a tampered record are refused. MuJoCo and baseline give the same damping (within 0.02) and the same experiment ranking.
- Not verified: the live model loop still runs on the Phase 1 world state; the graph is built after the fact from the record. Real model, empirical data and any second system are untested.
- Next if continuing: run the loop directly on the graph; add a second simulated system; multi-variable optimization.

Newest first. One entry per working session: date, what was done (with PR numbers), what was verified, what was not, and what is left or waiting. Keep entries short and factual.

### 2026-12-03 (session 1, Phases 3 to 5)

- Done: decision 0005 accepted (owner: property graph, MuJoCo only). Phase 3 world model `graph` with MuJoCo parameter readback (PR #21). Phase 4 `design` with two closed-form reference problems (PR #22). Phase 5 `hypothesis` (this PR, #23). README and roadmap updated.
- Verified: fmt, clippy -D warnings and all tests in CI on each PR. Optimizer results match scans of the closed-form solution (0.05 on the damping value, 2 percent on settling time). MuJoCo model parameters read back equal the graph.
- Not verified: any real language model; empirical data (all Phase 5 data is synthetic and labeled simulated); MuJoCo in the Phase 4 and 5 workflows (baseline simulator used); any system other than the mass-spring-damper. The optimizer gives no global-optimum proof.
- Waiting on owner: the real-model run, review of the prototype spec, the 3D framework item, evaluation criteria for domain modules.

### 2026-12-03 (session 1, model choice and handoff)

- Done: model research and decision 0004 (Qwen3-4B-Instruct-2507, provisional; PR #18). Handoff doc and Proposed decision 0005 (PR #19). Session log rule added (this PR).
- Verified: the model license (`apache-2.0`) from the model card front matter. CI green on each merged PR.
- Not verified: any real-model behavior. Benchmark figures in 0004 are the vendor's.
- Waiting on owner: real-model run, review of the prototype spec, decision on 0005.

### 2026-12-02 to 2026-12-03 (session 1, earlier)

- Done: repository foundation, README and CONTRIBUTING, working agreement. Decisions 0001 (Rust), 0002 (MuJoCo, after Rapier and MuJoCo spikes), 0003 (HTTP model server). Core crate (units, world state, reference, baseline, normalizer, records), MuJoCo adapter, Phase 2 proposal schema and validation, HTTP adapter, orchestrator loop, runnable example and guide (PRs #8 to #17).
- Verified: tests pass in CI (fmt, clippy, test) and against the analytical solution; MuJoCo adapter meets the stated tolerances; example run against a mock server reached the target in 3 iterations.
- Not verified: any real language model.

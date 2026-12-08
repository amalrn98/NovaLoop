# Handoff and Current State

Read this first when picking the project up in a new session. It is kept short and updated whenever state changes. At the end of every working session, add an entry to the session log below in the same PR as that session's last change.

## What exists

The repository is public and open source (owner, 2026-12-03). Do not commit tokens, local paths or personal data. `SECURITY.md` gives the private reporting route.

- `crates/novaloop-core`: units, world state, reference solution, baseline simulator, normalizer, experiment records, proposal schema and validation, orchestrator loop, and the Phase 3 to 5 modules: `graph` (world model), `design` (engineering workflows), `hypothesis` (scientific exploration). Runs without any C library.
- `crates/novaloop-mujoco`: MuJoCo adapter (pinned `mujoco-rs`, MuJoCo C library fetched by `scripts/setup-mujoco.sh`).
- `crates/novaloop-llm`: OpenAI-compatible HTTP adapter and `examples/settling_task.rs`.
- Branches `spike/rapier` and `spike/mujoco` hold the engine comparison code. They are not merged on purpose. All other branches were deleted on 2026-12-08; only `main` and these two remain.

Phases 0 to 2 are built. The loop has been run against two small real models (2026-12-08, `experiments/2026-12-real-model-run/`); neither reached the target. See `docs/roadmap.md` for the exact checkboxes.

## Decisions

| Record | Outcome |
|---|---|
| 0001 | Rust |
| 0002 | MuJoCo |
| 0003 | Model behind an OpenAI-compatible HTTP server; llama.cpp first |
| 0004 | Qwen3-4B-Instruct-2507, still provisional after the first run (target not reached) |
| 0005 | Property-graph world model, MuJoCo-only scene linkage (owner chose, 2026-12-03) |

## Waiting on the owner

1. Real-model run: done on 2026-12-08 with small models (see the session log). Next model evaluation: a capable model on a GPU, against the hardened loop, when the owner has the hardware. The workflow `.github/workflows/real-model-run.yml` is for CPU runs.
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
- Model downloads into the agent sandbox were refused in session 2. Real-model runs go through the GitHub Actions workflow `.github/workflows/real-model-run.yml` (CPU runner, about 3 minutes for the 1.5B model and 16 minutes for the 4B model per run). Changes to that workflow are made by the owner.

## Session log

### 2026-12-08 (session 2, loop hardening)

- Owner direction: NovaLoop is a research prototype. The priority is a sound, hardened core feedback loop. No more runs on small models on weak hardware; the next model evaluation should use a capable model on a GPU.
- Done: feedback entries are now self-contained. A simulated entry carries `applied` (the simulated change), `goal` (`GoalCheck`: observed, target, relative error, tolerance, met / above / below) and `repeat_of_iteration`. Rejected entries carry the proposed change. A failed model call is recorded and fed back as `ModelError`, and the run stops only after `MAX_CONSECUTIVE_MODEL_ERRORS` (2) in a row. The objective text tells the model about these fields. README marks the project as a research prototype and summarizes the first run; the architecture doc describes the feedback contract.
- Verified: 100 core tests and 8 llm tests pass (new tests: feedback contents and JSON shape, repeat detection, rejected proposals, one model error recovered, consecutive errors stop the run, goal classification at the tolerance edges). fmt and clippy -D warnings for the core and llm crates. The MuJoCo crate was not built locally (no library in this container); it does not use the changed types, and CI builds it.
- Not verified: the hardened loop with any real model.
- Branches: at the owner's request all work was merged into `main` directly (this branch and `claude/sweet-edison-f2gb78`, the live-graph work), and the owner deleted every other branch except the two engine spikes. Core 102 tests and llm 8 tests pass on the merge.

### 2026-12-08 (session 2, first real-model run)

- Done: first real-model runs of the settling task, on a GitHub-hosted CPU runner (workflow `.github/workflows/real-model-run.yml`, added by the owner because pushing it from the agent session was refused). Qwen2.5-1.5B-Instruct and Qwen3-4B-Instruct-2507, both Q4_K_M, llama.cpp server v1.1.1, each with both `response_format` forms. Added `ResponseFormat::JsonObject` and `--response-format` (llama-cpp-python 0.3.38 rejects the nested form) and `--timeout-s`. Phase 2 item "demonstrate multiple iterations" ticked. Evidence and analysis in `experiments/2026-12-real-model-run/`.
- Verified: 6 to 8 iterations per run. Every reply parsed (29 of 29 complete replies), and every proposal was within limits. The llama.cpp server accepted both schema forms; replies follow the schema's key order, which suggests constrained decoding. fmt, clippy and tests pass for the core and llm crates.
- Not achieved: no run reached the target (best 1.488 s against 1.4 s). The 1.5B model repeated itself. The 4B model raised damping past the target and mismatched earlier values in its rationales.
- Found: `FeedbackOutcome::Simulated` does not include the simulated change, so the model cannot tell which damping produced which result.
- Next: done in the following entry (feedback fix). Decision 0004 waits for a GPU run. The target has an overdamped solution (c between 30 and 40) as well as c = 5.25; the prototype spec mentions only the latter.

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

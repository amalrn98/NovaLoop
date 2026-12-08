# Real-model run, 2026-12-08

The settling-time task was run against two real language models on a CPU. Both models ran for several iterations, received simulation feedback, and changed their proposals. Neither reached the target.

## How to read these results

This run tested the loop, not the models' potential. Both models are small (1.5B and 4B parameters), quantized to 4 bits, and ran on a 4-CPU machine with no GPU. They were chosen because they fit that hardware. The results say that the loop works end to end with a real model and show where the loop itself was weak. They say little about what a capable model would do in the same loop, and they are not a benchmark of these models either (one run per setting, one task, one prompt). No further runs on this class of model and hardware are planned.

## Setup

| Item | Value |
|---|---|
| Where | GitHub Actions run [48016341756](https://github.com/amalrn98/NovaLoop/actions/runs/48016341756), workflow `.github/workflows/real-model-run.yml`, one job per model and `response_format` form |
| Hardware | GitHub-hosted `ubuntu-latest` runner: 4 CPUs (AMD EPYC 9V74 or Intel Xeon Platinum 8573C, by job), 15 GB RAM, no GPU, Ubuntu 26.04.1 |
| Server | llama.cpp `llama-server`, release tag `v1.1.1` (build reports `1.1.1-dev`, commit `1579b02`), built from source on the runner. Flags: `-c 8192 --threads 4 --jinja` |
| Client | `examples/settling_task.rs`, `--timeout-s 600`, otherwise defaults: temperature 0, seed 0, `max_tokens` 1024, target 1.4 s, tolerance 5 %, 8 iterations, RK4 baseline simulator |
| Model 1 | `Qwen/Qwen2.5-1.5B-Instruct-GGUF`, file `qwen2.5-1.5b-instruct-q4_k_m.gguf`, revision `91cad511`, Q4_K_M, sha256 `6a1a2eb6…407e`, license apache-2.0 |
| Model 2 | `unsloth/Qwen3-4B-Instruct-2507-GGUF`, file `Qwen3-4B-Instruct-2507-Q4_K_M.gguf`, revision `a06e946b`, Q4_K_M, sha256 `3605803b…e597`, license apache-2.0 (decision 0004's model) |

Full hashes, revisions and hardware per job are in `runs/*/environment.txt`. The weights were downloaded on the runner and are not in the repository.

## Results

Damping proposed (N s/m) and resulting settling time per iteration. The start is c = 2 N s/m. The target is 1.4 s, accepted between 1.33 and 1.47 s. The reference solution in the prototype spec is c = 5.25 N s/m.

| Run | Iterations | Stop reason | Wall time |
|---|---|---|---|
| 1.5B, `json_schema` | 10→0.808, 15→0.575, 20→0.584, 10→0.808, 10→0.808, then a reply cut off at `max_tokens` | model error at iteration 6 | 142 s |
| 1.5B, `json_object` | 10→0.808, 15→0.575, 10→0.808, 15→0.575, 15→0.575, 10→0.808, 10→0.808, 10→0.808 | iteration limit | 173 s |
| 4B, `json_schema` | 10→0.808, 15→0.575, 30→1.066, 40→1.488, 50→1.896, 80→3.093, 100→3.883, 120→4.671 | iteration limit | 974 s |
| 4B, `json_object` | 10→0.808, 15→0.575, 30→1.066, 40→1.488, 50→1.896, 75→2.895, 100→3.883, 120→4.671 | iteration limit | 991 s |

Printed output: `runs/*/run-output.txt`. Full records (raw model text, predictions, every simulation): `runs/*/record.json`.

## Answers to the questions in `docs/running-with-a-model.md`

**Does the server enforce the schema, and in which form?** The llama.cpp server accepted both forms. All 29 complete replies parsed as valid proposals (the 30th request was cut off at `max_tokens` and recorded as a model error); there were no `Unparseable` outcomes. Every reply lists its keys in alphabetical order (`assumptions`, `changes`, `predicted`, `rationale`, `reject_if`, `schema_version`). That is the order of the `properties` object in the schema we send, not the order of the `required` list or of the prompt. This is indirect evidence that decoding was constrained by the schema in both forms; the server log excerpts do not state it. By contrast, llama-cpp-python 0.3.38 rejects the nested `json_schema` form outright (see `response-format-check.txt`).

**Does the model revise from feedback or repeat itself?**
- Qwen2.5-1.5B repeats itself. It alternates between 10 and 15 N s/m and settles on 10. Its rationales contradict each other between iterations (damping "inversely proportional to the square of the settling time", then "directly proportional to the square root").
- Qwen3-4B revises every time, but in one direction only. In iteration 1 it derived c ≈ 5.72 N s/m from ζ ≈ 4/(T·ωn), close to the reference 5.25, then "rounded" it to 10. From then on it kept raising damping. At 40 N s/m it was 6 % from the target (1.488 s), on the overdamped side, then moved further away.
- Its rationales refer to earlier iterations but pair the wrong damping values with the observed settling times. For example, iteration 6 says 50 N s/m gave 0.808 s "(iteration 1)". See the finding below.

**Does it stay within limits?** Yes. All 29 proposals changed only damping, used `N s/m`, and stayed between 0 and 200. There were no rejections.

**Was the target reached?** No, in all four runs. The best result was 1.488 s (relative error 0.063) by the 4B model at 40 N s/m.

## Finding: the feedback does not say which damping produced each result

`FeedbackOutcome::Simulated` carries the observations and notes of each run but not the change that was simulated. The current damping appears only in the world state, so the model has to remember or reconstruct which value gave which settling time. The 4B model's rationales show exactly this failure: they assign observed settling times to damping values that were never tested. **Fixed after this run.** Each simulated feedback entry now carries the applied change, the task's goal check (relative error, and whether the result is above or below the target) and a flag when the same system was already simulated. A single failed model reply is reported back instead of ending the run. See `docs/architecture.md`, Orchestrator. The runs above used the earlier feedback format.

A second observation: the target has two solutions. One is underdamped (c ≈ 5.25) and the other overdamped (somewhere between 30 and 40 N s/m, where the settling time crosses 1.4 s). The 4B model's trend from 30 to 40 was approaching the overdamped one. The prototype spec names only the underdamped value.

## What was and was not verified

- Verified: the loop ran end to end against two real models for 6 to 8 iterations each. Every request, raw reply, proposal, prediction and simulation was recorded. All proposals stayed within limits. The 4B model changed its proposal at every iteration.
- Not verified: that a model can reach the target. Any behavior at a nonzero temperature or with another seed. Behavior with other prompts, or with feedback that names the simulated value. Schema enforcement as a server-side fact (only inferred from key order). Memory use.
- One run per configuration. With temperature 0 and seed 0, a rerun should give the same output on the same build, but that was not checked.

## Reproducing

Push a change to `.github/workflows/real-model-run.yml` on this branch, or start it from the Actions tab (`workflow_dispatch`). To run locally with the llama.cpp server:

```
llama-server -m <file.gguf> --host 127.0.0.1 --port 8080 -c 8192 --jinja
cargo run --release -p novaloop-llm --example settling_task -- \
    --url http://127.0.0.1:8080 --model <name> --timeout-s 600 --out record.json
```

For llama-cpp-python add `--response-format json_object`.

## History of this attempt

The run was first attempted inside the agent's own sandbox. llama-cpp-python 0.3.38 installed and built, but model downloads were refused there (first by the network allowlist, then by the session's automated permission check), so no model ran in the sandbox. The owner then added the workflow to the repository by hand, and the runs above happened on GitHub's runner. The first workflow run (48015797629) failed while fetching a prebuilt llama.cpp release. The workflow now builds the server from source.

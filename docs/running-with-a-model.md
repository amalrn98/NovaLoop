# Running the settling-time task with a real model

This was first done on 2026-12-08; results are in `experiments/2026-12-real-model-run/`. The same runs can be repeated on a GitHub-hosted runner with `.github/workflows/real-model-run.yml`. The steps below are for running on your own machine.

## 1. Start an OpenAI-compatible server

NovaLoop talks to any server that offers `POST /v1/chat/completions`. The first target is the llama.cpp server (decision 0003). Its README shows this form:

```
llama serve -hf <huggingface model repository in GGUF format>
```

Older builds name the program `llama-server` and take `-m <file.gguf>`. Check the README of the version you installed. The first model is Qwen3-4B-Instruct-2507 (decision 0004). Any other small instruction-tuned model that supports JSON output also works. Check a model's license before relying on it.

Note the address the server prints (llama.cpp's default is port 8080).

## 2. Run the task

```
cargo run -p novaloop-llm --example settling_task -- \
    --url http://127.0.0.1:8080 --model <any name> --out record.json
```

The llama.cpp server (release v1.1.1) accepted both the default nested form and `--response-format json_object`. For the llama-cpp-python server (`python -m llama_cpp.server`), add `--response-format json_object`: it rejects the default nested form with HTTP 422 (checked against version 0.3.38, see `experiments/2026-12-real-model-run/`).

Options: `--target` (settling time in seconds, default 1.4), `--tolerance` (relative, default 0.05), `--max-iterations` (default 8). If the server needs a key, set `NOVALOOP_API_KEY`.

The simulator is the RK4 baseline, so no MuJoCo library is needed.

## 3. What to look for

The program prints one line per request and writes the full record to `record.json`. The record keeps the model's raw text, the model name and build the server reported, every rejection reason, the predictions (separate from simulation results), and why the run stopped.

Questions this run should answer:
- Does the server enforce the proposal schema? The adapter sends the OpenAI-style nested form `response_format.json_schema.schema`. If the model returns prose or invalid JSON, the record shows `Unparseable` and the server may be ignoring that form. Try the flatter form shown in the llama.cpp server README and report which one works.
- Does the model revise its damping from the feedback, or repeat itself?
- Does it stay inside the limits (0 to 200 N s/m, damping only)?
- Is the target reachable? Settling time is a step function of damping (see `docs/prototype-spec.md`), so a target can fall in a gap.

Send back the `record.json` or the printed lines and any server error text. Remove nothing from the record before sharing it other than anything you consider private.

# Real-model run, 2026-12-08: not completed

Status: **blocked before the model run.** No language model was run. The Phase 2 item "demonstrate multiple iterations in a bounded task" stays open.

## What was planned

Run `examples/settling_task.rs` against a llama.cpp-based OpenAI-compatible server on the agent's cloud container, first with a small Qwen model, then with Qwen3-4B-Instruct-2507 (decision 0004).

## Hardware

Cloud container: 4 CPUs, 15 GB RAM, no GPU, Linux.

## Server

- `llama-cpp-python[server]` 0.3.38, installed with pip into a virtual environment and built from source for CPU (`CMAKE_ARGS="-DGGML_NATIVE=ON"`). The build succeeded.
- The server was not started, because no model file was available.

## Models chosen (not downloaded)

| Model | Repository and file | Quantization | Size | License (model card front matter) |
|---|---|---|---|---|
| Qwen2.5-1.5B-Instruct | `Qwen/Qwen2.5-1.5B-Instruct-GGUF`, `qwen2.5-1.5b-instruct-q4_k_m.gguf`, revision `91cad51170dc346986eccefdc2dd33a9da36ead9` | Q4_K_M | 1117 MB | apache-2.0 |
| Qwen3-4B-Instruct-2507 | `unsloth/Qwen3-4B-Instruct-2507-GGUF`, `Qwen3-4B-Instruct-2507-Q4_K_M.gguf`, revision `a06e946bb6b655725eafa393f4a9745d460374c9` | Q4_K_M | 2497 MB | apache-2.0 |
| Qwen2.5-0.5B-Instruct (fallback) | `Qwen/Qwen2.5-0.5B-Instruct-GGUF`, `qwen2.5-0.5b-instruct-q4_k_m.gguf` | Q4_K_M | 491 MB | apache-2.0 |

Qwen does not publish an official GGUF of Qwen3-4B-Instruct-2507 that the Hub API returned without authentication (`Qwen/Qwen3-4B-Instruct-2507-GGUF` and `ggml-org/Qwen3-4B-Instruct-2507-GGUF` answered "Invalid username or password"), so the unsloth build was the choice.

## Why it stopped

1. `huggingface.co/.../resolve/...` answers with a 302 redirect to `us.aws.cdn.hf.co`. That host was not on the environment's network allowlist, and the proxy refused the connection (403).
2. The host was added to the environment allowlist. Further download attempts were then refused by the session's automated permission check, so no weights were fetched. The agent did not try other routes around that refusal.

## What was verified without a model

The `response_format` question from `docs/running-with-a-model.md` section 3 can be partly answered for llama-cpp-python by checking its request validation directly (`response-format-check.txt`):

- The nested OpenAI form `{"type": "json_schema", "json_schema": {..., "schema": ...}}`, which the adapter sent until now, is **rejected** by llama-cpp-python 0.3.38 at request validation (`response_format.type` must be `text` or `json_object`). Every request would have come back as HTTP 422, recorded as a model error.
- The flatter form `{"type": "json_object", "schema": ...}` is **accepted**. In its chat handlers a `json_object` format with a `schema` is turned into a grammar (`LlamaGrammar.from_json_schema`), so decoding should be constrained. That last point was read from the source, not observed on a model.

Adapter change made for this: `HttpConfig::response_format` (`ResponseFormat::JsonSchema`, the default, or `ResponseFormat::JsonObject`) and the example flag `--response-format json_object`. A unit test checks the request body for both forms. The record's `settings` string names the form used.

Not verified: whether the llama.cpp C++ server enforces either form, any model behavior (revision from feedback, limits, reaching the target), speed, and memory use.

## Commands for the next attempt

```
python3 -m venv venv
CMAKE_ARGS="-DGGML_NATIVE=ON" venv/bin/pip install 'llama-cpp-python[server]'
# put the GGUF file in models/
venv/bin/python -m llama_cpp.server --model models/qwen2.5-1.5b-instruct-q4_k_m.gguf \
    --host 127.0.0.1 --port 8080 --n_ctx 8192 > server.log 2>&1 &
cargo run -p novaloop-llm --example settling_task -- \
    --url http://127.0.0.1:8080 --model qwen2.5-1.5b-instruct-q4_k_m \
    --response-format json_object --out record.json
```

With the llama.cpp C++ server (`llama-server -m <file.gguf>`), try the default form first and `--response-format json_object` second.

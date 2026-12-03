# 0003: Language-model runtime and adapter interface

Status: **Accepted**. Server process behind an OpenAI-compatible HTTP adapter (option A). llama.cpp's server is the first runtime. The model is not chosen.

## Problem

Phase 2 needs a compact language model that returns structured proposals (see `novaloop-core::proposal`) and receives simulation feedback. The architecture requires the model to be replaceable behind an adapter, and the project aims to keep compute and resource use low. This record covers how NovaLoop runs a model. It does not choose the model itself, which is a separate record.

## Requirements

- Output constrained to the proposal JSON schema where the runtime supports it. Validation in the orchestrator stays mandatory either way.
- The model, its weights and its runtime can be swapped without changing the orchestrator.
- Every call is traceable: the exact model identifier, settings, raw text returned, and any runtime error.
- Runs locally on the owner's hardware. A cloud-hosted model must remain possible later.
- Testable in CI without a model.
- Low added build and dependency cost.

## Findings

Only facts found on the cited pages are listed as verified.

### llama.cpp (C/C++), used through its server

Verified:
- MIT license. Active: the repository showed a commit dated 2026-11-23 (https://github.com/ggml-org/llama.cpp).
- Launches an OpenAI-compatible API server from the command line, for example `llama serve -hf <model>` (same page).
- The server accepts `response_format` with a JSON schema, a `json_schema` field, or a GBNF `grammar`, which constrain sampling so the output follows the schema (https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md). A third-party test reports that with reasoning on, free reasoning text precedes the constrained final answer, so the constraint applies to the final answer only (https://jacar.es/en/llama-server-openai-compatible-api-docker/).

### mistral.rs (Rust, built on Candle), used in process

Verified:
- MIT license. 76 releases; latest listed release v0.9.5 dated 2026-10-19 (https://github.com/EricLBuehler/mistral.rs).
- Rust SDK crate `mistralrs` (docs.rs showed 0.8.1, which does not match the GitHub release listing, so the crate version needs checking before use) (https://docs.rs/mistralrs).
- Automatic detection of architecture, weight format and chat template for supported Hugging Face models and GGUF files. Tool calling with grammar enforcement and strict schema mode.

### Candle (Rust ML framework)

Verified: Hugging Face project; includes LLaMA, Phi and Qwen model implementations and quantization using the llama.cpp quantized types (https://github.com/huggingface/candle). License was not checked. It is a framework, not a ready runtime, so it would mean building the serving and sampling layer ourselves.

### Not researched

Ollama, vLLM, ONNX Runtime, in-process llama.cpp bindings, hosted APIs, and the model itself (candidates seen in the sources include Qwen3 1.7B and Qwen3.5 0.8B; their licenses were not checked). Windows and macOS support of each runtime was not checked. No model has been run for this record.

## Options

| | A. Server process, OpenAI-compatible HTTP | B. In-process mistral.rs | C. In-process llama.cpp bindings |
|---|---|---|---|
| Replaceable runtime | Yes: llama.cpp, other local servers, hosted APIs | No, tied to one crate | No |
| Constrained output | JSON schema or grammar (verified for llama.cpp) | Grammar and strict schema (verified) | Not researched |
| Added to our build | An HTTP client crate | A large dependency tree, GPU build features | A binding crate and a C++ build |
| Run-time shape | Two processes | One binary | One binary |
| Main risk | Operating a second process; settings must be recorded | Fast-moving dependency; version check needed | Not assessed |

## Recommendation (made before the decision)

Option A. The adapter speaks the OpenAI-compatible chat API over HTTP and sends the proposal JSON schema for constrained decoding. The first runtime behind it is the llama.cpp server.

Reasons:
- It follows the replaceability requirement most directly. The same adapter works with other local servers and with hosted models.
- It adds one small HTTP dependency and no second native library to our build, which already carries the MuJoCo C library.
- CI can test the adapter against a small mock server, so the pipeline is covered without a model.
- The model can be changed by restarting the server with different weights.

What the adapter must record for every call: server build or version, model file identifier and hash, temperature, seed, schema sent, the raw response text, and any error. Bitwise reproducibility of model output is not assumed, especially on a GPU. Traceability comes from storing the raw text, which is the Phase 2 requirement.

What is not tested yet: any real model. This environment cannot be assumed to run one, so the first real-model check would be done on the owner's machine, with a script kept in the repository.

Choosing the model is a separate decision (0004), after the adapter works against the mock server.

## Outcome

**Decision:** Option A. The adapter (`crates/novaloop-llm`) speaks the OpenAI-compatible chat API over HTTP and sends the proposal JSON Schema as `response_format`. Selected by the project owner on 2026-12-03.

**Consequences and trade-offs:**
- The one new dependency is the `ureq` HTTP client (with TLS, so hosted endpoints stay possible).
- The adapter was tested against a local mock server only: request shape, verbatim text, truncated replies, HTTP errors, malformed bodies, unreachable server and timeout. It has not been run against llama.cpp or any model. In particular, the nested `response_format.json_schema.schema` form follows the OpenAI API, and the llama.cpp server README also shows a flatter `schema` form. The first run against a real server must confirm which one it enforces.
- Each call records the endpoint, temperature, seed, token limit and schema version, plus the model name and build fingerprint the server reports. The raw reply text is stored by the caller.
- Output is not assumed to be bitwise reproducible. Traceability comes from the stored raw text and settings.
- The API key, if any, is never stored in records or error messages.

**Not decided by this record:** the model (decision 0004), prompt wording beyond the first version, and any use of a hosted model.

## Sources

- https://github.com/ggml-org/llama.cpp
- https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md
- https://jacar.es/en/llama-server-openai-compatible-api-docker/
- https://github.com/EricLBuehler/mistral.rs
- https://docs.rs/mistralrs
- https://github.com/huggingface/candle

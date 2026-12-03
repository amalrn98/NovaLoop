# 0004: First compact language model

Status: **Accepted** (owner's choice, 2026-12-03): Qwen3-4B-Instruct-2507 is the first model. The choice is provisional until it has been run through the settling task. Replacing it is cheap because the model sits behind the adapter (decision 0003).

## Problem

Phase 2 needs one compact instruction model to propose parameter changes as strict JSON. It should run locally on modest hardware, be serveable by llama.cpp, and carry a license compatible with this Apache-2.0 repository.

## Choice

**Qwen3-4B-Instruct-2507** (https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507).

Verified on the model card:
- License: `apache-2.0` (front matter of the card's README).
- 4.0B parameters (3.6B non-embedding), 262,144-token native context.
- Non-thinking only. It does not emit `<think></think>` blocks, so replies need no reasoning-text stripping before strict parsing.
- Reported scores: IFEval 83.4, BFCL-v3 61.9. These are the vendor's numbers, not ours.
- The card states that llama.cpp, Ollama and LM Studio support the model family.
- Suggested sampling: temperature 0.7, top-p 0.8, top-k 20, min-p 0. For this task a low temperature is likely better, and the run should record whatever is used.

Not verified: any measured behavior on our task, memory use of a given quantization, and which GGUF build to use.

## Alternatives kept for comparison

- **IBM Granite 4.2 3B**: Apache 2.0 and released 2026-08-25 according to third-party pages only. Check IBM's own model card before relying on it.
- **Qwen3.5 0.8B** (`ggml-org/Qwen3.5-0.8B-GGUF`, Q4_0 563 MB, Q8_0 834 MB): a smoke test for the server, adapter and `response_format` form. Its license was not shown on the page read.
- Excluded for license reasons, per third-party reports not yet checked against the cards: Salesforce xLAM weights (CC-BY-NC-4.0) and Liquid AI LFM models (custom license).

## Consequences

- `docs/running-with-a-model.md` is the procedure for the first real run.
- The first run records, for this model: iterations to reach the target, replies that failed to parse, proposals that failed validation, and the final damping against the baseline value (c = 5.25 for a 1.4 s target).
- If the model fails on the constraint handling, move to a larger model or a second family and write a new record that supersedes this one.
- No model has been run yet. The roadmap item "demonstrate multiple iterations in a bounded task" stays open until a real run is recorded.

# Optional local evidence selection

The default host uses deterministic ranking. This experimental pack only helps pick an excerpt for a later crew pass or a task named by the owner. It has no model card in the crew picker, cannot generate a reply and has no say in tool access, review or publication. The terminal router, hosted browser and other platforms do not launch it.

## Reproduce in isolation

Use native Apple Silicon macOS 14 or newer, CPython 3.12 with current pip, Rust and Node. Run from the repository root. A clean installation contacts PyPI and Hugging Face. It verifies pinned wheel hashes and the exact publisher assets in [models.json](models.json). No model repository code is loaded.

```sh
python3.12 -IB distribution/context/install.py --destination target/context-pack
cargo build --locked -p clelie-cli
target/context-pack/env/bin/python -IB verification/context_models.py target/context-pack
node tests/context-models.e2e.cjs target/context-pack
```

The installer requires a new destination. For an offline build, add `--from-cache PATH` where PATH contains `wheels/` and one directory per model named after the last component of its repository. Keep the base Python installation available. The installer creates a private environment, checks inference and writes READY only on success. The fixture above gives isolated servers temporary home directories with a link to the pack. It tests idle release in real time, so allow at least a minute.

A reviewed host discovers a pack only at `~/.clelie/context/v1`. To deploy separately after approval, use that absolute destination in the installer. Keep this owner-controlled directory outside crew workspaces. Move the pack out of that location to disable future use. No model downloads, network listeners or new services are part of host startup.

## What runs

| Local assets | Role | Decimal MB with tokenizers |
| --- | --- | ---: |
| [Blink-8M](https://huggingface.co/minishlab/blink-8M) · MIT | Mean-pooled static embeddings for up to five alternatives | 31.4 |
| [Ettin reranker 17M](https://huggingface.co/cross-encoder/ettin-reranker-17m-v1) · Apache 2.0 | ARM64 int8 encoder, CLS pooling and publisher dense, GELU, normalization and scoring layers | 21.0 |
| [TS-Ettin-68M](https://huggingface.co/typestrict/TS-Ettin-68M) · Apache 2.0 | 8-bit two-option decision with both option orders | 78.1 |

Weights and third-party runtime packages stay outside Git. The tested installation occupied roughly 250 MiB including the isolated runtime. Review each publisher's terms before distributing model files.

Rust selects the original opening and ending of a long standing result, then up to three distinct middle passages. Only a tie at the cutoff can change. Direct goal terms, action and evidence markers, references and explicit correction words block a standing tie. A named task keeps at least 564 characters of its original 700-character preview. Only a trailing fragment after a line break can compete with a complete unseen line. Full records and paginated reads are unchanged.

The host sends a goal, 2–64 optional candidates, the number of available slots and a fresh request ID through pipes. The one shared process runs in a macOS sandbox denying network access, writes and forks, with an empty inherited environment. CPU inference uses at most 512 tokens for either neural input. Blink must find a negative cosine for the incumbent and a positive one for the alternative. The pair score must improve and both option orders must agree. The host accepts at most one index exchange from the same request and renders the original text. These checks cannot establish factual correctness.

Contention beyond 250 ms falls back to rules. Cold and warm inference limits are five seconds and 850 ms. On a stall or broken frame the host discards the child and backs off for a minute. Cancelling an in-flight pass drops its worker. An unused worker is reaped after 60 seconds. There is no persistent embedding index or change to the task journal.

See [verification results](../../verification/README.md#local-model-checks) for measured outcomes and rollout limits.

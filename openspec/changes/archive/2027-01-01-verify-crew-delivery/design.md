## Context

The browser, task helper and Studio share a revision loop. The local publisher alone can contact GitHub. Model replies, scratch files and arbitrary proof code are untrusted.

## Goals / Non-Goals

Bind a concrete game revision to a checked spec, executable examples and independent review. Keep private plans off GitHub. Rendering quality, arbitrary JavaScript equivalence and model intent remain review questions.

## Decisions

Use the built-in spec-driven schema and the real OpenSpec CLI in an isolated directory. Only the host constructs paths and task state. Preserve a copy in task evidence. Keep managed baseline specs separate from private per-pass deltas.

Use a pinned Lean kernel to check a trusted model, inspect theorem dependencies and export finite predictions. Compare Rust decisions in project tests and game behavior in isolated JavaScriptCore. Avoid executing model-supplied proof files or proposed modules in Node. Reject stale evidence, including after rebasing.

## Risks / Trade-offs

Proof assumptions can drift from the code. Make agreement tests reproducible and fail publication if required tools fail. Bounded samples may miss defects, so retain review and document the exact limits. Use one existing revision budget for failed checks and challenges.

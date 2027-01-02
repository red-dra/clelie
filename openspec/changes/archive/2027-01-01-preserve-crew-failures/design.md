## Context
A contributor can already have executed tools when a later inference fails. Replaying the whole contribution could repeat actions. An SSE error is distinct from a response with raw tool tags.

## Decisions
Retry only the failed model request with its own idle deadline and a cancellable delay. Use an allowlist of public failure categories. Apply the existing one-shot correction without tools to malformed markup. Keep provenance on interrupted contributions. Store positive decisions in owner memory and check them at publication.

## Risks / Trade-offs
A repeated inference may cost tokens. Exercise failures with synthetic streams and a local fixture. Do not infer a specific lost provider status from timing alone. Validate policy against executable checks and cover stream and approval boundaries with regression tests.

# Clelie collaboration QA and implementation plan

December 22, 2026 · Working tree · Local Ollama and offline tests

**December 23 update.** See the [revised collaboration plan](adaptive-collaboration.md) for model-selected questions, transfers, direct replies and the Redis decision. The December 22 results below describe the earlier implementation.

## What changed

| Finding | Current behavior |
| --- | --- |
| The CLI allowed a failed verification to move Qwen to DeepSeek if available. | Solo and each CLI relay step stay on the selected card through retries. The library retains configurable escalation. |
| Chat required a role for every step. The TUI could assign the same model two roles when only one was ready. | Use bare models. A label such as `reviewer=beta` is optional advice. Automatic pairing requires two ready cards. Explicit repetition is still possible. |
| Stage three could lose stage one's objection when stage two omitted it. | Each stage gets all earlier notes from the current request with card and stage identifiers. Notes are JSON lines inside the receiving model's untrusted-data boundary, separate from the task. |
| A missing check looked like a failed proof. | CLI summaries distinguish passed, incomplete and no verification requested. |

Each participant can choose a perspective or skip a persona. Persona choice is a prompt preference for that request. No profile is stored. The model can expand an answer or supply complete code. The one-to-three-sentence target applies to peer notes. To limit context growth, each relayed note gets up to 2,048 Unicode characters, sharing an 8,192-character text budget across the nonfinal stages. The receiving model sees a truncation flag. Metadata and JSON escaping add overhead. This limit does not clip file edits or the final answer.

Only the user's request and final answer are added to successful session history. Traces can still include peer notes. All stages share workspace changes, and a failed relay does not roll them back. Verification runs on the final stage. Treat peer claims as unverified, including claims about tests. Delimiters help models identify peer content but cannot guarantee correct interpretation. The existing capability, provenance and tool checks still govern actions.

## QA evidence

| Test | Result |
| --- | --- |
| `cargo test --workspace --offline` | Three new tests passed. Before this pass Cargo ran zero tests. Covered mixed hint syntax, repeated models, failed verification with an available backup, a three-model disagreement, Unicode clipping, delimiter scrubbing and session history. |
| `cargo run -- verify` | All 26 groups passed before and after. Streaming fixtures require a local loopback listener. |
| `cargo run -- team-demo` | Relay, race and split-brain demos passed with mock providers. |
| Plain chat | Switched from solo to a bare relay, back to solo, then to a mixed hint and bare relay. |
| Live solo, Qwen `qwen3.8:27b` | Read and fixed a temporary Rust function from `x + 1` to `x * 2` in three turns. A literal grep check passed and inspection confirmed the signature. This was a file edit smoke test. |
| Live relay, `deepseek-r1:70B` then `qwen3.8:27b` | Both answered in one sentence. Qwen repeated DeepSeek's invented name RainTrack with a new reason. DeepSeek missed the two-word constraint. The handoff passed and instruction following was partial. Roughly 31 seconds across both stages in one run. |

The live runs used temporary workspaces. The local models were accessed via Ollama. Clelie selects a model for each request and leaves weight loading and eviction to the serving backend. These tests do not establish concurrent residency, large-repository performance, cloud interoperability or interactive TUI rendering.

## Why this direction

- Kim et al. tested 260 agent configurations and found outcomes vary by task structure. Tool-heavy workflows incurred overhead and sequential planning could degrade. Keep an inexpensive solo path and measure team value per task. [Towards a Science of Scaling Agent Systems](https://arxiv.org/abs/2512.08296)
- Zheng et al. tested 162 roles on factual questions and found no consistent accuracy gain from assigning personas. Their study did not test self-selected coding personas. Treat persona choice as expression and evaluate the work independently. [When “A Helpful Assistant” Is Not Really Helpful](https://arxiv.org/abs/2311.10054)
- LangChain's [multi-agent design guide](https://docs.langchain.com/oss/python/langchain/multi-agent/index) distinguishes patterns by who chooses the next action and what context is shared. Clelie already has provider adapters, session history and verification. Build the discussion layer in the router and reuse those pieces.

## Next implementation steps

Follow the [revised implementation order](adaptive-collaboration.md#implementation-order-and-release-criteria). Selecting multiple participants makes collaboration available by default. The active model decides when to bring someone else in. Explicit ordered relay remains available for users who choose it.

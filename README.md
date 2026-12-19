# Gracelyn

**Gracelyn** is the Rust **Inner-Loop Polymorphic Model Harness** foundation for a Polymorphic Agentic Operating System.

Instead of binding agents to a single vendor or a static lowest-common-denominator tool wrapper, Gracelyn maintains an **invariant upward OS contract** (canonical tools, capability/taint boundaries, deterministic verification sensors, zero-loss JSONL traces) while **morphing its downward execution surface** at runtime across any model or mix of models.

## Workspace Architecture

| Crate | Responsibility |
| :--- | :--- |
| `gracelyn-core` | Declarative `HarnessCard` profiles, `CanonicalTool` IR, normalized multi-model `Message`s, and CaMeL-inspired `CapabilitySet` + `Provenance` taint tracking with strict monotonic attenuation. |
| `gracelyn-projectors` | Polymorphic tool & edit projectors (`hashline` content-anchored line hashing, `str_replace`, `apply_patch`, CodeAct hook) compiling canonical capabilities into model-adapted tool schemas. |
| `gracelyn-providers` | Unified async `ModelProvider` fabric for Anthropic, OpenAI / OpenAI-compatible local engines (Ollama, MLX, vLLM, SGLang), Google Gemini, and deterministic offline `MockProvider`. |
| `gracelyn-sensors` | Rattle-inspired deterministic verification gate emitting structured `OpenGoal`s and anti-shortcut rules. |
| `gracelyn-trace` | Zero-loss append-only filesystem JSONL trace recorder (`traces/<run_id>/trace.jsonl`) designed to feed a future Meta-Harness / Self-Harness outer optimization loop. |
| `gracelyn-router` | `PolymorphicInnerLoop` engine: prefix-safe context assembly, Polymorphic Prompt Assembling (PPA), live edit-grammar morphing (`str_replace` → `hashline`), and multi-model escalation with Structured Failure Briefs. |
| `gracelyn-cli` | CLI runner (`gracelyn cards`, `gracelyn demo`, `gracelyn run`). |

## Quickstart

```bash
# Compile & check all compiled typestate / const proofs (zero unit tests)
cargo check --all-targets

# Inspect declarative HarnessCard profiles in ./cards
cargo run -- cards

# Run the offline Multi-Model Pit-Crew demos (Relay, Proof Race, Split-Brain)
cargo run -- team-demo

# Run against a live local or cloud model (e.g. Ollama / Claude / GPT / Gemini)
ANTHROPIC_API_KEY=... cargo run -- run --card claude-sonnet --workspace . "Inspect the workspace and summarize the architecture."
```

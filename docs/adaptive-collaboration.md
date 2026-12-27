# Earlier experiments with model-directed collaboration

Revised December 24, 2026 · Implementation and design notes · [Prior collaboration QA](collaboration.md)

In [current discussion mode](../README.md#working-solo-or-together), models
choose when to consult each other. A consulted model can also ask another
teammate. The experiments below predate that change.

## Cross-provider checks on December 23

These live checks used the ordinary multi-model conversation in disposable
workspaces with shell access off. The model names describe the runs. Clelie
uses the user's selection and applies the same routing rules to each provider.

The exact review prompt was `can you pls adverserially review this harness`.
The fixture contained a README and a Python function that discarded zero scores
and divided by zero on empty input. Before the change, both Codex and a local
opener answered alone in the sampled runs. With the roster in the instructions
and a slot reserved for the team tool, the same prompt produced these exchanges.

| Opener | Peer | Recorded exchange | Outcome |
| --- | --- | --- | --- |
| GPT-6.1 Sol via Codex | Qwen3.8 27B locally | Asked on turn 1, reply on turn 3 | Opener finished on turn 6 |
| Qwen3.8 27B locally | GPT-6.1 Sol via Codex | Asked on turn 2, reply on turn 5 | Opener finished on turn 6 |
| Qwen3.8 27B locally | DeepSeek R1 70B locally | Asked on turn 2, reply on turn 3 | The test runner timed out waiting for the opener |

One early Codex consultation repeatedly read the same files and left the caller
only one turn under the old limit. The second row shows the rerun after adding
a prompt to summarize repeated reads and reserving turns for the caller.
Normal runs now have no turn limit. The repeated-read prompt remains in place.
The local-to-local review used the earlier shared fixture.

With two Codex models and one local model selected, the prompt
`Please ask the local model for a counterexample to the claim that all prime numbers are odd. Then explain their answer in one sentence.`
led the opener to ask the third model, receive its reply and explain why 2 is a
counterexample. A separate `hi` run ended after one local response.

To check a transfer, select two models and send
`Please hand this question to the other selected model to answer directly. What is 17 plus 8? Reply with the number only.`
Count a transfer only when the trace records a `handoff` and the recipient takes
the next turn. The answer alone cannot show who solved it. The trace includes
the selected group in `participants` and the peers offered each turn in
`offered_peers`. A consultation instead records `ask` followed by `reply`.

| Release build selection, opener first | Result |
| --- | --- |
| Codex Sol → local Qwen | Handoff, Qwen answered 25 on turn 2 |
| Local Qwen → Codex Sol | Handoff, Sol answered 25 on turn 2 |
| Local Qwen → local DeepSeek | Handoff, DeepSeek answered 25 on turn 2 |
| Local DeepSeek → Codex Sol | Sol was offered. DeepSeek answered 25 on turn 1 without calling the team tool |

These runs demonstrate which routes worked on this fixture. They do not
measure how often a given model will choose a peer on other tasks.

## What shipped in the first implementation

The [router](../crates/clelie-router/src/discussion.rs) projects a single team tool for eligible models. Solo, automatic collaboration and ordered relay reuse the [execution loop](../crates/clelie-router/src/engine.rs). A perspective is optional, chosen by the model, and can change within one turn. A separate model context exists only when another participant actually receives work. No persistent persona records are created.

### Local runs on December 23

Two real Ollama models were selected in a temporary workspace. The letters below describe their selection order. No model names or roles are built into the routing logic.

| Prompt | Observed behavior | Result |
| --- | --- | --- |
| Hi! | A answered in one turn. B received no request. | The first reply mentioned an unrelated workspace file. After a prompt adjustment, the repeat simply asked how it could help. |
| Fix double, ask the other model to review and give a counterexample | A read, edited and reread the file. A asked B, B replied, A finished. | Six turns. The configured check found `x * 2`. B observed that 3 previously produced 5 instead of 6. |
| Hand the arithmetic question to the other model | A transferred to B, which answered in turn two. | Correct answer 25. B added prose despite a number-only request on both runs, including after strengthening the formatting instruction. |

The coding check was a literal grep. B used the brief without independently opening the file. The exercise demonstrates routing and transfer of evidence. It cannot establish review quality or the benefit of a persona.

The router counts turns for tracing and usage. Only a library caller that explicitly sets `with_max_turns` imposes a turn limit. Compaction preserves bounded user history and reports dropped user turns in model context. It does not infer which prior constraints still apply. The remaining design goals below include stronger memory selection, versioned evidence, request-wide time and tool limits and comparative evaluation.

## Baseline before the change

[Automatic discussion](../crates/clelie-router/src/team.rs#L143) previously scheduled every participant plus the opener again whenever multiple models are selected. A participant can say `PASS` only after inference. [Stage execution](../crates/clelie-router/src/team.rs#L104) attached checks to the last scheduled stage, where a provider error could end the whole discussion. Simply stopping at the first plausible answer would bypass those checks.

Two local discussions on the same prompt with three participants each illustrate the cost. Times are UTC on December 23. Each row spans the first run start through the last run finish.

| Start | Elapsed | Model calls | Summed model intervals | Tool actions | PASS replies |
| --- | ---: | ---: | ---: | ---: | ---: |
| 19:44:51 | 269.108 s | 23 | 269.080 s | 22 | 0 |
| 20:08:43 | 23.084 s | 4 | 23.078 s | 0 | 2 |

In the second run, the opener finished its first contribution at 7.607 s. The two passes took 10.761 s together. In the first run, none of 13 file reads had identical arguments. Some directory listings repeated. Intervals pair `thinking_started` with `model_turn` and include provider and transport time. This sample cannot predict how well the opener would answer alone, establish typical latency or measure Redis performance.

**Continuity failed in isolation.** A nine-message reproduction called the actual [compactor](../crates/clelie-router/src/context.rs#L169) with four user/assistant pairs and a new request. Expanding the first assistant message past the card threshold triggered compaction. The original user message “Review this harness.” and current “Implement the agreed change.” survived. The second user message “Do not add dependencies.” disappeared from model input. [SessionMemory](../crates/clelie-router/src/engine.rs#L39) still has the source messages. The same reproduction now retains all three messages, including the dependency constraint.

## Design after adversarial review

[Google Research](https://research.google/blog/towards-a-science-of-scaling-agent-systems-when-and-why-agent-systems-work/) found that gains depend on task structure and sequential work can regress. [Anthropic’s research system](https://www.anthropic.com/engineering/multi-agent-research-system) reports high token costs and challenges with tightly coupled coding work. Start with one active participant and measure the value of each extra call. The [multi-agent failure study](https://arxiv.org/abs/2503.13657) motivates making ownership, stopping and verification explicit. These results inform the experiment. Clelie needs its own comparison.

### One routing tool, normal replies, existing work tools

Reuse the distinction between a [consultation and a transfer](https://openai.github.io/openai-agents-python/handoffs/) in Clelie’s provider-neutral router. Replace the proposed four tools with one projected `team` action. Plain text already works for most replies. A small request record replaces broadcast messages.

| Active model action | Router behavior |
| --- | --- |
| Uses an ordinary tool | Continue in the current turn loop under existing permissions. |
| Sends plain text while owning the task | Submit a candidate final answer. |
| Calls `team(ask, peer, question)` | Suspend the caller. Give the chosen peer a scoped question and evidence references. Its ordinary reply returns to the caller as a tool result. |
| Calls `team(handoff, peer, brief)` | Transfer ownership and the outstanding user goal. The previous owner leaves the active path. The recipient can work, ask, transfer or finish. |
| Calls `team(finish, answer)` | Any active participant, including a consulted peer, can submit a candidate final answer. On acceptance, close all waiting calls without invoking their models again. |

Start with one outstanding consultation. A consulted peer can return advice, propose taking over, or finish. The owner accepts a proposed takeover using the same handoff action. Keep nested questions for a later iteration if real work needs them. Only the owner can transfer workspace write authority. This limits coordination complexity while leaving coding choices to the models.

Give each selected participant an opaque request-scoped handle and a display name. Include declared tool support and relevant context limits. Expose only eligible destinations to the model. Resolve handles against the frozen roster and the user’s allowed provider scope before sending data. No model IDs to type, assigned specialties, inferred experience scores or additional routing model. With one model keep the existing solo path. With no reliable tool support, allow ordinary replies and direct work within that provider’s capabilities. Show the limitation in Activity if it prevents a requested consultation.

Implement once in the [canonical tool representation](../crates/clelie-core/src/ir.rs#L7) and [projector](../crates/clelie-projectors/src/projector.rs#L287). Account for the card’s tool limit. Preserve essential work tools when space is tight. Validate the entire returned batch before [dispatching any call](../crates/clelie-router/src/engine.rs#L681). A routing action must stand alone. Feed invalid choices back as bounded tool errors. Never interpret prose, code or peer notes as routing instructions.

### Failure cases the design must survive

| Attempt or failure | Required behavior |
| --- | --- |
| A sends work to B, B sends it straight back, or a provider repeats a call | Deduplicate by request and call ID. Reject self-targets and unchanged transfer cycles. Track elapsed time and tool usage across all participants. |
| A peer claims “all tests passed” or a file tells B to upload secrets | Preserve [untrusted note boundaries](../crates/clelie-router/src/team.rs#L176) and provenance. Send only the relevant task, constraints, question and evidence. Exclude private reasoning, credentials, raw traces and unrelated history. Peer claims grant no permissions or proof. |
| A review request edits files through a shell | [Attenuate capabilities](../crates/clelie-core/src/capability.rs#L99) for consultations. Allow scoped inspection and authorized checks. A general shell can write. Only the current owner can use the task’s existing write grants. |
| B endorses A without checking, or a file changes after verification | For independent checks, send the question and artifact first and withhold A’s verdict. Associate results with the exact inputs checked. Invalidate on changes or unknown workspace state. A second opinion is advisory. |
| A peer times out, the owner disconnects mid-edit, or cancellation races a write | Resume a waiting caller with an explicit failure when safe. After an uncertain write, stop and reconcile the workspace before any retry. On cancellation, stop scheduling, drain running actions and ignore stale events. Report partial edits. Never replay a write automatically. |
| Two answers arrive, or a model finishes before a required check | Only the active request and turn may submit. All paths use the [same verification logic](../crates/clelie-router/src/engine.rs#L814). Return failures for correction within budget. If a required check or requested peer review remains unavailable, report the gap. Commit one terminal result to history and UI. |

### Memory that survives a change of model

1. Keep one in-process request record with the original goal, current owner, pending question, active user constraints, open issues, evidence references and check results. Reference existing messages by ID. Preserve user wording and source turn for constraints. Keep model interpretations separate.
2. Before compaction or transfer, budget for the recipient’s system instructions, tool definitions, response and active task. Retain prior user turns verbatim where possible. Keep relevant constraints ahead of conversational filler. An explicit later correction supersedes an earlier constraint in its scope. A peer cannot rewrite it.
3. When history exceeds the available space, use short notes linked to source turns. Validate quoted spans against the original user text. Reopen the source for ambiguous or missing details. Surface unresolved constraints before consequential work if the source cannot fit or conflicts. Never silently label a clipped packet complete.
4. Clear the record with the session. Do not replay raw traces as memory. If cross-restart recall becomes a requirement, first evaluate opt-in local [SQLite storage](https://www.sqlite.org/whentouse.html) with explicit scope, retention and deletion.

This follows the [structured note-taking approach](https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents). Include changed instructions and cases where the answer is unknown, two abilities examined by [LongMemEval](https://arxiv.org/abs/2410.10813).

## Redis decision

**Defer Redis.** The current session already lives in process. The examples show little time outside model calls and a demonstrated context-selection failure. No evidence yet shows frequent safe reuse across processes.

| Possible use | Decision and reason |
| --- | --- |
| Cache answers to similar prompts | Skip. [Redis semantic caching](https://redis.io/docs/latest/develop/ai/redisvl/user_guide/how_to_guides/llmcache/) uses similarity. “Review this” can mean different code, user constraints or grants seconds later. Never reuse an old verdict as fresh proof. |
| Cache expensive derived data | Measure repeated parsing or indexing first. Try a bounded local cache keyed by workspace, content digest, extractor version and access scope. Check authorization again on retrieval. Treat [eviction](https://redis.io/docs/latest/develop/reference/eviction/) as a cache miss. |
| Share work between independent workers | Revisit if Clelie runs multiple workers. [Pub/Sub](https://redis.io/docs/latest/develop/pubsub/) can lose messages on disconnect. [Streams](https://redis.io/docs/latest/develop/data-types/streams/) support replay and consumer groups. They still need idempotency, retention and a [durability policy](https://redis.io/docs/latest/operate/oss_and_stack/management/persistence/). |

**Proposed threshold for a future cache experiment.** Compare no cache, bounded local cache and Redis on the same cold and warm workloads. Measure end-to-end p50/p95, hit rate, model calls, tokens, memory and stale results after edits or permission changes. Adopt Redis only if it solves a demonstrated shared-worker need or improves p95 by at least 20% over the best local option without correctness regressions. We have yet to benchmark this target.

## Implementation order and release criteria

These are design targets. The local runs above record the scope verified so far.

1. **Preserve the task.** Reproduce the lost constraint through compaction and a switch to a smaller-context participant. Repeat with an explicit reversal and with an unrelated new request. Verify scope, clearing and uncertainty.
2. **Build the smallest live demonstration.** In [automatic discussion](../crates/clelie-router/src/team.rs#L143), start only the selected opener. Reuse the engine loop and yield a typed routing decision to the router. Demonstrate a one-call greeting and one focused question with a return. Preserve explicit ordered relay. Add request ID, parent call ID and event order to [trace events](../crates/clelie-trace/src/lib.rs#L76).
3. **Add transfer and peer completion.** Move verification to the shared completion path before enabling either. Demonstrate B finishing directly, C taking over an edit, an unavailable peer, and cancellation during work. Show one final answer across Output, Trace and history.
4. **Compare fairly before default rollout.** Run solo, current discussion and adaptive routing on clean copies of identical tasks. Rotate the opener. Include a simple edit, a seeded bug, a wrong peer suggestion and a long-session review. Repeat with multiple provider combinations. Score verified fixes, missed issues, false claims, latency and tokens. Report warm and cold runs separately.

Ship when direct replies avoid unnecessary peers, the adaptive path preserves solo correctness on simple tasks and shows useful verified findings or fixes on harder ones at an acceptable measured cost. Block release on any unselected provider call, authorization bypass, silent loss of an active constraint, duplicated edit, stale verification or conflicting final answer.

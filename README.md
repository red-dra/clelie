# Clelie

**Clelie** is the Rust **Inner-Loop Polymorphic Model Harness** foundation for a Polymorphic Agentic Operating System.

Instead of binding agents to a single vendor or a static lowest-common-denominator tool wrapper, Clelie maintains an **invariant upward OS contract** (canonical tools, capability/taint boundaries, deterministic verification sensors, bounded JSONL traces) while **morphing its downward execution surface** at runtime across any model or mix of models.

## Workspace Architecture

| Crate | Responsibility |
| :--- | :--- |
| `clelie-core` | Declarative `HarnessCard` profiles, `CanonicalTool` IR, normalized multi-model `Message`s, and CaMeL-inspired `CapabilitySet` + `Provenance` taint tracking with strict monotonic attenuation. |
| `clelie-projectors` | Polymorphic tool & edit projectors (`hashline` content-anchored line hashing, `str_replace`, `apply_patch`, CodeAct hook) compiling canonical capabilities into model-adapted tool schemas. |
| `clelie-providers` | Unified async `ModelProvider` for ChatGPT via Codex, Google Antigravity via agy, Anthropic, OpenAI and compatible engines (Ollama, MLX, vLLM, SGLang), Google Gemini, and deterministic offline `MockProvider`. |
| `clelie-sensors` | Rattle-inspired deterministic verification gate emitting structured `OpenGoal`s and anti-shortcut rules. |
| `clelie-trace` | Append-only JSONL event logs with bounded tool output and interrupted-run recovery (`traces/<run_id>/trace.jsonl`). |
| `clelie-router` | `PolymorphicInnerLoop` engine: prefix-safe context assembly, Polymorphic Prompt Assembling (PPA), live edit-grammar morphing (`str_replace` → `hashline`), and multi-model escalation with Structured Failure Briefs. |
| `clelie-cli` | CLI runner (`clelie cards`, `clelie demo`, `clelie run`). |

## Choose your models

Launch `clelie` (or `cargo run` from this checkout). On the first launch, choose
your models. Later launches reopen the last confirmed solo model or group in the
same order. Press **F2 Models** to change it. In plain chat, use `/use`.
If a profile is missing, has changed providers or endpoints, or is offline during
discovery, Clelie asks you to choose again. An explicit `--model` overrides the
saved group for that session. One-shot commands leave the selection alone.

The picker shows saved profiles and the models reported by Ollama at `OLLAMA_HOST`.
Click a row or use **↑ ↓** and **Space**. Select one model for solo work or several for
a shared conversation. **Enter** starts chat. **F2 Models** reopens the picker without
discarding your draft. **F5** refreshes discovery in the picker.

### Town Square

Click **F6 World** in the chat toolbar or **F6 Town Square** in the model picker.
You can also press **F6** from either screen or type `/world` in interactive chat.
**Esc** returns to the previous screen and preserves both drafts while Clelie is open.

Town Square uses the models shown at the top of the panel. **Enter** saves your
post, reply or task and asks the group. The first selected model starts and can
consult a teammate or hand off the work. Replies identify the author and other
models that took a turn. Provider charges or quotas can apply.

- **Save only** (Ctrl+S) stores a draft as a local event without contacting a model.
- Select an entry in Feed or Tasks and press **F7 Ask** to discuss it. During a
  request, **F7 Stop** cancels it. Leaving the panel also stops the request.
- Select an answer and use **F8 Remember** to include it in future discussions.
  **Tab** switches between Feed, Tasks and Memory.

Requests share the current entry, bounded context from that thread and up to
four recently remembered model answers with participating providers. Town Square
has no workspace tools, shell access or chat history. Opening or refreshing the
panel never starts inference. The journal lives in `~/.clelie/world` and discussion
traces use Clelie's configured traces directory.

From a shell, `clelie world ask "your question"` uses your saved selection.
Use `--model` to choose a different group or `--event ID` to discuss a journal
entry. The original `world step` and `world demo` remain offline simulations.

### Add a model

**OpenAI** opens a ChatGPT account picker. Install the official Codex CLI and make
`codex` available on your PATH. Clelie reuses its ChatGPT session. If needed, choose
**Sign in with ChatGPT** and finish in your browser. Select one of the names returned
by Codex and press **Enter** to start. In plain mode, type `openai` at the model prompt.

Codex handles sign-in and token refresh. Clelie saves a local model profile without
credentials. The available models and usage limits depend on your account and workspace.
This connection uses the [Codex App Server](https://developers.openai.com/codex/app-server/)
and requires support for isolated dynamic tools. Each inference step starts an ephemeral
thread and hands any tool request back to Clelie for authorization. A missing session or
unsupported Codex version stops the request. Clelie never switches to paid API calls.

**Antigravity** uses the [Google Antigravity CLI](https://antigravity.google/docs/cli/reference/).
Install `agy` on your PATH, choose **Antigravity**, and select **Sign in with Google**
if prompted. Clelie reuses the CLI session and lists the models from `agy models`.
Select one and press **Enter** to start. In plain chat, enter `agy` at the model
prompt or use `/use agy` later. For one-shot use, pass `--model agy/<model-slug>`.
Google's CLI handles credentials and plan limits. The Gemini API option is separate.

Clelie uses [structured headless mode](https://antigravity.google/docs/cli/headless/)
in a temporary directory with native file, shell, URL and MCP actions denied.
Clelie validates each requested tool, including team actions, before execution.
The CLI can retain its own conversation history and load global configuration.
Review any global hooks and plugins before using sensitive data. Antigravity
returns the completed response for each step. Partial text is not streamed to Output.

For other providers, click a provider or use **Tab** and **Enter** to open its form.
For a compatible server, enter the API base URL and optionally the name of a key environment
variable. **Enter** advances through fields and saves on the last field. **Esc** cancels.
Clelie reuses a matching profile. Press **Enter** on the list to start the conversation.

Advanced manual setup is also available. The explicit OpenAI API option below uses
separate API billing and is independent of ChatGPT sign-in.

| Picker entry | Setup |
| --- | --- |
| `ollama/<tag>` | Install the model in Ollama and refresh. Clelie does not download weights. |
| `anthropic/<model>` | Set `ANTHROPIC_API_KEY` |
| `openai/<model>` | Set `OPENAI_API_KEY` |
| `gemini/<model>` | Set `GEMINI_API_KEY` |
| `openrouter/<vendor>/<model>` | Set `OPENROUTER_API_KEY` |
| `compatible/<model> http://localhost:8000/v1` | Supply your OpenAI-compatible API base URL |
| `compatible/<model> https://host.example/v1 MY_API_KEY` | Supply the environment variable name for a trusted endpoint |

Keep API keys in your shell environment. Restart Clelie after changing them.
Model selection does not send a test prompt.

When saved ChatGPT models are present, the picker checks the local Codex account
in the background. **Signed in** means Codex recognizes the account. Press **F5**
to check again after signing in elsewhere. If Codex rejects a session, Clelie asks
Codex to refresh it once and retries the affected model request. A missing or
rejected session opens the sign-in choice in the terminal UI. Browser sign-in
requires an explicit action. Clelie never stores a copy of the login tokens.

New profiles are saved as TOML under `~/.clelie/cards` or the supplied `--cards-dir`.
The same directory holds `.last-selection.json` with ordered card IDs and profile
fingerprints. Remove that file to reset startup selection. Chat history, shell
permissions and relay settings aren't saved there. On startup Clelie ignores unedited example files
that earlier releases copied to the home cards directory. It leaves those files intact.
The old sample IDs may differ from discovered IDs. Use `clelie models` for current IDs
or pass `--cards-dir ./cards` to use the examples in this repository explicitly.

### Working solo or together

In chat, click **+** or **−** to change the group, or click a model name for solo.
In plain mode, choose by list number or ID, or type a provider/model to add one.
To skip the picker for a session, pass the models directly. For example, if the first
two entries are ready, try

```sh
clelie models
clelie --model 1 --model 2
clelie run --model 1,2 "Propose a caching strategy and challenge its weakest assumption."
```

In discussion mode, the first model you select starts each request. The models
decide when to involve teammates and which ones to ask. Clelie shows the eligible
models and their providers without recommending a model family or setting a
participation quota. You can ask for a specific teammate in your message.

Each model can adopt, change or drop a persona as it works. A change of perspective
requires no new agent, saved profile or extra model call.

- **Ask** pauses the caller while a peer inspects the task with read-only workspace access.
  The caller receives the peer's public findings and can continue working.
- **Handoff** lets another model take over, use its permitted tools and answer you directly.
  Each model can own the task once per request. Previous owners remain available for questions.
- **Finish** lets any active model submit the final answer. The owner can also
  answer in plain text. All final answers go through the same configured checks.

Only a validated team tool call starts another model. **Relay** remains
available for a fixed sequence of stages.

Clelie sets no turn limit on model runs, including consultations and relay stages.
Tools stay available across turns. A failed check sends the task back for correction.
If a read-only peer submits an answer that fails verification, the owner gets
the open checks and can make the repair. A stuck run can keep using tokens until
you interrupt it with **Ctrl+C**. Provider limits and timeouts still apply.

A consulted model can ask another eligible teammate. One model works at a time,
and replies return to each caller in turn. Models waiting for a reply cannot be
called again until they resume. Only the owner can transfer the task. A quarantined
model cannot contact a privileged one. When a peer repeats a successful read,
Clelie asks it to summarize what it found.
The live Trace shows requests, transfers and replies. The JSONL trace distinguishes
the selected group (`participants`), eligible teammates on a turn (`offered_peers`),
and actual exchanges (`collaboration`).

Selected providers that participate receive the request, prior public chat history
and access to the same workspace. Only public notes pass between models during a request.
The handoff budget is 8,192 characters with explicit truncation flags. Prior user
instructions are retained during compaction within a bounded allowance. Clear chat
before switching providers if you want a fresh context. Changes to files take effect
immediately and can survive an interruption.

Chat history records only the request and final reply, or a brief status on interruption.
Individual contributions and tool output stay in the local run trace. A missing check
is labeled **not run**. Only a check that ran and failed is labeled **failed**.

## File access and host commands

Clelie's file tools and file sensors open workspace paths relative to directory
handles. They resolve existing relative links within the workspace, refuse
absolute links and parent traversal outside it, and reject symlink replacements
during the final [descriptor-relative open](https://man7.org/linux/man-pages/man2/open.2.html).
Regular files must have a single hard link. New files and directories default to
owner-only access. Choose an existing directory as your workspace root.

These protections cover file tools and file checks. They do not provide process
isolation, transactional edits or a stable snapshot under concurrent changes.
Keep control of the root, parent directories, mounts and trace location. Race
copying and winner synchronization still require exclusive control of the trees.

**Host execution is off by default.** Treat these permissions as access to
your local account. Either can run code that reads files outside the project,
uses local services or connects to the network. The child environment is limited
to PATH, HOME, locale, terminal, temporary directory and timezone settings, with
configured credential variables removed. Credentials on disk may still be
readable. For hostile code, use an external sandbox with minimal mounts, no
credentials and restricted networking.

- **Restricted shell** is enabled by `--allow-shell` or `/shell on` in chat.
  Clelie treats returned command output as external even on a nonzero exit.
  The existing session policy then blocks sensitive actions, including writes
  and further shell commands.
- **Trusted shell** is enabled by clicking **Shell:OFF** in chat. Click again
  to turn it off. You can also use `clelie chat --trusted-shell` or enter
  `/shell trusted`. Only enable this for projects and providers you trust.
  The owner can keep editing and
  running commands after shell output, including failed builds. Malicious output
  could influence the next command. Read-only peers and quarantined models stay
  restricted. Use `/shell off` to revoke trust. Clearing or exiting the chat also
  resets this grant. It is never saved with your model selection.
- **Host verification** requires `--allow-host-verifier` for `--verify-cmd` or the
  existing interactive verification command. This grant stays separate from the
  model shell. A passing command reports a successful exit. Editable tests,
  build scripts and hooks can influence that result. Only enable this mode for
  code you trust.

## Independent file checks

Use `--verify-file WORKSPACE_FILE REFERENCE` for a check that executes no project
code. For example, add `--verify-file result.txt ../expected/result.txt` when the
working directory is the workspace. Clelie snapshots the external reference
before the first turn and compares the submitted file exactly, including line
endings. Both files must be UTF-8 and at most 16 MiB. Keep the reference under
evaluator control outside the workspace. This mode checks one file and cannot
be combined with host verification commands. General behavioral evaluation of
untrusted code requires a separate isolated evaluator.

## Trace persistence

To continue a completed discussion, use `clelie chat --resume-run RUN_ID`.
Repeat the flag in chronological order for multiple exchanges. Select the same
models in the same order and use the original workspace. Only use trusted local
traces. Clelie restores user prompts, final answers and the shell-output restriction.
It never executes recorded tools or automatically sends a new prompt.

Trace files can contain prompts, arguments, code and sensitive results. Use a
private trace directory outside the workspace. Each recorded event is appended
to a new per-run JSONL file and [synced](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_data)
before the live event callback. A failed write or sync stops the recorder.
Live token deltas are transient. This policy does not guarantee directory-entry
or device durability after power loss.

The process runner captures up to 2 MiB per output stream. Tool records retain
a UTF-8 prefix of up to 64 KiB plus a truncation notice. `output_bytes` counts the
tool result before trace clipping and `output_truncated` flags that clipping.
Older records lack the flag. `clelie_trace::replay` streams newline-terminated
records, reports an unfinished tail or a missing final event, and returns an
error on malformed complete records. It leaves the original file intact.

## Output, Activity and Trace

**Output** shows your prompts (↝) and completed replies (◈) in conversation order.
Use **↑/↓** to recall submitted prompts. Moving down past the newest one restores
your unsent draft. History lives in the current chat and resets when you clear it.
Use **PgUp/PgDn** or the mouse wheel to scroll Output.

Hold the left mouse button and drag within a pane to select visible text. Release
to copy it. **Esc** dismisses the selection. **Ctrl+Y** copies the selection or the
most recent completed reply, even while another request is pending.

**Trace** sits below Activity and follows model turns, intermediate replies,
tool calls, errors and verification. Thinking appears folded when a provider
supplies it. Click a thinking row or the **Thoughts** button to toggle it.
Scroll over Trace or use **Shift+PgUp/PgDn**. Click its title or press **F4** to
expand it, then use the arrow keys to scroll. **F4** or **Esc** returns to Output.
**Draft** marks work in progress and **Peer note** marks another stage's contribution.
The compact trace points to Output when the answer is ready. The expanded trace
shows the same text under **Final reply**, along with the model that wrote it.

The right-hand **Activity** panel follows your current session. Press **F3** or click its
title to switch between session and latest request. Scroll over the panel or use
**Shift+↑/↓** for more rows. Clearing chat resets all three panes.

- Time counts active work, excluding idle time between prompts. Token counts update
  after model turns. Cached input is included in input totals. A dash means no usage
  was reported, and a plus marks partial counts. These are local counters, not plan quotas.
- Agents are distinct model cards that started work. Each row shows turns and combined
  input and output tokens. Repeated turns by one model share a row.
- **Context** shows the latest estimated message tokens for that model as a percentage
  of Clelie's compaction threshold. It can fall when history is shortened or exceed
  100% when there are too few messages to compact.
- With multiple agents, **Share** shows each model's share of reported input and
  output tokens in the selected view. Models with no reported usage have no share bar.
- Tool counts include requested calls. Trace shows their results and any blocks.
  Skill reads count successful reads of `SKILL.md` through Clelie's file tool.
  They show which instructions were opened, without assuming the model followed them.

Clelie draws rounded **Context** and **Share** bars in cmux, Ghostty, Kitty and
WezTerm using the [Kitty graphics protocol](https://sw.kovidgoyal.net/kitty/graphics-protocol/).
Other terminals, tmux, screen and monochrome sessions use text bars with the same
percentages and animation timing.

See the [collaboration design and live results](docs/adaptive-collaboration.md) and [earlier QA report](docs/collaboration.md).

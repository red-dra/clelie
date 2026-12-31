# Using Clelie

[Quick start](../README.md#quick-start) · [Add a model](#add-a-model) · [Group chat](#working-solo-or-together) · [Aether Isles](aether-isles.md) · [Terminal reference](terminal.md)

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

In chat, **Crew** shows the models currently working and a preview of the
latest public output or exchange. Click the heading or press **F5** to toggle
the full roster. **F4** expands Trace. Activity puts working models first.

## Observatory and session quests

![Clelie's Observatory with two example models and a star counter](observatory-preview.png)

Press **F1** in chat, click **Quests** or type `/quests` to open the
[quest board](quests-preview.png). Click a row or use **↑ ↓** and
**Enter** to go there. **Esc** returns to chat. Opening a quest never sends
a message or changes your model selection.

Light five stars in any order to unlock the aurora over the Observatory.

| Quest | How to light the star |
| --- | --- |
| First light | Receive a completed chat reply. |
| Star party | Select two or more different models with **F2**. |
| Behind the lens | Expand Trace with **F4**. |
| Wayfinder | Visit Town Square with **F6**. |
| Noticeboard | Choose **New task** in Town Square, type a task and press **Ctrl+S** to save locally. |

Stars are optional and last for the current session, including automatic
restarts. A fresh launch starts a new chart. The crew portraits give way
to usage data when work starts. Plain mode is unchanged.

## Automatic restart after an update

Interactive chat watches the installed Cargo executable. After a compatible
replacement appears, Clelie waits for chat and Town Square work to finish and
the model picker to close, then restarts in the same terminal. The conversation,
selected models, relay steps, verification settings and both dashboard drafts
carry over. Shell access resets to **OFF**. The live activity and trace panes
start fresh. Clelie does not resend prompts or repeat tool calls.

From this trusted checkout, install the maintainer build with
`CLELIE_LIBRARY_ROOT="$PWD" cargo install --locked --path crates/clelie-cli --force`.
Omit the environment variable for an installation without a linked checkout. Editing source or
running `cargo build` alone leaves the current session running. Clelie does
not fetch or install updates itself.

This works in the dashboard and interactive `--plain` chat when the Cargo
installation is owned by you and outside the chat workspace. Development
builds, pipes and one-shot commands are unaffected. Start with
`clelie --no-auto-restart` to keep a session on its original build.

## Add a model

**OpenAI** opens a ChatGPT account picker. Install the official Codex CLI and make
`codex` available on your PATH. Clelie reuses its ChatGPT session. If needed, choose
**Sign in with ChatGPT** and finish in your browser. Select one of the names returned
by Codex and press **Enter** to start. In plain mode, type `openai` at the model prompt.

If Codex reports an internal error during a read-only account check, Clelie
retries the check once before starting inference. If the problem persists,
check connectivity and run `codex login status` in the same terminal.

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
| `deepseek/deepseek-flash` or `deepseek/deepseek-v4-pro` | Set `DEEPSEEK_API_KEY` |
| `openrouter/<vendor>/<model>` | Set `OPENROUTER_API_KEY` |
| `compatible/<model> http://localhost:8000/v1` | Supply your OpenAI-compatible API base URL |
| `compatible/<model> https://host.example/v1 MY_API_KEY` | Supply the environment variable name for a trusted endpoint |

Keep API keys in your shell environment. Restart Clelie after changing them.
Model selection does not send a test prompt.

On the private game host, choose **Models → Connect DeepSeek**. Sign in
on DeepSeek's site, create an API key, then paste it in the masked field
and choose **Verify and connect**. Clelie checks the model list without
sending a prompt. The key stays in host memory across browser refreshes.
Remove DeepSeek models from the crew before using **Disconnect DeepSeek**.
Stopping the host also clears the session. An environment key, if set,
remains available independently. Never paste a key into chat or model search.
Select a model and click **Meet** to join it to the crew. The [DeepSeek API](https://api-docs.deepseek.com/)
bills usage separately. Clelie disables thinking mode for this endpoint
so tool conversations can continue with just public messages and tool calls.
Local DeepSeek models installed in Ollama continue to use the Ollama connection.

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

## Working solo or together

In chat, click **+** or **−** to change the group, or click a model name for solo.
In plain mode, choose by list number or ID, or type a provider/model to add one.
To skip the picker for a session, pass the models directly. For example, if the first
two entries are ready, try

```sh
clelie models
clelie --model 1 --model 2
clelie run --model 1,2 "Propose a caching strategy and challenge its weakest assumption."
```

In discussion mode every selected model receives the request and recent chat
history. Each group request uses at least one call per selected model when all
providers are available. Choose a single model for a private turn.

One model presents the group answer. That role rotates among models with the
original owner's privilege level. The others contribute in parallel without tools.
Their public replies appear in Trace and reach the presenter as unverified notes.
Clelie waits for replies without a fixed generation deadline. A provider
failure marks that contribution unavailable. If a presenter fails before
acting, Clelie tries the other eligible contributors in turn, preserving
the group's findings. Direct messages stay with the chosen model.

Each model can adopt, change or drop a persona as it works. A change of perspective
requires no new agent, saved profile or extra model call.

- **Ask** pauses the caller while a peer inspects the task with read-only workspace access.
  The caller receives the peer's public findings and can continue working.
- **Handoff** lets another model take over, use its permitted tools and answer you directly.
  Each model can own the task once per request. Previous owners remain available for questions.
- **Finish** lets any active model submit the final answer. The owner can also
  answer in plain text. All final answers go through the same configured checks.

After the opening round, a team tool call starts each additional consultation.
Use **Relay** for a fixed sequence of stages. See [file and shell permissions](terminal.md#file-access-and-host-commands) before granting command access.

Clelie sets no turn limit on model runs, including consultations and relay stages.
Tools stay available across turns. A failed check sends the task back for correction.
If a read-only peer submits an answer that fails verification, the owner gets
the open checks and can make the repair. A stuck run can keep using tokens until
you interrupt it with **Ctrl+C**. Provider limits and timeouts still apply.

The CLI and local Walk 3D host watch each model independently. After 15 minutes
without model output or tool progress, the host drops the stalled request.
An active stream can run longer. Connection heartbeats alone do not count.
Set `CLELIE_MODEL_IDLE_SECS` to a value from 1 to 86400 before starting Clelie
to change the inactivity threshold. A stalled contributor can drop out while
the remaining crew finishes. If the whole pass fails, the task worker stops
and releases the board for another run.

A consulted model can ask another eligible teammate. Follow-up consultations
run one at a time and replies return to each caller in turn. Models waiting for a reply cannot be
called again until they resume. Only the owner can transfer the task. A quarantined
model cannot contact a privileged one. When a peer repeats a successful read,
Clelie asks it to summarize what it found.
The live Trace shows requests, transfers and replies. The JSONL trace distinguishes
the selected group (`participants`), eligible teammates on a turn (`offered_peers`),
and actual exchanges (`collaboration`).

The participating providers receive your request and prior public chat history.
The model leading the task can use permitted workspace tools. Consulted peers
have at most read access. Only public notes pass between models during a request.
The handoff budget is 8,192 characters with explicit truncation flags. Prior user
instructions are retained during compaction within a bounded allowance. Clear chat
before switching providers if you want a fresh context. Changes to files take effect
immediately and can survive an interruption.

Chat history records only the request and final reply, or a brief status on interruption.
Individual contributions and tool output stay in the local run trace. A missing check
is labeled **not run**. Only a check that ran and failed is labeled **failed**.

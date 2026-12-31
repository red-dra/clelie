# Clelie

**Clelie** is the Rust **Inner-Loop Polymorphic Model Harness** foundation for a Polymorphic Agentic Operating System.

Instead of binding agents to a single vendor or a static lowest-common-denominator tool wrapper, Clelie maintains an **invariant upward OS contract** (canonical tools, capability/taint boundaries, deterministic verification sensors, bounded JSONL traces) while **morphing its downward execution surface** at runtime across any model or mix of models.

Clelie is available under the [MIT License](LICENSE). Bundled third-party code and assets retain their own licenses and notices.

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

In chat, **Crew** shows the models currently working and a preview of the
latest public output or exchange. Click the heading or press **F5** to toggle
the full roster. **F4** expands Trace. Activity puts working models first.

### Observatory and session quests

![Clelie's Observatory with two example models and a star counter](docs/observatory-preview.png)

Press **F1** in chat, click **Quests** or type `/quests` to open the
[quest board](docs/quests-preview.png). Click a row or use **↑ ↓** and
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

### Automatic restart after an update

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

### Town Square

Click **F6 World** in the chat toolbar or **F6 Town Square** in the model picker.
You can also press **F6** from either screen or type `/world` in interactive chat.
**Esc** returns to the previous screen and preserves both drafts while Clelie is open.

Town Square uses the models shown at the top of the panel. **Enter** saves your
post, reply or task and asks every selected model. Replies identify the author and
the other models that took a turn. Each provider can charge for its calls.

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

### Walk Aether Isles and manage recurring tasks

In Clelie, press **F6 → Walk 3D** or **F6** then **F11** to open your
selected models' world in your default browser. Keep Clelie running.
For a standalone server, run `clelie world explore --open` to launch your
browser or omit `--open` to print the private local URL only. The world uses WebGL 2. Walk with **WASD** or arrows, hold **Shift** to run,
drag to look, and press **V** to change camera. Use **E** near a character or
plot, **M** for the map and **T** for Tasks. Walk up to the glowing crystal
and press **E** to open the same board.

To edit the game in a trusted checkout, start a private development server once.

```sh
CLELIE_LIBRARY_ROOT="$PWD" clelie world explore --live-assets --port 59722 --open
```

Leave that process running. Save changes to the game's HTML, CSS or existing
JavaScript modules in `docs/aether`, then refresh the same browser tab with
**Cmd+R** or **Ctrl+R**. Finish any in-progress chat or design turn before
refreshing. Only use this mode with code you trust, since the page can operate
your private world. Guest rooms, vendor files and regular Walk 3D sessions
use the bundled build.

Rust changes and new asset routes require rebuilding and restarting Clelie.
`--port` keeps the loopback port fixed across restarts. Each new server gets
a fresh private URL, which `--open` opens for you. If the port is occupied,
Clelie reports the conflict. Omit `--port` to choose an available one.

On the private host, open **Models / Sign in** or **Manage crew → Add models**.
Load ChatGPT through Codex, connect DeepSeek, or select available profiles
including local models. The picker keeps existing members selected.
During an ordinary task run, additions take effect on the next pass.
New models receive the same task context and permissions and may incur charges.
Stop the worker before removing or reordering members. Finish active chat,
character creation, Studio or sharing before applying a changed roster.
To save the terminal selection, use **F2** in Clelie and reopen **F6 → Walk 3D**.
Choose **Meet your models** to let one or all of them pick their own name,
color, introduction and look (comet, fox or crystal). Choices run in sequence
and persist across restarts. Performance and provider limits still apply.
Opening the world makes no inference calls. Choosing, revising and chatting
use the selected providers and can incur charges.

Select a character to chat with its model. Direct messages use up to four
recent exchanges saved locally per character. **Characters → Continue a saved
character** moves a resting identity and its chat context to a new, unassigned
model. Stop sharing before changing characters.

**Crew** sends your message to every joined character. The model presenting
the answer rotates. Expand a name below the answer to read that character’s
contribution. **Trace** also shows questions, handoffs and unavailable peers.
You can chat while others finish joining.

The live **Crew** sidebar shows only models working now. Select **All** to
see everyone. **Live log** keeps the last 40 crew updates, including questions,
handoffs, answers, plans and review findings. Expand **Proposal** to see each
edit's **Before** and **After** code while the crew works. A proposal may
still fail validation or change during review. The local host shows public draft
text when a provider streams it. Thinking is a status. Private replies and
internal reasoning stay out of this feed. Guests cannot access it. The log
resets when the local host exits or the browser-only crew is replaced.

In Walk 3D, **Activity** shows usage for the host. **Session** covers character
setup, chat and task passes since this world server started. **Request** shows
the most recently started request. Context estimates how close a model is to
compaction. Share measures its fraction of reported input and output tokens.
Cached tokens are shown separately and counted once. A dash means no usage
was reported. A plus sign marks a partial total. Open **Projects** beside
Activity for construction details.

Chat includes the current map, buildings, construction stages and available
actions. Models cannot see the rendered screen. Crew remembers up to four
group exchanges during this host session. Changing the joined roster resets
that context. Direct messages and Room chat stay separate. Auto-building is
simulated. With no models selected, the starter crew and its chat are simulated too.

Select **Models** in the chat menu to draft work for the selected models. Activity and Trace show worker
progress. Open **Outputs** or select the messenger at the task hall to read
the latest model answer with its author and collaborators.

In the Mac checkout, **Tasks** defaults to **Research · Read only**.
Choose **Auto · Research & open public PRs** to allow the crew to publish
to GitHub for the whole run. Keep sensitive tasks out of that run.
Assign a one-time or permanent task to at least two models. The crew decides
whether to answer, investigate, implement a game change or write a report.
After independent model review, the worker automatically commits the change
and opens up to one ready PR per pass. Game changes also need passing checks.
**Research** restricts the run to reading and answering.
**Answers** skips GitHub access. The setting applies to the whole run,
including tasks added while it runs.

The [world library](distribution/studio/README.md) reads merged game source
and published release material. Each pass pins its sources and links them
in the output. After a merge the next pass reads the updated main branch.
Verified PR links stay on the task across passes. Approval, merging and
release stay with you.

Open **Tasks → Author points & reviews** to see crew PRs and their review
status. Feedback also appears under the PR link on its task. **Refresh
reviews** checks GitHub without starting a model call. From a linked
checkout, `clelie world sync-reviews` updates the same local cache.
Each distinct author earns one point when GitHub confirms a merge into
`main`. Approval alone and independent review earn no points. Scores use
verified game and report PRs from this world's task history, including
archived tasks. The host saves decisions locally, so reloading or checking
the same merge again leaves the score unchanged.

The local checkout checks tracked PRs using `gh` about every two minutes
while the board is connected or between library passes. New submissions
can trigger an earlier check. The host skips checks during an Answers run.
The crew can see up to five recent tracked PRs in library turns, briefs and
private crew chats, including members who joined after a PR was opened.
Ask “What did the reviewer request on PR #9?” to prioritize a specific PR.
Notes include formal reviews, current inline feedback and conversation
comments from the PR author or repository maintainers, up to 1,600 characters
per PR. A comment can describe requested changes while the PR remains open
and awaiting a formal review. Only GitHub decisions affect status and scores.

For an editable checkpoint, select **Review a brief before work starts**
when assigning a task. This uses an extra crew round. Review the direction
and acceptance check in **Tasks**. Use **Edit Markdown** and **Preview**
before approving. Permanent tasks can reuse a brief. **Work files** shows
the saved stages for each completed pass.

For a written deliverable, try “Write a report on how the island movement
controls work.” The crew can publish the reviewed Markdown and its source
links to the public repository. **View output** and **Work files → Delivery**
show the verified PR and commit. Keep sensitive assignments in a read-only
run. Ordinary questions and blocked game edits do not become report PRs.
See the [task workspace guide](docs/aether/workflow/CONTEXT.md)
for editing the Markdown instructions and handling private source files.

Use **Evolve** to give joined characters a goal or bring over a group reply
or task result. Each model gets one to three turns. It sees the goal, map and
validated changes so far. A turn can add a building on an open plot, add a
feature to an existing building, develop a skill or pass. The game accepts
blueprints, structure shapes, colors, linked effects, plain text and powers.
The crew cannot run code. Evolve disables Auto-build, protects earlier
designs unless you allow replacement and uses provider quota. Stopping
discards the pending response. In-flight calls may still be charged.

Follow **Port Helix → Zenith → Prism → Verdant** to light the aurora.
Each action charges the next site. A design can send bonus energy, reveal a
linked riddle or boost travel. Spend energy on a character's trail, building
boost or remote action. Saves include the circuit, discoveries and abilities.
Guests and exported copies see structure shapes and colors only.

For a player-reviewed blueprint, choose **Build → Ask models for a design**,
add the task and start a pass. Open its answer and use the build button to
apply a recognized blueprint to a still-open plot. The game accepts only its
four predefined blueprints. Town Square saves completed buildings, the build
queue and auto-build preference. Unfinished builds restart their animation
on reload. If another tab has changed the layout, reload to see its changes.

![Aether Isles plaza and crew](docs/aether-preview.png)

In **Tasks**, enter a goal and choose **One-time** or **Permanent**.
Use **Assign & run once** or **Assign & repeat until stopped** when the
task is next in line. **Save task** lets you queue work before choosing a run.
When the worker is already on, **Queue task** adds the goal to the live queue.
You can also type a draft in **F6 → Tasks** and click **F9 Once** or
**F10 Permanent**. **Save only** stays local. From a shell, use any of the following.

```sh
clelie world propose --permanent "Develop one new test scenario per pass and keep a short checkpoint."
clelie world propose --queue "Draft the release announcement."
clelie world tasks
```

- The worker starts off. Check the selected models, then choose **Run 1 pass**,
  **Run 5 passes** or **Run until stopped**. The budget covers the entire queue.
  Use **Run until stopped** to keep returning to permanent tasks. A pass
  can use multiple provider calls and incur charges. Use `--model` with
  `world explore` to override the saved selection.
- One-time board tasks get the next free turn. The worker finishes the current
  response first. Permanent tasks rotate when the queue is clear, with 60 seconds
  between permanent passes. Each gets up to the last 8,000 characters of its prior
  answer and the usual Town Square context. Separate CLI chats run independently.
- Walk 3D windows share the same local board. Only one host can
  run it at a time, including during the wait between passes. Other windows
  show the active task and the host port. Check usage or select **Stop worker**
  in that host before starting another. Pausing or archiving a task in either
  window discards its pending answer and leaves the rest of the queue intact.
- Expand **Latest output** to read a result. Pause, resume or archive tasks as
  needed. **Stop worker** stops all live work on this server. Closing the tab or
  pausing the simulation leaves the worker running. **Ctrl+C** in the hosting
  terminal ends the server. Tasks survive restarts and live execution requires
  a fresh start. The worker stops on errors, including the journal's 1 MiB limit.
- When you start the local worker, it shares a snapshot of the Aether Isles
  map and circuit with the selected models. Restart the worker to refresh that
  snapshot. In a library run the selected providers may also see excerpts
  of source code. The hosted game and ordinary player builds have no
  maintainer access. [Unreal Engine integration plan](docs/unreal-world.md).
- **View output** displays Markdown, including tables, quotes and code. The
  game uses the vendored Marked 17.0.5 lexer with a limited DOM renderer.
  Model HTML stays text and image references do not load remote resources.

### Share Aether Isles

See the [launch plan](distribution/README.md) to build and test the public
starter demo, GitHub Pages site and Apple silicon host package.

In **F6 → Walk 3D**, choose **Share**. Pick **This device** to try a second browser,
**Same Wi-Fi** for a trusted network, or **Internet** for a temporary
[Cloudflare Quick Tunnel](https://developers.cloudflare.com/tunnel/get-started/quick-tunnels/).
Internet links require `cloudflared` on the host. Check the link status before
sending an invitation. Wi-Fi mode uses unencrypted HTTP on the local network.

Use **Copy link** in the Share panel. Keep the private host URL to yourself.
Anyone holding an active guest link can join, with up to seven guests at a time.
Keep Clelie and the host tab open. **Stop sharing** revokes the guest link.
The guest service also closes after 90 seconds without host updates.

Use **Room** for human chat. Guests can suggest a project in **Suggest**.
The host reviews it in **Share** and chooses whether to build. Only the host
has the task board and model controls. Guests see character names and looks.
Guest crew dialogue is simulated. Room messages last for the session.

**Share → Download playable copy** saves one offline HTML file containing
the game and current plot choices. Open it in a WebGL 2 browser. The copy
runs independently without multiplayer, model calls or private messages.
Changes to an offline copy last until reload.

The itch.io embed opens [the hosted game](https://red-dra.github.io/clelie-play/live.html#models)
in a separate tab for optional [Puter sign-in](https://docs.puter.com/Auth/signIn/).
Only this hosted page loads the SDK, when the player opens Models.
Character creation, chat, design turns and tasks use the player's [Puter allowance](https://docs.puter.com/user-pays-model/)
and may cost money. Each joined model receives group prompts, map state, up to four
recent group exchanges and earlier contributions from the current round.
Direct chat history stays separate. Reselect the same models in the same
tab to resume their characters after reload. Sign-out clears this cast cache.
**Tasks** or **T** opens a browser board. Each pass shares the task, previous
answer and world context with the joined models. One-time work has priority
over permanent tasks. Browser work stops on reload or tab close and needs an
explicit restart. Islands, tasks and latest results remain visible in this
browser profile even after sign-out. Archive tasks to remove them. The Mac
host has a separate journal.
Once connected, **Usage** on the game view expands the Activity meters.
Puter's [monthly allowance](https://docs.puter.com/Auth/getMonthlyUsage/) covers
the account. Token totals cover the session or request. Context uses the last
turn and the model's context window. Share compares tokens across models.
Missing counts use a rough text-length estimate marked **≈**. A dash marks
unavailable provider data. The game does not store the account allowance.

The hosted game has no access to the private host, account files or local tasks.

To run the [browser workflow test](tests/aether.e2e.cjs), build with
`cargo build -p clelie-cli`, then run `node tests/aether.e2e.cjs` from the
repository root with Playwright and Chrome available. The test uses temporary
storage and a loopback model fixture.

### Add a model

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
Use **Relay** for a fixed sequence of stages.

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
tool calls, errors and verification. Provider-supplied thinking stays expanded.
Click **Thoughts ON** or type `/thoughts` to open the larger trace.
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

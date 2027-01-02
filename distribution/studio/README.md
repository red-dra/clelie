# Tasks and the world library

Open Walk 3D and choose **Tasks** or press **T**. The old **Crew Studio.command**
shortcut now opens the same game. No second window or worker is needed.
Opening the board makes no model calls. One-time tasks have priority over
recurring work. Both task types use the same research, editing and review process.
When a permanent task yields during research, its remaining pass goes to
the queued one-time work. Calls already made can still use provider quota.

For player approval before delivery and inspectable stage outputs, see
the [task workspace guide](../../docs/aether/workflow/CONTEXT.md). The optional
brief checkpoint is separate from independent code review and PR approval.

## Assign work

1. Select models under **Models / Sign in**. At least two selected models are
   needed for an author and a separate reviewer. Tasks can use selected models
   before they choose their characters.
2. In **Tasks**, enter a goal, choose **One-time** or **Permanent** and check
   the access setting. It applies to every task in the run. **Research** is
   the default and keeps results off GitHub. Choose **Auto · Research &
   open public PRs** to let models commit reviewed changes and reports.
   Anyone can read these branches and PRs, even before a merge.
   **Answers** uses the ordinary discussion worker without GitHub access.
3. Assign and run the task, or save it and choose a pass budget. The crew
   can open at most one PR per pass. Repeating until stopped can use paid
   quota and create multiple PRs. Closing the tab leaves the host running.
4. In **Crew → Live log**, expand a proposal to compare each original snippet
   with its proposed replacement. The latest proposal opens automatically.
   In **Tasks → Pass activity**, choose **View changes** after the editor's
   changes pass the initial checks. For a completed pass, use **Work files →
   Edits** to compare revisions. **Skip current model**
   skips just that library call. **Stop worker** ends the run. A request
   already sent to a model or GitHub may still complete. Inspect GitHub
   before retrying an interrupted submission.
5. Read **Latest output** and the linked source revisions. Only a verified
   publication adds a PR badge. These badges stay on the task after later
   passes and restarts. A merge becomes available for research on the next
   pass. Rebuilding and releasing the game are separate steps.
6. For a document, assign a goal such as “Write a movement controls report
   for the game repository.” The crew can draft it, revise it after review,
   and submit the final Markdown automatically. **View output** and
   **Work files → Delivery** show verified links. A report can include
   citations or source excerpts. Use a read-only setting for sensitive work.

## Maintainer setup

Use a trusted Mac checkout with Git, Cargo, Xcode command line tools, Node
22.12 or newer and the GitHub CLI signed in with push access to publish PRs.
For game edits, install [OpenSpec and Lean](../../verification/README.md) and run
`node verification/check.mjs`. Run the checkout build directly or install the linked CLI from the root.

```sh
CLELIE_LIBRARY_ROOT="$PWD" cargo install --locked --path crates/clelie-cli --force
clelie world explore --open
```

The path identifies trusted local publisher code. Never point it at an
unreviewed checkout. The game starts the helper over pipes for one pass.
It has no web listener. Guests, hosted sessions and standard downloads
have no publisher. The optional legacy manual diff tool is available
to maintainers through `node distribution/studio/server.mjs`. To allow public
submissions from that tool, launch it with
`CLELIE_PUBLIC_PRS=1 node distribution/studio/server.mjs`. The in-game
worker always uses the setting chosen in Tasks.

The paired game keeps edits until the review tab confirms receipt. You can
reuse that pair for another proposal. Submit or discard the pending diff
before sending its replacement. Reloading the review tab recovers the pending
diff while the local review server is running. A failed GitHub preflight
leaves it available for retry. If main changes, inspect the reapplied diff
before resubmitting. The paired game receives the refreshed section for
future drafts and keeps unsent edits. Submit and discard also refresh the
selection from the local tracking ref when it advances.
If the edits conflict with main, the original diff stays available until
you discard it. The paired game then receives the fetched source. Once a
write starts, the submission ID is spent even if the response is lost.
Check GitHub before sending a new proposal from the same game tab.

Legacy Auto-improve reserves the crew across all its turns, including checks
between model calls. Chat and character changes resume when it finishes.
Local Skip waits for the host to release the specific turn. Puter Stop
discards late output locally. The provider may still charge for work sent.

## Research and publication

A rotating planner can request up to three searches, public HTTPS pages or
project excerpts per pass. [Exa](https://exa.ai/mcp) receives the search terms
or page URLs. This public service requires no player sign-in and may rate
limit requests. Keep private data out of searches. The task workspace shows
the retrieved excerpts and links. If a lookup fails, the crew receives an
unavailable result and that pass skips publication.

For project excerpts, the host automatically checks requested files against
the catalog in `library.mjs`. There is no per-file approval step.
The local helper resolves main once per repository
per pass and pins reads to those commits. The first read after a merge can
fetch missing Git objects without updating the worktree. Models receive
task context, selected excerpts and the section they are editing. This can
send source and local task details to the providers selected for the run.

On a linked host, crew chat, brief writers, planners, authors, reviewers and
answer contributors have project and public lookup tools in Research and Auto.
Parallel contributors can take up to 16 turns each and share the discussion's
three Exa lookups. Each model gets a separate scratch copy. In the Tasks
workflow, game editors and reviewers start from the pinned main commit with
the exact proposed section applied. Other requests use selected committed
files from local HEAD, which can differ from main. Source edits in these
copies disappear after the request. Use the crew shell for persistent files.
An explicit `team` consultation remains read-only in the caller's workspace.
Only the reviewed workflow can deliver changes. **Answers** skips tools.

Choose **Follow up** or name earlier tasks in the owner's goal or approved
brief. The host includes summaries of up to eight referenced board records
and offers `read_task` for the current and named tasks. Models can inspect
goals, briefs, statuses, previous results and PR receipts without access to
the world directory. PR links and retrieved web text cannot grant access.
These records are shared with participating providers. Avoid private details
in material intended for publication.

If a literal lookup misses
in a gameplay file, the helper checks the other island, controls, signals and
circuit files at the same commit. The citation identifies the actual match.
Embedded image data is excluded from excerpts.

- **red-dra/clelie** supplies game source, tests and documentation. Ready
  PRs target its main branch. The editable sections cover sky,
  terrain, architecture, landmarks, movement, materials, gameplay rules and
  island prompts. Each PR changes one section. An area with an open crew
  PR stays unavailable until the PR is closed or merged.
- **red-dra/clelie-play** supplies the public release guide, page and styles
  for comparison. It is a generated publication. Its files are read-only
  here so changes go through the source repository and release process.

When a task explicitly requests a PR, the planner takes the first edit
and other editors can step in if needed. Once one author produces a valid
game edit, it goes through implementation checks before review. A mismatched edit gets one chance
for correction within the pass budget. In other tasks, editors can build
on each other's work. A non-author checks the exact revision,
with one revision round if requested. A failed model can hand off to another
selected model. If only the designated reviewer can plan, the crew can
still research or answer unless the task requires a PR. Editing requires a separate author. The host
normalizes the plan's focus before editing and saving the PR receipt.
Each library pass has up to three more planning, editing
and review requests than the selected model count. Tool use can add
model calls within each request. A planning request has up to 12 turns,
and an editing or review request has up to 24. A malformed final reply
can trigger one additional attempt without tools. An ordinary answer or
research summary can also invoke the full discussion crew. The host checks
the board reservation before calls and publication. Stale tasks, unresolved
reviews and failed checks cannot issue a PR. Later passes retain the latest
discussion alongside the PR checkpoint. The host reduces optional context
when necessary to fit the 20,000-byte brief without cutting reviewed code.

### What the crew carries forward

The local worker starts a fresh conversation for each stage. The owner’s
goal and the approved brief stay intact. A permanent task carries its own
revision, pass count and last matching publication receipt. Prior answers
are untrusted notes. For a long answer the host keeps the opening, ending
and up to three passages selected for references, relevance, evidence and
remaining work. The view fits 1,200 characters. The journal keeps the full
answer. A model can request another range with `read_task` for the assigned
task or one explicitly referenced by the owner. A review still receives
the exact proposed revision and findings, independently of optional notes.

The [public handoff experiment](../../verification/handoffs.md) runs locally on
eligible peer reports and short previous results. It can remove formatting
and repetitive progress text to recover complete findings. A small learned
message is used only between local components. Providers see the selected
text. Original records, explicit requests and failure reports stay separate.

By default, equally ranked passages favor the most recent evidence. An
[optional offline pack](../context/README.md) can break a tie between
unprotected excerpts on the local Apple Silicon host. A named task retains
the opening of its preview. Original records, approvals, personas and access
remain independent of the selected text.

Every local router request reserves the configured output allowance and
estimates the assembled input, including instructions and tool schemas.
The estimate uses three rendered bytes per token, rounded up, plus the
largest observed shortfall on that speaker's current model. It cannot see
private provider instructions or the provider's exact tokenizer.
If protected content cannot fit the estimated window, the host reports
the shortfall before sending the request. Missing input usage remains
unknown. Trace sizing counters contain no prompt text.

After eight tool turns, five older batches become eligible for shortening.
After another five, the next five become eligible. At the lower of the
model's compaction threshold and 70% of the usable input window, earlier
assistant replies and eligible older results can shrink sooner. The latest
three batches, failed batches, calls, signatures, user instructions and
access restrictions survive. A second identical successful task read
prompts the speaker to use the evidence. A third asks for a conclusion
without tools. Changing a field, offset or result resets that sequence.
Shell commands and edits are never reused by this rule.

Hosted browser tasks keep bounded excerpts of the previous answer in the
browser. The local router budget and journal receipts apply to the Mac host.

### Provider recovery

For DeepSeek, the host can retry the same inference once after 750 ms if
the connection fails, the stream ends early, the model stalls, or HTTP
408, 429 or 5xx arrives before text or reasoning. A server cooldown
(`Retry-After`), partial text or a credential failure prevents automatic
retry. An extra inference may use provider quota. Previous tool results
stay in the request and the host does not rerun the tools. See
[DeepSeek's error guidance](https://api-docs.deepseek.com/quick_start/error_codes/).

Crew activity shows **Retrying** when the host starts recovery. If the
request still fails, the crew activity and trace show the failure
category, elapsed time and attempts. Provider error bodies and URLs stay
out of these diagnostics. The per-attempt inactivity limit defaults to
900 seconds and can be set with `CLELIE_MODEL_IDLE_SECS`. Streaming
keep-alives do not count as progress. A reply containing raw DSML tool
tags discards the entire tool batch. The tool loop asks for one corrected
answer with tools disabled.

## Crew shell

On linked Macs with `sandbox-exec`, the existing `run_command` tool supports
public HTTPS, local Git repositories, Python environments, Node and Metal.
Install dependencies inside the workspace. Available binaries depend on the
Mac. Each command starts a new shell. Model turn budgets bound the number of
calls. Longer tool loops can use more provider quota.

| Location | Lifetime and access |
| --- | --- |
| `$SRC` | Private source snapshot for one model request. The shell starts here. |
| `$WORK` | Persistent directory for the task or chat. Each parallel contributor gets its own directory, Git state, virtual environments and caches. |
| `$SHARED` | Persistent artifacts available to all tasks and crew chats in this world. Use for reusable datasets or model weights. |

Find saved files under `crew-files/task-<id>`, `crew-files/chat` and
`crew-files/shared` in the world state directory. Parallel contributors use
`crew-files/contributors/<task-or-chat>/<model-hash>`. The name comes from
the model ID and stays stable when the persona changes. Share deliverables
explicitly through `$SHARED`, using distinct filenames. Archiving a task preserves
its files. A working persona lasts for the request and can change at any
time. Clelie never loads a saved persona from these directories.

For example, a contributor can run `python3 -m venv "$WORK/venv"`, then
`"$WORK/venv/bin/python" -m pip install --only-binary=:all: packaging`.
For a long run, first save the script in `$WORK`. Send
`@start venv/bin/python experiment.py >run.log 2>&1` as the entire command.
The job starts in `$WORK` with a separate empty scratch directory. Read
progress with `tail "$WORK/run.log"`. Use `@jobs`, `@log ID` for status
and bounded final output, or `@stop ID`. Jobs retain no model session.
The host keeps the latest 32 jobs in memory. Foreground commands have
120 seconds. Up to four background jobs can run for six hours each.
Use **Tasks → Background jobs** to stop one. **Stop all jobs** is available
while the worker is idle. **Stop worker and jobs** cancels both when active.
A slot becomes available after its process has exited. Live shell work
defers automatic TUI restart and host replacement when switching models.

The host clears account variables. Shells begin with an authenticated
HTTPS proxy for public destinations on port 443. Clients must honor
`HTTPS_PROXY`. A web result switches the receiving model’s shell to
offline, read-only inspection for the rest of the request. If a contributor uses
a web source, the presenter inherits that restriction before seeing the
findings. A successful public shell connection switches the whole request
to inspection, even if a background job is still writing its log.
Group related downloads in one command.

During offline inspection, the crew can read files, use `@jobs` and check `@log ID`.
It cannot write files, start or stop jobs, or open new shell connections.
You can always stop jobs from **Tasks**. Each new request starts with its
own permissions. Within the same host session, once a background job has
connected, Clelie treats subsequent shell output and job logs for that task
or chat as external. Even a local command could read a downloaded file.

Direct sockets, private services, owner Git credentials,
the live checkout and the world journal stay outside the sandbox. Keep
private material out of shell inputs and saved files. Downloaded code
can read exposed files, send data to public services, consume disk and GPU
resources and change shared artifacts. Verify sources and model licenses
before use. Installing a model locally does not register a provider or
give it access to the owner's accounts.

After building the CLI, run `node tests/crew-tools.e2e.cjs` with a mock crew.
Set `CLELIE_LIVE_SHELL=1` for PyPI and GitHub reads and a live
background log check, `CLELIE_LIVE_WEB=1` for search and a contributor’s
web findings passed to the presenter, or `CLELIE_SHELL_UI=1` for the
mobile stop button with Playwright and Chrome. On Apple silicon,
`CLELIE_TEST_MLX=1` installs MLX in the disposable test environment and
quantizes a synthetic matrix on the GPU. It downloads no model weights.

## Validation and release

The local process reapplies literal edits to the fetched base, rejects
ambiguous matches, checks syntax and section boundaries, compares signatures
and screens for restricted browser access. These checks are heuristic.
The [scene validator](./scene-access.mjs) uses [Acorn](./vendor/acorn.mjs)
to distinguish local scene variables and property names from browser globals.
It checks loop, catch and destructuring bindings and distinguishes numeric
search results from strings used as property keys. The vendored
module and [MIT license](./vendor/acorn.LICENSE) are the unmodified
`dist/acorn.mjs` and `LICENSE` from `acorn@8.15.0`. No runtime install is needed.
Both manual and automated proposals use a scoped OpenSpec change. The
host checks Lean proofs and compares each candidate with the appropriate
predictions. The game checks run in a fresh, time-limited JavaScriptCore process with no file, network
or process APIs exposed to JavaScript. The scene test uses Three.js core,
mock drawing surfaces and a mock renderer. It constructs the city, steps
through dawn and night, and checks movement and camera transforms. The
gameplay test completes a circuit and round-trips its save. Failed
implementation examples go back to the automated editor within the call
limit. **Work files → Research** shows the spec and verification evidence.
See [coverage and limits](../../verification/README.md#coverage-and-limits).

Only the local publisher uses GitHub CLI credentials. It verifies the
source repository ID and main revision, writes a fresh `crew/` branch and
checks the resulting PR's open and ready state, repository, base, branch
and commit. The signed-in GitHub account is the author.

For reports, the worker saves the independently reviewed Markdown in the
private journal and rechecks the pass before writing. The document goes to
`docs/research/<content-id>.md`. If the response is lost, the publisher can
recover once using the same branch and base. It checks the single added file
and exact contents before reusing a commit. Only a verified receipt adds
links to the saved pass. If GitHub fails, check **Pass activity**. The local
report stays available. Questions, failed reviews and blocked implementation
attempts stay off GitHub. Earlier answers are never published retroactively.

**Read the entire diff before running changes in a real game.** Inspect
data access and compatibility, test with isolated accounts, and check
shaders, performance, reduced motion and before/after visuals. The smoke
tests cannot assess visual quality or guarantee safe behavior. You control
approval, merging and publication via the [release steps](../README.md).

## Test from the repository root

The browser tests require Chrome and Playwright. The workflow tests use
simulated providers and a local publisher.

```sh
cargo build --locked -p clelie-cli
cc -Wall -Werror -framework JavaScriptCore distribution/studio/check.c -o target/debug/clelie-studio-check
node --test tests/*.test.mjs
node tests/crew-tools.e2e.cjs
node tests/studio.e2e.cjs
IDLE_ONLY=1 node tests/aether.e2e.cjs
LIBRARY_ONLY=1 node tests/aether.e2e.cjs
CLELIE_BIN=target/debug/clelie node tests/aether.e2e.cjs
```

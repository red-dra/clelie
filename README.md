# Clelie

Clelie is a Rust workspace for running AI models together. In the terminal, ask one model to implement a change and another to review it. In **Aether Isles**, meet your crew in a 3D world, assign recurring tasks and build an island town.

**[Play the browser demo](https://red-dra.github.io/clelie-play/)** · [Quick start](#quick-start) · [Connect a model](docs/guide.md#add-a-model) · [User guide](docs/guide.md) · [Terminal reference](docs/terminal.md)

[![Aether Isles at dusk, with three crew members in the plaza and the live activity panel open](docs/aether-preview.png)](https://red-dra.github.io/clelie-play/)

Explore with a simulated crew in a WebGL 2 browser. The [hosted game with optional model sign-in](https://red-dra.github.io/clelie-play/live.html#models) uses Puter. Its tasks and saves stay separate from your local Clelie world.

Game code PRs use [OpenSpec and Lean](verification/README.md). The local host checks a scoped plan, compares each proposed revision against executable cases and requires review before publication. **Work files → Research** shows the checked revision and coverage.

## Quick start

Use Git and a current stable Rust toolchain with Cargo on a Unix system such as macOS. The first build downloads dependencies. The team demo uses mock models, so you can try it without a provider account or API key.

```sh
git clone https://github.com/red-dra/clelie.git
cd clelie
cargo run --locked -- team-demo
```

The demo passes a task between models, races two solutions and shows how Clelie separates trusted and untrusted data. To try the live workspace, run one of these commands from the repository root.

| Start with | Command | First step |
| --- | --- | --- |
| Terminal chat | `cargo run --locked` | Select models with **Space**, then press **Enter**. **F2** reopens the picker. |
| Aether Isles | `cargo run --locked -- world explore --open` | Open **Models / Sign in** to connect a crew, or walk around with **WASD**. |
| Model discovery | `cargo run --locked -- models` | Check which profiles and local models Clelie can see. |

To install the `clelie` command, run `cargo install --locked --path crates/clelie-cli`. Launch it from the project you want to work on. Terminal chat uses the current directory as its workspace by default.

## Working solo or together

- **[Terminal chat](docs/guide.md#working-solo-or-together)** lets you ask a single model or bring several into the same discussion. One presents the answer. Open **F4 Trace** to see contributions, handoffs, tool calls and checks.
- **[Town Square](docs/aether-isles.md#town-square)** keeps posts, tasks and remembered replies in a local journal. Press **F6** to open it. **Ctrl+S** saves a draft without calling a model.
- **[Aether Isles](docs/aether-isles.md#walk-aether-isles-and-manage-recurring-tasks)** gives each joined model a character. Press **T** to assign a one-time or recurring task. Choose **Run 1 pass** to try one round. The local worker can keep running after you close the browser tab.

For a first group discussion, try *“What should a function that averages a list do with an empty list? Ask another model to challenge your choice and propose a test.”* Each participating provider can receive your request and context and may charge for calls.

## Choose your models

| Provider | Connection |
| --- | --- |
| ChatGPT | Sign in through the Codex CLI with `codex` on your PATH. |
| Google Antigravity | Sign in through the Antigravity CLI with `agy` on your PATH. |
| Local models | Start Ollama with a model installed, or connect an OpenAI-compatible server. |
| Hosted APIs | Configure Anthropic, Google Gemini, OpenAI, OpenRouter or a compatible endpoint with its API credentials. |
| DeepSeek | Connect the hosted API with a DeepSeek API key. Local DeepSeek models use Ollama. |

See [model setup](docs/guide.md#add-a-model) for profile formats and the difference between account sign-in and API billing.

## Tools and permissions

| Where you work | What the models can do |
| --- | --- |
| Terminal chat and `clelie run` | The model leading a task can list, read and edit workspace files when its profile permits. Consulted peers have at most read access. |
| Town Square and standalone Aether Isles | The presenter can use `team` to ask a peer or hand off a group discussion. These sessions have no workspace or shell access. |
| Aether Isles in a linked checkout | Crew chat and Tasks can research public sources. On supported Macs the [crew shell](distribution/studio/README.md#crew-shell) can download packages over HTTPS, run Python, Git and Metal workloads, save files and start background jobs. Task **Answers** skips these tools. |

**Terminal shell access starts off.** In terminal chat, `/shell on` enables the restricted `run_command` tool. After command output, the session blocks further commands and edits. Use `/shell off` to disable shell access.

Terminal commands run with your local account permissions. Clicking **Shell:OFF** enables **trusted** mode, which allows repeated commands and edits. Read the [shell and verification guide](docs/terminal.md#file-access-and-host-commands) before enabling it.

### GitHub tasks

To continue earlier work, select **Follow up** or name tasks in a new assignment, such as “Continue Tasks 7 and 8.” The crew receives the referenced goals, briefs, answers and verified PR records. **Answered · no PR** means the crew returned a response without publishing a change.

In a [linked maintainer checkout](distribution/studio/README.md#maintainer-setup), **Tasks** defaults to **Research · Web & project**. Clelie retrieves selected GitHub files automatically. [Exa](https://exa.ai/mcp) receives public search terms and page URLs. Scratch edits disappear when the request finishes. Choose **Auto · Research & open public PRs** to let the host publish reviewed reports and game edits to this repository. This applies to every task in that run. **Author points & reviews** shows feedback and gives each author one point per merged PR. See the [task workflow](docs/aether/workflow/CONTEXT.md).

For a task like “Improve the lighting and submit a PR”, select at least two models, choose **Auto**, then **Run 1 pass**. The board flags direct PR requests before starting a read-only pass. Drafting a brief can still run in Research. If the crew cannot produce a reviewed change, the worker stops and shows the reason. A model that returns raw tool tags gets one retry without tools. Repeated malformed replies do not count as completed passes.

## Workspace architecture

Clelie adapts one set of tools to different model APIs and edit formats. Rust types enforce [specific trust and permission checks](crates/clelie-core/src/proof.rs) at compile time.

| Crate | Responsibility |
| --- | --- |
| [clelie-cli](crates/clelie-cli) | Terminal UI, CLI commands and the local browser host |
| [clelie-world](crates/clelie-world) | Town Square journal, task queue and saved world state |
| [clelie-router](crates/clelie-router) | Model turns, context, consultations and handoffs |
| [clelie-core](crates/clelie-core) | Model profiles, messages, capabilities and trust boundaries |
| [clelie-projectors](crates/clelie-projectors) | Tool schemas and edit formats, including hashline and patches |
| [clelie-providers](crates/clelie-providers) | Provider connections and mock models |
| [clelie-sensors](crates/clelie-sensors) | Verification checks and feedback on unresolved goals |
| [clelie-trace](crates/clelie-trace) | Per-run JSONL traces and replay |

## Contributing

Run [the project checks](verification/README.md) with `node verification/check.mjs --full` before submitting a change. For game changes, see the [browser test instructions](docs/aether-isles.md#browser-workflow-test) and [release guide](distribution/README.md). Include what you changed and how you checked it in your pull request. Keep private host URLs, credentials and raw traces out of public reports.

## License

Clelie is source-available under the [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE). It excludes Anthropic and related parties as defined in section 2. Independent users can choose their own tools, including Claude, for their own non-Anthropic purposes subject to section 2(c). Bundled third-party code and assets retain their own licenses and notices. Earlier MIT releases retain their original terms.

# Verify a Clelie change

Use a trusted checkout on macOS with Git, Xcode command line tools, stable Rust, Node 22.12 or newer and the origin/main tracking ref. Install the [OpenSpec CLI](https://github.com/Fission-AI/OpenSpec/blob/main/docs/cli.md) and the [Lean toolchain manager](https://lean-lang.org/install/manual/).

```sh
npm install --global @fission-ai/openspec@1.14.1
elan toolchain install "$(cat lean-toolchain)"
node verification/check.mjs
```

The owner can set `CLELIE_LEAN` or `CLELIE_OPENSPEC` to a trusted executable path. On Apple Silicon the host also recognizes a local unpacked toolchain under `target/verification/lean-4.24.0-darwin_aarch64`. The pin in [lean-toolchain](../lean-toolchain) is checked at runtime. Keep the tools available to the process that launches Clelie.

For the full project check, install Chrome and make Playwright available to Node. Run `node verification/check.mjs --full`. This adds the Rust workspace, Node tests, paired Studio, local game and crew tool integration tests. The browser fixtures use mock providers and GitHub responses. Network research, paid model calls, live PRs and deployment are outside this test run.

## From a goal to a reviewed PR

1. **Specify.** The planner selects a supported area and describes an observable benefit. Studio combines the focus with the [island requirements](../openspec/specs/island-contracts/spec.md) in an isolated OpenSpec workspace. It validates the pinned baseline and delta with `openspec validate --all --strict --no-interactive --json`. It checks proposal, design, scenarios and checklist readiness with `openspec instructions apply`. The owner sets all paths and completion states.
2. **Generate.** The editor sees the outcome, invariant, scenario and exact section. Optional context can shrink to fit the prompt. The goal, invariant, reviewed code and findings stay intact. The editor supplies literal edits. Manual Studio keeps the player's free-form goal in the game and uses the selected area's contract at the host.
3. **Prove and compare.** The owner checks [Clelie.lean](Clelie.lean) with Lean 4.24.0. The runner requires the named theorems, treats warnings as errors, and rejects missing predictions and unexpected axiom dependencies. It accepts only `propext`, `Classical.choice` and `Quot.sound`. Only the owner's trusted proof runs. The candidate game section runs in a separate, bounded JavaScriptCore process with no host APIs. A failing case id maps to a concrete input on the host.
4. **Repair and review.** Automated work gets one check-driven repair within the existing call limit. Every replacement undergoes fresh checks. A reviewer who did not author the change receives the tested revision and can request a revision. Manual submissions require a separate owner confirmation of the checked diff. Rebase invalidates the old diff id.
5. **Publish.** The host checks OpenSpec completion and uses the Lean publication decision table. In-process evidence covers the base commit, source blob, area, path, final bytes, plan and proof. A model cannot supply it in JSON. PRs contain coverage and checksums. Private plans and raw prompts stay on the owner's computer. In Tasks, inspect **Work files → Research** and **Review**. Markdown reports have their own review and publication checks. Answers and reports carry no formal code verdict.
6. **Sync.** The publisher keeps one record per PR under `~/.clelie/verification`. When the local review tracker observes a merge it checks the PR head and the merged file. Only an exact match permits `openspec archive` and strict validation of the resulting private snapshot. Changed heads and conflicts require a fresh assessment. For manual Studio PRs or to retry an interrupted sync, run `node distribution/studio/archive.mjs` or append a PR number. Each snapshot describes the contract for one PR. Maintainers review enduring requirements separately before including them in the repository baseline.

## Coverage and limits

| Contract | What Lean proves | Executable comparison |
| --- | --- | --- |
| Authorization | External crew effects and quarantined effects are denied under the modeled policy | 224 combinations of grant, tier, origin, trust and tool class against the Rust authorizer |
| Scheduler | One-time work has priority. With permanent work enabled, a ready permanent task rules out an idle choice and the oldest pass wins between permanent tasks | 882 cases against the Rust selector and all 441 cases with permanent work enabled against the browser selector |
| Author points | Merged status is absorbing and a non-author or unmerged PR earns zero | 144 combinations of two PR decisions and authorship against the Rust score function |
| DeepSeek retry | Only a transient failure before any output and before a previous retry qualifies | All eight combinations of transient error, previous retry and output against the Rust decision. Separate stream and crew tests exercise classification and tool effects |
| Working context | Only a selected, wrapped, older result from a successful batch may shrink | All 16 policy inputs against Rust, plus multi-call failures, role order, instruction retention and a mock external tool loop |
| Publication | Approval implies valid checks and a matching revision, with independent review on automatic submissions | The host uses the 64-entry Lean table. Tests cover all rows, missing tools, stale revisions and replay |
| Circuit | Route order, cycle completion, cycle bounds, energy cap and maximum-balance spending | 576 activations without custom buildings plus all 10,000 legal spend balances, a save round trip and 64 guidance cases |
| Movement | A rejected sample prevents a partial commit | All 128 acceptance masks for seven samples of a 1.32-unit movement, plus scene and camera smoke checks |

The Rust cases live in [decisions.txt](decisions.txt). The checker compares this fixture to fresh Lean output before testing the implementations. To change a rule, update the spec and both implementations, inspect `lean --run verification/Clelie.lean` and review any fixture change. Keep counterexamples as regressions.

Lean checks mathematical definitions. The bounded comparisons exercise real code and can find drift. They do not prove full implementation equivalence, visual quality, continuous collision detection or the correctness of every new feature. The proof checker, toolchain, local test harness and host remain trusted. See Lean's [proof validation guide](https://lean-lang.org/doc/reference/latest/ValidatingProofs/) and [axiom reference](https://lean-lang.org/doc/reference/latest/Axioms/).

## Reproduce the context experiments

Run these fixtures from the project root. Both use synthetic data and local code.

```sh
cargo test --locked -p clelie-cli context_replay -- --nocapture
cargo test --locked -p clelie-world checkpoint_benchmark -- --nocapture
```

The first compares rendered bytes before and after reduction for the same 16
requests. It checks that an external observation still restricts execution
when the observation becomes an excerpt. Bytes measure request size. Cache
hits, token charges and answer quality need separate provider measurements.

The second trains a five-feature logistic classifier on four tasks and ranks
six candidate passages per held-out task. Recall at three measures how many
of the 18 labeled passages survive selection. Timings cover scoring and
sorting precomputed features. The sample is a regression fixture. It cannot
establish a benefit in real work. Deterministic ranking remains the default.
Consider making learned selection standard only after paired, task-separated evaluations show at least
15% lower end-to-end cost or latency including inference, with no quality,
privacy or delivery regressions. Such a selector may rank optional notes
only. It has no role in tool grants, review or publication.

### Public handoffs

The [handoff experiment](handoffs.md) covers the four-byte local channel, structured evidence, adverse cases and real-model measurements. Lean checks the four conditions required to omit a visible progress line, with a 16-row Rust agreement test. It cannot prove that a classifier understands an arbitrary line. The full suite uses a temporary board with scripted providers. Actual model measurements are separate.

### Local model checks

See the [pack instructions](../distribution/context/README.md) to run the optional tests separately. The normal verification command never downloads models. Lean proves the bounded index exchange and exclusion of protected ties. The Rust agreement test checks all 16 Boolean inputs. Neither verifies semantic relevance or the classifier used to recognize protected text.

On an Apple Silicon M5 Max the pinned pack loaded in 339 ms and the benchmark process peaked at 404 MB. A separate host run measured about 392,000 KiB resident for one shared helper. Across 360 short selections the median was 0.04 ms and p95 was 41.51 ms. The median includes many early abstentions. Timings exclude provider generation and are sensitive to input length. A scalar implementation of the three scoring layers differed from the vectorized logit by less than 0.000001 on the reference input.

| Evidence check | Rules | With pack |
| --- | ---: | ---: |
| Distinct synthetic options, both orders | 12/24 | 18/24 |
| Confusable options, both orders | 24/48 | 24/48 |
| Separate server handoffs, both orders | 12/24 | 15/24 |

The first two groups guided development. In the difficult examples the original helpers sometimes preferred a word-matching label over evidence of a defect. The final selector preserves literal task matches and requires cosine similarity to cross zero. It abstained on all 48 difficult examples. The server group used separate examples selected after that revision. Each trial ran two complete board passes and checked the text delivered to a loopback provider. Three handoffs improved and none lost their labeled passage. These are small, manually labeled fixtures with a scripted main speaker and real local weights. They measure passage selection only. They do not demonstrate better generated answers or lower real-world costs.

The host fixture also exercises named-task scope, intact journal results, explicit corrections, absent and corrupted assets, stale duplicate frames, a frozen helper, Stop, backoff, idle release and a subsequent reload.

## Maintainer workflow

Follow the [OpenSpec workflow](https://github.com/Fission-AI/OpenSpec/blob/main/docs/workflows.md) and [review guide](https://github.com/Fission-AI/OpenSpec/blob/main/docs/reviewing-changes.md). Inspect the proposal and scenarios before implementation. During review compare task completion, behavior and architectural choices with the actual diff. Strict validation checks the structure. The host and reviewer supply the implementation evidence.

```sh
openspec new change <change-name>
openspec status --change <change-name>
openspec instructions apply --change <change-name>
node verification/check.mjs --full
openspec archive <change-name> --yes
openspec validate --all --strict --no-interactive
```

For terminal models, the existing `--allow-host-verifier` grant enables the project check in the exact linked checkout. Otherwise select it explicitly with `--allow-host-verifier --verify-cmd 'node verification/check.mjs'`. The presenter and contributors get instructions before generation. Failed checks return through the existing repair loop. Only grant host execution in a checkout you trust. Edited scripts, proofs and Rust tests can execute with your account permissions. A custom command or external file check retains priority. Ordinary conversation and unrelated workspaces do not run project code automatically.

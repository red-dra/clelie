# Crew Studio

The maintainer can ask a joined Aether Isles crew to write a change to the
game itself. Use **Evolve** for immediate construction and abilities within
one saved world. Use **Studio** for source changes you want to consider for
all players in a future release.

## Open a session

1. Finish or stop any existing task worker before starting a second one.
   Open **Crew Studio.command** from the trusted private checkout on your
   Mac. The launcher fetches main for comparison, builds the checked-out
   CLI, and starts a local game and review page. You need Cargo, Node
   22.12+, Git and a signed-in GitHub CLI with write access to
   `red-dra/clelie`. Keep this page and Terminal open.
2. Pick a source area and choose **Open local game**. Meet your models.
   The new game uses the default local journal. A worker already running in
   another host stays under that host's control. Opening Studio never starts
   model work. Keep the local URLs private.
3. In **Outputs**, pick a saved answer and **Prepare a draft PR from this
   task**. Inspect the goal, editable excerpt and source before choosing
   **Draft and review**. At least two joined models are needed. One reviews
   the proposed code separately from its authors. If challenged, the last
   author gets one revision and the reviewer checks the revised code.
   Unresolved objections block that draft. Each run uses at most one call
   per joined model plus two for revision and review. These calls are
   separate from the task pass budget and may cost money. **Stop** discards
   the draft, but an in-flight call may still incur charges.
4. **Send edits to my Mac for review** returns the proposed edits to the
   review tab. Check every line before selecting **Open draft pull request**.
   Creating the draft writes to a fresh `crew/` branch. The GitHub account
   used by the CLI will be the author. Studio never approves, merges,
   releases, or changes the working tree.
5. Stop the local review server with Control-C. Reopen the launcher for a
   fresh base if main has changed.

For a standalone proposal without the task review cycle, open **Studio**
and enter a goal directly. For an existing Studio-enabled Mac host or hosted
game, run `node distribution/studio/server.mjs` after fetching main and
select the matching pairing option. Guest invites cannot pair.

## Review and release

A proposal is limited to one selected JavaScript section. The local process
reapplies literal edits to the fetched base, rejects ambiguous matches,
checks JavaScript syntax without execution and displays a diff. It accepts
only the ID of that exact diff for submission. Credentials stay with the GitHub
CLI. Game code and models never receive the repository credential. The
publisher checks the private repository ID before writing and verifies
the returned draft, base, branch and head commit before showing a PR link.

**Read the whole diff before running any proposed code.** Syntax checks
cannot detect unsafe behavior, broken gameplay, shader errors or regressions.
Check network and storage use, compatibility with saves, reduced motion and
performance. Start testing in an isolated environment with test providers,
no secrets, and a clean browser profile. Capture a before/after for visual
changes. Request revisions or close proposals that miss the goal.

Mark a good draft ready for review. After human review and merge, build from
the reviewed main revision using the [release steps](../README.md). Check
the embedded game, live page and Mac ZIP before publishing. Nothing in
Studio automatically updates a live build.

## Test the workflow

Run from the repository root. The browser tests require Chrome and Playwright.
They use mock providers and a local submission fixture.

```sh
node --test tests/studio.test.mjs
node tests/studio.e2e.cjs
cargo build --locked -p clelie-cli
CLELIE_BIN=target/debug/clelie node tests/aether.e2e.cjs
```

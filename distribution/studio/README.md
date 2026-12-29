# Crew Studio

The maintainer can ask a joined Aether Isles crew to write a change to the
game itself. Use **Evolve** for immediate construction and abilities within
one saved world. Use **Studio** for source changes you want to consider for
all players in a future release.

## Open a session

1. In a trusted checkout of the private Clelie repo on your Mac, open
   **Crew Studio.command**. It fetches main and starts the review page on
   loopback. You need Node 22.12+, Git and a signed-in GitHub CLI with write
   access to `Ismail-Mokoena/clelie`. Keep this page and Terminal open.
2. Pick a source area. **Open Puter game** opens the hosted game. For a Mac
   crew, start Walk 3D first, choose **Use my Mac host instead** and paste
   its private loopback URL into the local page. Both routes require a build
   that includes Studio. The regular game and guest invites lack the
   maintainer pairing. Keep your local URLs private.
3. Meet your models. Click **Studio**, inspect **Source shared with the
   crew**, and give a precise goal, such as “Give each cloud bank a
   different drift speed while respecting reduced motion.” Drafting sends
   the selected section and goal to your joined models in turn. Calls may
   cost money. Each sees earlier accepted edits and can pass. Stop discards
   the draft, but a call in progress may still incur charges.
4. **Send edits to my Mac for review** returns the proposed edits to the
   review tab. Check every line before selecting **Open draft pull request**.
   Creating the draft writes to a fresh `crew/` branch. The GitHub account
   used by the CLI will be the author. Studio never approves, merges,
   releases, or changes the working tree.
5. Stop the local review server with Control-C. Reopen the launcher for a
   fresh base if main has changed.

## Review and release

A proposal is limited to one selected JavaScript section. The local process
reapplies literal edits to the fetched base, rejects ambiguous matches,
checks JavaScript syntax without execution and displays a diff. It accepts
only the ID of that exact diff for submission. Credentials stay with the GitHub
CLI. Game code and models never receive the repository credential.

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

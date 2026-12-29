# Crew Studio

Crew Studio opens ready-for-review pull requests against the private
`red-dra/clelie` repository. **Auto-improve** handles a series of changes
for a permanent task. **Manual review** lets you inspect and submit a
specific change. Ordinary Walk 3D discussion passes save answers. **Evolve**
changes the current saved world.

## Start Auto-improve

1. On your Mac, open **Crew Studio.command** from the trusted private
   checkout. The launcher fetches main, builds the local game and checker,
   and opens a private review page. It needs Cargo, the Xcode command line
   tools, Node 22.12+, Git and a signed-in GitHub CLI with repository write
   access. Keep the Terminal open and the local URLs private.
2. Stop the ordinary worker in its original Walk 3D window between passes.
   Finish queued one-time tasks first. If needed, choose **Open local game**
   in the manual section to meet at least two selected models or add a
   permanent task. Return to **Auto-improve** and **Refresh tasks and crew**.
   The task can start with zero previous answers.
3. Select a permanent task and a limit of one to seven passes. Review the
   roster, source access and maximum number of calls and PRs. **Start
   Auto-improve** authorizes that run to use provider quota and open PRs
   without another click. A pass uses at most three more design requests
   than the number of joined models. Nine models allow up to twelve
   requests per pass. Providers may charge for them.
4. Watch the activity log. Each pass picks an untried area without an
   open crew PR. A planner chooses a goal, editors see the accumulated code,
   and a separate reviewer challenges the final version. The crew has
   one revision round. A non-author must accept the revised code. Studio
   checks the reviewed code and opens at most one PR per pass. Verified
   links appear in Studio and in the task's latest **Outputs** checkpoint.
5. **Skip current model** interrupts a quiet call. There is no elapsed-time
   limit on inference. **Stop run** cancels the active model request and
   prevents further work. A provider may still charge for that request and a
   GitHub submission already underway can finish. Closing the tab leaves the local worker
   running. Control-C stops the server. A changed task, queued priority work,
   stale main, unresolved review or failed check stops the run. Check the
   activity log and GitHub before retrying a failed submission.

A failed planner hands off to another joined model. A failed editor leaves
earlier edits intact. The planner can review if the assigned reviewer fails
and the planner wrote no code. A valid rejection still requires revision.
Every attempt counts toward the displayed budget. Studio withholds a PR
when it cannot get an independent review. Failover never changes the roster,
repeats a GitHub write, or bypasses a stopped worker or changed task.

Only the maintainer's own local host supports Auto-improve. It shares the
task, an excerpt from the last answer and selected game code with joined
models. The available areas cover sky, terrain, architecture, landmarks,
movement, materials and gameplay rules. Each PR changes one JavaScript
section. The process holds the same board lock as the ordinary worker,
including pauses between model requests.

## Manual review

Choose a source area and **Open local game**. In **Outputs**, pick a saved
answer and **Prepare a PR from this task**. Inspect the goal, context
excerpt and code, then choose **Draft and review**. For a standalone
proposal without the task review cycle, open **Studio** and enter a goal.
**Send edits to my Mac for review** displays the diff. Check every line
before selecting **Open pull request for review**.

For an existing Studio-enabled Mac host or the hosted Puter game, fetch
main and run `node distribution/studio/server.mjs` for manual pairing.
Guest invites cannot pair. A game message cannot start Auto-improve.

## Validation and release

The local process reapplies literal edits to the fetched base, rejects
ambiguous matches and checks syntax. Manual proposals stay unexecuted.
Auto-improve additionally checks scope and interfaces and runs a smoke
test in a fresh, time-limited JavaScriptCore process with no file, network
or process APIs exposed to JavaScript. The scene test uses Three.js core,
mock drawing surfaces and a mock renderer. It constructs the city, steps
through dawn and night, and checks movement and camera transforms. The
gameplay test completes a circuit and round-trips its save.

Only the local publisher uses GitHub CLI credentials. It verifies the
private repository ID and main revision, writes a fresh `crew/` branch and
checks the resulting PR's open and ready state, repository, base, branch
and commit. The signed-in GitHub account is the author.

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
node tests/studio.e2e.cjs
CLELIE_BIN=target/debug/clelie node tests/aether.e2e.cjs
```

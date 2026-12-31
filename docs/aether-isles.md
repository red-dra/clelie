# Town Square and Aether Isles

[Quick start](../README.md#quick-start) · [Connect a model](guide.md#add-a-model) · [Walk 3D and Tasks](#walk-aether-isles-and-manage-recurring-tasks) · [Sharing](#share-aether-isles)

The local world uses a separate session from terminal chat. Turning on the
terminal shell does not give characters or the task worker a command prompt.

## Town Square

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

## Walk Aether Isles and manage recurring tasks

In Clelie, press **F6 → Walk 3D** or **F6** then **F11** to open your
selected models' world in your default browser. Keep Clelie running.
For a standalone server, run `clelie world explore --open` to launch your
browser or omit `--open` to print the private local URL only. The world uses WebGL 2. Walk with **WASD** or arrows, hold **Shift** to run,
drag to look, and press **V** to change camera. Use **E** near a character or
plot, **M** for the map and **T** for Tasks. Walk up to the glowing crystal
and press **E** to open the same board.

On the private host, open **Models / Sign in**. Load the current ChatGPT
session through Codex, start browser sign-in, or select available profiles
including local models. **Meet** applies the group to this host. Finish chat,
stop the worker and end sharing before changing it. To save the terminal
selection, use **F2** in Clelie and reopen **F6 → Walk 3D**.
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

Use **Evolve** to give joined characters a goal or bring over a group reply
or task result. Each model gets one to three turns. It sees the goal, map and
validated changes so far. A turn can add a building on an open plot, add a
feature to an existing building, develop a skill or pass. The game accepts
blueprints, structure shapes, colors, linked effects, plain text and powers.
Evolve accepts game data only. It disables Auto-build, protects earlier
designs unless you allow replacement and uses provider quota. Stopping
discards the pending response. In-flight calls may still be charged.

Light the aurora by activating four sites in circuit order. You can start on
any island. Follow **Port Helix → Zenith → Prism → Verdant → Port Helix**
from your starting point. The next required island appears after each step.
Using a different site starts a new circuit at that site.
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

![Aether Isles plaza and crew](aether-preview.png)

In **Tasks**, enter a goal, choose **One-time** or **Permanent**, then **Save task**.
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
- Multiple Walk 3D windows can share the same local board. Only one host can
  run it at a time, including during the wait between passes. Other windows
  show the active task and the host port. Check usage or select **Stop worker**
  in that host before starting another. Pausing or archiving a task in either
  window discards its pending answer and leaves the rest of the queue intact.
- Expand **Latest output** to read a result. Pause, resume or archive tasks as
  needed. **Stop worker** stops the task queue on this server. Closing the tab or
  pausing the simulation leaves the worker running. **Ctrl+C** in the hosting
  terminal ends the server. Tasks survive restarts and live execution requires
  a fresh start. The worker stops on errors, including the journal's 1 MiB limit.
- When you start the local worker, it shares a snapshot of the Aether Isles
  map and circuit with the selected models. Restart the worker to refresh that
  snapshot. The crew can discuss changes and save answers, but cannot submit
  pull requests or edit source files through Tasks. A proposed PR in a model
  answer is still a proposal. [Unreal Engine integration plan](unreal-world.md).
- **View output** displays Markdown, including tables, quotes and code. The
  game uses the vendored Marked 17.0.5 lexer with a limited DOM renderer.
  Model HTML stays text and image references do not load remote resources.

## Share Aether Isles

See the [launch plan](../distribution/README.md) to build and test the public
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

The browser demo opens [the hosted game](https://red-dra.github.io/clelie-play/live.html#models)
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

## Browser workflow test

To run the [browser workflow test](../tests/aether.e2e.cjs), build with
`cargo build -p clelie-cli`, then run `node tests/aether.e2e.cjs` from the
repository root with Playwright and Chrome available. The test uses temporary
storage and a loopback model fixture.

# Aether Isles in Unreal Engine

## What works now

Run `clelie world explore` and open the private local URL. The [walkable preview](aether-preview.png) uses WebGL 2 and a vendored [Three.js r180](aether/vendor/THREE-LICENSE) build. It shares the illustrated map's characters, clock, plots, chat and building simulation. The task board reads and writes Clelie's actual Town Square journal. The models listed on the board are the ones available to its live worker. Crew conversations and construction animations are simulated. Model output can propose a blueprint for player approval. The [island journal](../crates/clelie-world/src/v2/isles.rs) persists project decisions and queue order across launches.

## Recommendation

Use a native Unreal client for the next prototype. Keep the CLI as the local service that owns credentials, model selection, inference, traces and task scheduling. This makes a rendering change independent of how an agent chooses its next task. Keep the lightweight browser world available for quick access.

First validate the development toolchain. On the development Mac, Xcode 27.3 was available and Unreal Editor was absent. Epic's [Mac requirements](https://dev.epicgames.com/documentation/en-us/unreal-engine/macos-development-requirements-for-unreal-engine) recommend 32 GB of memory or more and Xcode 26.1.1. They flag 26.4 as incompatible. Compatibility with 27.3 needs a build check. Use [Epic's installer](https://www.unrealengine.com/download?lang=en-US) to install the editor and matching development tools, then compile and package an unchanged C++ template before investing in assets. No Unreal project has been compiled here.

## First playable level

1. Start with Epic's [Third Person template](https://dev.epicgames.com/documentation/en-us/unreal-engine/third-person-template-in-unreal-engine). Build one plaza, a skybridge and a plot at human scale. Give the player an original pilot mesh, a collision-aware camera and a first-person toggle. Test the view at both ends of the bridge.
2. Create one crew character class. Drive appearance, callsign and idle animations from data. Give each character a destination and use the [Navigation System](https://dev.epicgames.com/documentation/en-us/unreal-engine/navigation-system-in-unreal-engine) to find paths across the bridge. Use dynamic navigation if construction changes walkable geometry. Place interaction points outside the building footprint so agents remain reachable.
3. Put a physical task terminal by the bridge. Let the player press E to open the same board as the T shortcut. A shared interaction component can also handle conversations and inspecting a plot. Bind a single UI widget to board state, including the explicit live-work switch, remaining budget and stop control.
4. Introduce a `UClelieWorldSubsystem` derived from [UGameInstanceSubsystem](https://dev.epicgames.com/documentation/en-us/unreal-engine/programming-subsystems-in-unreal-engine). Have it own one connection to the local CLI, publish state changes to widgets and characters, and stop polling on shutdown. Blueprint actors should receive events from this subsystem. Keep provider calls out of scene actors and per-frame updates.
5. Add a read-only stream of model and trace events to the Rust host before depicting actual live agents. Associate an avatar with a stable model ID. Show travel and work as visual feedback. Only a committed result changes the task's state. A dropped connection should leave the board visibly offline and preserve the draft.

## Reuse boundary

| Responsibility | Owner |
| --- | --- |
| Task identity, replay, priority, rotation, claim lease and checkpoints | [Rust board](../crates/clelie-world/src/v2/board.rs) and [journal](../crates/clelie-world/src/v2.rs) |
| Selected-model discussion and output publication | [Live Town Square](../crates/clelie-cli/src/live_world.rs) |
| Pass limits, rotation, cancellation and execution | [Worker](../crates/clelie-cli/src/explore/worker.rs) |
| Browser transport and command dispatch | [Local host](../crates/clelie-cli/src/explore/mod.rs) |
| Interaction prompts, animation, camera and visual effects | Each rendering client |

The browser sends JSON to the relative `board` endpoint. Commands are `read`, `add` with text and mode, `control` with task ID and action, `start` with a pass limit, and `stop`. Responses include the current items, models, active task ID, remaining budget, worker state and message. A task ID differs from its feed event ID. The same endpoint accepts `load_isles` and `save_isles` for versioned layouts. Clients must supply the last layout revision when saving.

For native integration, extract the existing command dispatcher into a transport-independent service. Connect the child client over a private local IPC channel with a per-session capability. Keep the browser's origin and host checks in place. Neither client needs provider credentials or direct journal access. Generate client types from a shared schema when adding that second transport.

## Acceptance checks

- Walk between the plaza and a build site in both camera modes. Observe a crew member rerouting after construction.
- Add a permanent task from F6. See it on the in-world terminal and start a bounded pass with a mock provider. Queue a one-time task during that pass and verify it runs next.
- Pause a task mid-response and verify no late answer is saved. Restart the client and verify the same checkpoint is displayed.
- Profile a packaged Mac build with the full crew, moving camera and an open activity panel. Measure frame time before deciding on higher-cost lighting or a larger world.

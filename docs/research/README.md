# Aether Isles research

## Current reports

[Exploration review](62c1672140f1ff7fa4a3.md) examines the starting layout, circuit guidance and building readiness. It includes three proposed playtests. The original filename remains stable so links from [PR #6](https://github.com/red-dra/clelie/pull/6) still work. The hash identifies the first submitted version.

## Withdrawn material

The building-level proposal from [PR #7](https://github.com/red-dra/clelie/pull/7) was a fallback chat reply without an independent review. It has been withdrawn. Use the game code for current behavior.

| Mechanic | Current behavior |
| --- | --- |
| Building actions | [Activation](../aether/circuit.js) charges the next site. Launch Bay grants Zenith energy without a launch fee. The [shuttle flight](../aether/scene.js) is visual. |
| Crew abilities | [Evolve](../aether/evolution.js) summarizes the last 12 gifts. Casting uses one energy from the plot with the most charge. Ties go to the lowest plot index. The [power validator](../aether/circuit.js) accepts `trail`, `bloom` and `echo`. |
| Timing | Evolve rounds count model turns. Circuit progress follows activations. A new effect measured in gameplay rounds would need its own timing rules. |
| Saves | The [project serializer](../aether/board.js) stores the site, plan, skin, lead, optional builder identity, ownership and completion. Persistent levels would need explicit serialization, validation and compatibility tests. |

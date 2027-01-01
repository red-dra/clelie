# Aether Isles task workspace

This is the map of the task stages. The game host owns the queue, model selection, access level, budget and publisher. Each model receives the instructions for its current job. The player can inspect intermediate work from **Tasks**. No stage can grant itself a tool or permission.

## How to use it

1. Open **Tasks** with **T**. Add a one-time or permanent task. To steer the work before delivery, check **Review a brief before work starts**. Leave it off to use the ordinary flow.
2. Start the worker. A brief uses one run slot and an extra crew round, which can cost money. It cannot publish changes. In Research and Auto, brief authors can use project tools and public web sources. A waiting brief leaves the queue available to other tasks. The worker stops if the brief is the only work left.
3. Select **Review brief** to see the formatted direction and acceptance check. Use **Edit Markdown** to revise it and **Preview** to check the result. Choose **Approve & queue**. **Queue a new brief** requests a new planning round. A running worker can take queued work immediately. Otherwise choose the desired access and run budget.
4. For permanent work, **Reuse this brief for future passes** keeps the same direction until you edit or replace it. Leave it unchecked for a fresh review each cycle. **Edit brief** can correct a saved direction without paying for a new plan.
5. After completion, open **Work files**, select a pass, then select a stage. **Delivery** shows the final Markdown and links to any verified PR and its commits. Approving a brief never approves or merges a PR.
6. On a linked Mac host in **Auto**, the crew can choose a game change or a written report for either task type. After an independent model approves the final revision, the worker commits it and opens a ready PR automatically. **View output** and **Delivery** show verified links. Use **Research** or **Answers** to keep work off GitHub.

For example, give the crew a goal of improving dawn visibility. In the brief, specify that the player should see the next bridge from Port Helix and still distinguish the path at night. Inspect the research links, compare revisions, and check the reviewer's finding against those two conditions. A smoke test alone cannot judge visibility.

## Continuing a task

Select **Follow up** on an earlier one-time result to prepare an assignment, or name the original tasks directly. For example, “Continue Tasks 7 and 8” includes both goals and prior deliveries. Local task numbers are distinct from GitHub PR numbers. A PR mention alone does not expose private task data.

In a linked checkout, the host supplies a snapshot of the referenced records to brief writers, planners, editors, independent reviewers and answer contributors. In Research and Auto, `read_task` returns the current task or one of the first eight tasks specifically named by the player in the task or approved brief. A model can page through the full goal, brief or previous result. Archived tasks are excluded. Treat previous answers as proposals until a receipt verifies publication. An answer without a PR ends a one-time pass and leaves a follow-up available.

## Verification

For game edits, open **Work files → Research** to see the OpenSpec proposal,
design, acceptance scenarios, checklist and checked revision. The owner host
runs Lean and compares the proposed game behavior against selected cases.
A failed example returns to the editor within the existing call limit.
The reviewer challenges the passing revision against the original goal.
[Coverage and limits](../../../verification/README.md) explains which properties are proved.

## Stage map

| Stage | Reads | Produces |
| --- | --- | --- |
| [01 Brief](01-brief/CONTEXT.md) | Goal, world snapshot and a bounded previous result | Editable Markdown and an explicit player decision |
| [02 Research](02-research/CONTEXT.md) | Goal, approved brief if present, available areas, catalog and selected context | Route, source queries, public web links, pinned GitHub references, excerpts and records of library requests |
| [03 Edit](03-edit/CONTEXT.md) | Goal, approved brief, current source or report, selected evidence, stable rules and feedback when revising | Literal changes or a complete Markdown revision with author and revision numbers |
| [04 Review](04-review/CONTEXT.md) | Goal, approved brief, complete candidate, stable rules and an earlier objection when applicable | Decision and finding tied to the revision |
| [05 Delivery](05-delivery/CONTEXT.md) | Guided answer context or publisher evidence | Markdown answer or verified PR receipt |

Answers skip web and workspace tools. Research can search public sources, read GitHub files, run isolated checks on supported Macs and answer. Auto can also edit one supported section or submit a requested report. The host reapplies literal code changes and runs game checks before publication. Reports include the reviewed Markdown and source links. The reviewer must be a non-author for either kind of PR. Ordinary answers can use one model. The local library handles tasks with and without a brief. The browser edition supports briefs and answers.

## What can change

The trusted linked checkout reads the stage files for new work. Standard CLI builds and browser exports bundle the brief and delivery contracts at build time. Keep the headings **Inputs**, **Process** and **Outputs**. Edit a process or [world rules](references/world-rules.md) to change repeated behavior. Use a task brief for a single assignment.

Stages 02–04 select optional fields by name under **Inputs**. The loader in [workflow.mjs](../../../distribution/studio/workflow.mjs) allows the following selections. Core fields, required output schemas, task access and review checks stay in code.

| Stage | Permitted optional inputs |
| --- | --- |
| Research | `world`, `taskNotes` |
| Edit | `research`, `world-rules`, `taskNotes` |
| Review | `world-rules`, `research` |

For instance, remove the `world` line from research to stop sending the map to the routing call. The reviewer normally gets the complete proposed section without the planner's discussion or library excerpts. Unknown input names stop that stage. Each library request records the actual fields sent and the byte length of its design brief. These counts exclude provider formatting and are not token or billing measurements. A large request can omit optional evidence and reduce notes to fit the 20,000-byte limit. The approved brief and reviewed code cannot be shortened automatically.

## Local files and privacy

The default private root is `~/.clelie/world/workspaces/task-<id>/pass-<n>/`. With a custom state directory, look under its `workspaces` folder. Stage names match the table above. Within a stage, look in `output/`.

- Before approval, edit the displayed `draft-<id>.md` in place or use the game editor. Reopen the review after editing on disk. A stale tab cannot approve a different draft. The brief limit is 6,000 UTF-8 bytes. Keep directories private and files readable only by the owner.
- The host rechecks `approved.md` against the journal before use. If it changed, use **Edit brief** to confirm the intended version. Approval records never come from model messages or edited files.
- On delivery the local host exports applicable files including `sources.json`, `edits.json`, `reviews.json` and `result.md`. They may contain private source. Inspect them before sharing. The journal remains authoritative. Archiving hides a task and its files from the board and leaves the local records on disk.
- The hosted edition keeps at most five completed passes per task in the browser profile. Archiving removes those records. No private workspace ships inside a game export. Each selected provider can receive the data used for its stage.
- Use the updated host for a world after enabling brief review or submitting reports. Earlier versions cannot replay the new journal events.

## Why this design

[Van Clief and McDermott, ICM v2, sections 3–5](https://arxiv.org/html/2603.16021v2) describe separating standing references from the work of a particular run. They specifically identify real-time agent interaction as a weak fit for sequential file handoffs. Clelie therefore keeps live chat, parallel contributions, cancellation and failover in the existing runtime. The numbered files give players a checkpoint inside the normal task board. The [authors’ conventions](https://github.com/RinDig/Interpretable-Context-Methodology/blob/main/_core/CONVENTIONS.md) informed the contract format.

The paper's early observations come from informal practitioner reports on one model family. Its section 6 discusses provenance and incremental work as future directions. Clelie records explicit inputs and revision links. It cannot determine which passage caused a particular model decision. [AI Chains](https://arxiv.org/abs/2110.01691) motivates editable intermediate work. [Lost in the Middle](https://aclanthology.org/2024.tacl-1.9/) motivates testing where relevant context appears. Neither establishes a quality or cost improvement for this game.

To evaluate that question, compare matched tasks with the same models, source revision, settings and rubric. Record missed acceptance checks, review revisions, input tokens, total cost including the extra brief, and time to a usable result. The automated tests cover control flow and data boundaries. They do not rate live model quality.

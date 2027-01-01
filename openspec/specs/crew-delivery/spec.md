# Checked crew delivery

## Purpose
Keep game code proposals tied to an explicit player outcome, independently reviewed file bytes and reproducible evidence before the local owner writes a GitHub PR.

## Requirements

### Requirement: Specify before editing
The host SHALL prepare an OpenSpec change for a scoped game edit, including a proposal, design, delta scenarios and tasks, and supply its acceptance criteria to the crew.

#### Scenario: Selected area
- **WHEN** a planner picks one supported area
- **THEN** the host validates the change and passes its intended behavior and preserved invariant to the editor and reviewer

#### Scenario: Missing verifier
- **WHEN** a required verifier cannot run
- **THEN** the owner sees an actionable failure and the code publication is withheld

### Requirement: Challenge the tested revision
The host SHALL run the selected implementation checks before accepting a revision for automated review and require an independent positive decision on that revision.

#### Scenario: Failed example
- **WHEN** a proposed rule spends energy from the wrong site
- **THEN** the editor receives the failing input within the call budget and the reviewer only sees a passing revision

#### Scenario: Rebase
- **WHEN** a manual diff is reapplied on a new main
- **THEN** fresh checks and a new maintainer decision are required

### Requirement: Evidence at publication
The publisher SHALL require host-generated evidence matching the exact base, area, specification and file bytes, and disclose the coverage of the checks.

#### Scenario: Stale pass
- **WHEN** the proposed file differs from the validated file
- **THEN** no branch is written

#### Scenario: Reviewed game edit
- **WHEN** a checked revision passes review and existing GitHub authorization
- **THEN** the PR records the checked revision and test coverage without disclosing task notes

### Requirement: Executable agreement
Project verification SHALL compare production authorization, task selection, points and circuit decisions against predictions from checked Lean definitions.

#### Scenario: Divergence
- **WHEN** an implementation disagrees with the predictions
- **THEN** project verification fails with a reproducible case

### Requirement: Recover a malformed Antigravity decision

The world router SHALL discard malformed Antigravity decisions and allow at most one tool-free correction in that turn.

#### Scenario: Valid correction
- **WHEN** the initial Antigravity decision is malformed and the correction is valid
- **THEN** the crew receives only the corrected answer and no action from the malformed reply is executed

#### Scenario: Repeated failure
- **WHEN** the correction is malformed too
- **THEN** the request stops or follows existing provider failover without another correction for that turn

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

### Requirement: Account for unavailable contributors
The host SHALL preserve a sanitized provider reason in the owner trace and crew activity without exposing payloads, credentials or URLs.

#### Scenario: Unavailable DeepSeek peer
- **WHEN** a peer exhausts a transient failure retry
- **THEN** the peer trace terminates and the crew sees the failure type and attempt count while another successful participant can finish

#### Scenario: Invalid credentials
- **WHEN** the server returns HTTP 401
- **THEN** no retry occurs and only a safe status is reported

#### Scenario: Delayed second attempt
- **WHEN** an eligible request is retried
- **THEN** crew activity shows the safe first failure and the retry without adding a participant response

### Requirement: Bound DeepSeek recovery
The router SHALL allow one delayed retry of a transient DeepSeek inference before visible output, while respecting cancellation and preserving existing tool results.

#### Scenario: Interrupted response
- **WHEN** the first attempt is interrupted before visible output
- **THEN** only the same inference is repeated and only its complete result is eligible for tool execution

#### Scenario: Raw tool markup
- **WHEN** the model returns raw DSML as text
- **THEN** the malformed reply cannot authorize tools or become a public contribution

### Requirement: Record an actual approval
The automatic publisher SHALL require a positive independent review of the exact verified revision.

#### Scenario: Missing decision
- **WHEN** only a reviewer identity and matching source are supplied
- **THEN** approval fails before any GitHub write

#### Scenario: Review superseded
- **WHEN** the reviewer requests changes during the final publishing checks
- **THEN** the earlier approval cannot authorize a write

### Requirement: Continuous permanent work
During an active run with budget remaining, the host and browser SHALL dispatch the next eligible task without a fixed delay between passes.

#### Scenario: Permanent tasks rotate
- **WHEN** a permanent pass completes and another permanent task is ready
- **THEN** the oldest eligible task receives the next pass without waiting for a cooldown

#### Scenario: Only one permanent task
- **WHEN** the only eligible permanent task completes a pass
- **THEN** its next pass receives the prior result immediately

#### Scenario: Priority or stop
- **WHEN** a one-time task is queued before the next dispatch
- **THEN** it takes priority and no further calls start after Stop or budget exhaustion

#### Scenario: Review required
- **WHEN** an unlimited run must wait for a permanent task's brief approval
- **THEN** the task waits without making calls and becomes eligible on approval in the same run

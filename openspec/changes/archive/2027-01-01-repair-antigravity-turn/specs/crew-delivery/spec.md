## ADDED Requirements

### Requirement: Recover a malformed Antigravity decision

The world router SHALL discard malformed Antigravity decisions and allow at most one tool-free correction in that turn.

#### Scenario: Valid correction
- **WHEN** the initial Antigravity decision is malformed and the correction is valid
- **THEN** the crew receives only the corrected answer and no action from the malformed reply is executed

#### Scenario: Repeated failure
- **WHEN** the correction is malformed too
- **THEN** the request stops or follows existing provider failover without another correction for that turn

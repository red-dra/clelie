## ADDED Requirements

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

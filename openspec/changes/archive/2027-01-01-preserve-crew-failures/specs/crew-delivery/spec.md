## ADDED Requirements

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

## ADDED Requirements

### Requirement: Bounded model requests
The host SHALL estimate the assembled input and reserve output capacity before dispatch, including the first request, contributors, corrections and handoffs.

#### Scenario: Oversized required input
- **WHEN** required instructions or the exact revision cannot fit after reduction
- **THEN** the provider is not called with a silently shortened revision

#### Scenario: Long tool loop
- **WHEN** old observations are reduced
- **THEN** tool call and result ids, recent evidence, errors, instructions and external access restrictions survive

### Requirement: Repeated task inspections
The host SHALL detect consecutive successful identical task inspection turns within one speaker and request a conclusion when a loop persists.

#### Scenario: Changed evidence
- **WHEN** the model changes the task range or receives different bytes
- **THEN** it may continue inspection without the old repetition count

#### Scenario: Effects
- **WHEN** a shell call, edit or publication appears twice
- **THEN** the task read optimization cannot suppress or replay that action

### Requirement: Scoped task handoffs
The host SHALL derive bounded, untrusted working notes from the assigned task without replacing the owner's goal, approved brief, review state or delivery facts.

#### Scenario: Permanent pass
- **WHEN** a later pass or another role starts
- **THEN** it receives relevant prior evidence and remaining actions without inheriting another participant's private transcript

#### Scenario: Ranking experiment
- **WHEN** candidate ranking is evaluated
- **THEN** an offline comparison reports evidence selection quality without enabling a model to alter access or review decisions

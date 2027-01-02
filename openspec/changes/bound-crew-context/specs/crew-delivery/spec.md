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

### Requirement: Local selection of optional evidence
A host with the pinned local runtime SHALL use a shared, offline worker only for bounded, tied excerpts from the current standing task or an explicitly named task. It SHALL accept at most one exchange of original passages per record. It SHALL preserve pinned information and leave authority, revision, review, original records and receipts under host control.

#### Scenario: Agreement on a tie
- **WHEN** vector similarity crosses from negative to positive and pair ranking and a two-option decision in both orders agree
- **THEN** the host may exchange an eligible incumbent for a tied alternative after validating both indices and the protection rules

#### Scenario: Ineligible evidence
- **WHEN** the text is short, a tie is absent or exceeds 64 candidates, or a standing tie contains a protected topic, action, evidence marker or explicit correction
- **THEN** deterministic ranking remains in effect

#### Scenario: Named record
- **WHEN** a prompt explicitly references another task with a long result
- **THEN** preserve the initial 564 characters, restrict selection to the remaining preview budget and keep the full original accessible through the scoped task reader

#### Scenario: Unavailable or cancelled worker
- **WHEN** a pack is absent, corrupt or incompatible, a decision is ambiguous, an answer is invalid, a pass is stopped or a worker times out
- **THEN** retain the original deterministic behavior or stop the pass as requested, and prevent any pending decision from affecting another task

### Requirement: Bounded public handoffs
The local harness SHALL support a hybrid of structured public reports and a learned signal between local components. The receiver SHALL only consume a bounded four-byte signal for line classification. External providers SHALL receive readable excerpts with the original attribution and trust boundary. The learned channel SHALL have no authority to change task state, grant access or authorize publication.

#### Scenario: Long peer report
- **WHEN** public findings compete for the existing character allowance
- **THEN** the host may condense simple presentation markup and omit eligible interior progress narration, retain visible substantive wording and recover complete lines without increasing the allowance or serialized note size

#### Scenario: Conflicting or protected content
- **WHEN** a question, transfer instruction, provider failure or verification failure crosses a speaker boundary
- **THEN** the existing delivery path applies without learned projection and no predicted label is asserted as a fact

#### Scenario: Communication evidence
- **WHEN** the hybrid is evaluated for rollout
- **THEN** compare identical inputs with the original cutoff, structured rules, learned selection, the combination and disrupted signals, and report downstream performance separately from data volume

#### Scenario: Permanent task
- **WHEN** the host projects a short previous result for another pass
- **THEN** full journal text, paged reads, task identity, delivery receipts and owner instructions remain unchanged

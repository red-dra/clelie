# Island contracts

## Purpose

Define the observable behavior preserved when the crew changes a section of Aether Isles.

## Requirements

### Requirement: Circuit progression

The circuit SHALL follow Port Helix, Zenith, Prism and Verdant in order, restart the chain at one on a wrong site, and increment completed cycles only on four consecutive activations.

#### Scenario: Complete a chain
- **WHEN** a player activates Verdant after Port Helix, Zenith and Prism
- **THEN** the chain returns to zero, a cycle is recorded up to the save limit and each site receives one bonus energy up to nine

#### Scenario: Spend energy
- **WHEN** a player spends energy
- **THEN** the first highest positive balance loses exactly one, or an empty circuit remains unchanged and returns false

### Requirement: Read-only guidance

Site guidance SHALL display the selected island without mutating saved progress.

#### Scenario: Inspect an island
- **WHEN** a player opens any online site's details
- **THEN** its name is visible and the circuit snapshot is unchanged

### Requirement: Navigable scene

The scene SHALL retain four sites, finite transforms and movement in the open plaza.

#### Scenario: Cross a blocked segment
- **WHEN** a movement attempt encounters an obstacle at an intermediate sample
- **THEN** the rejected attempt leaves the original position intact

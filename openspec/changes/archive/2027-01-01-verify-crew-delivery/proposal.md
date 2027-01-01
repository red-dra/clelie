## Why

An editable plan, passing smoke test or model approval alone cannot tell a maintainer which properties were checked on the published code. Manual submissions can currently skip execution checks.

## What Changes

- Derive a bounded OpenSpec change from each game edit plan before generating code.
- Check Lean proofs and exercise the concrete implementations against their predictions.
- Return failing cases for revision, bind review and evidence to the exact candidate, and display the coverage in Studio and PRs.

## Capabilities

### New Capabilities
- `crew-delivery`: checked publication of local game proposals.

## Impact

Owner Studio, automatic task passes, manual diffs, project checks and setup. Chat and report-only work keep their existing permissions. No extra provider calls beyond the current budget, automatic merges or deployment.

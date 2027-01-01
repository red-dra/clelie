## Context
Malformed provider output fails before the ordinary response checker can request a correction.

## Decisions
Use a typed format error. Match only the first malformed world turn. The existing repair flag removes tools and bounds retries. Discard the bad response entirely.

## Risks / Trade-offs
One additional provider call can cost tokens. Test that an unrecoverable error terminates, login failures are left alone and no tool runs. No new formal claim is made about an external provider.

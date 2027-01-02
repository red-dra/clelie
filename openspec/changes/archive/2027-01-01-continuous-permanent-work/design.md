## Context
Elapsed time is unrelated to task priority. The board already orders work by mode, last pass and task id.

## Decisions
Always allow standing tasks in the active worker. Yield to controls between passes. Wait only when nothing is eligible. Ignore saved browser cooldowns and preserve the existing save format. A continuous run waiting for a permanent brief must be able to resume after owner approval.

## Risks / Trade-offs
Continuous runs can consume quota faster. Explicit finite budgets and Stop remain binding. The Lean selector covers priority and rotation. Integration tests must exercise actual dispatch timing, cancellation and prior results. Owners still judge results and changes.

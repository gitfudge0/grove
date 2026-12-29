---
name: grove-ui
description: Implement and review Grove native and web UI for parity, including navigation, forms, menus, settings, transcript/composer, task docks, plan artifacts, and HTML reports, against the shared design contract and affected interaction states.
---

# Grove UI

Before implementing, mocking, delegating or reviewing Grove UI, read the
[product index](../../../product/README.md) and
[design contract](../../../product/design.md). The contract owns UI invariants;
current native owners supply exact geometry, colors and component behavior.
Explicit user direction takes precedence over default guidance.

Apply the [native and web parity checks](../../../product/ui-acceptance.md#native-and-web-parity)
before changing or reviewing either client and again at delivery. Include changes
to shared state, access or commands that affect what users see or can do.
The production browser client lives in `web/`. HTML mocks and component
references cannot establish browser client behavior.

## Establish the target and scope

Record these in existing task state, proportionate to the change; settled choices
need no reconfirmation, separate document or approval:

- Exact screen/component and owning render path. For screenshot-driven work,
  identify surrounding labels and distinguish similar headers, panels or controls
  using source and available captures before editing. Ask only if material
  ambiguity remains after inspection.
- Selected reference/variant, placement, required content and exclusions.
- Existing controls, options and interactions to preserve, and requested changes.
  A visual redesign does not authorize replacing the underlying picker or flow.
- Observable acceptance outcomes and the evidence needed to establish them.
- Selected delivery endpoint and any no-install, stop or other user constraint.

Research may reveal additional capabilities; it does not expand an approved
interface. Keep findings separate from authorized display content. Reconcile new
user direction with completed and pending work, update this task state, and
propagate it to any workers before dependent work continues.

For approved designs, use the [approved design handoff](../../../product/ui-mocks.md#approved-design-handoff)
before implementing or delegating. Every Grove delivery workflow uses the
[native comparison](../../../product/ui-acceptance.md#verify-an-approved-design-in-the-app)
early in implementation and again before reporting visual acceptance.

## Load the relevant procedure

Read only the guides needed for the task. Implementation and review require the
acceptance guide as well as the relevant implementation/reference procedure.

| Work | Required guide |
|---|---|
| Native controls, layout, typography, interaction states or motion | [Native implementation](../../../product/ui-implementation.md) |
| Exploratory mock creation/revision or implementation of a selected HTML reference | [Mocks and references](../../../product/ui-mocks.md); measured-reference work also uses its linked reference workflow |
| Native implementation, review, verification or completion claims | [UI acceptance](../../../product/ui-acceptance.md), including the relevant surface checks and Codex/Claude evidence boundaries |
| Splitting Rust UI modules or relocating their tests | [Organize code by responsibility](../../../product/development.md#organize-code-by-responsibility) |

For GPUI mechanics, use the pinned-source procedure in
[development guidance](../../../product/development.md). Delivery follows
[AGENTS.md](../../../AGENTS.md) and the task's explicit endpoint and constraints.
Documentation/skill-only changes need neither build nor installation.

Update the design contract only when an approved change alters an invariant.
Update the owning procedure when its workflow or checks change; correcting a
conformance violation does not require a new rule or exemption. Keep Claude's
discovery entry forwarding here rather than duplicating procedures.

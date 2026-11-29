---
status: accepted
---
# A design holds one or more options, and each option is one run

ADR 0015 (stages are pure functions) decision 8 said: one design per run. A run makes one design
line and one set of results. Options are made by running OWD several times, and the document does
not hold several design lines for a later stage to choose between.

An engineer compares options: river-following against rolling circle, two vessels, a lattice
against the window optimiser. Under decision 8 each option is a separate file, with its project data
copied, and nothing compares them. Spec 0028 ([design options](../specs/0028-design-options.md)),
agreed after ADR 0015, puts the options in one design and compares them in the app. Spec 0033
([the format 0.6 plan](../specs/0033-format-0-6-plan.md), section 8, conflict 1) found that this
conflicts with decision 8. The maintainer accepted a new ADR in design round 5 (spec 0033,
section 9, answer 2).

## Decision

**A design holds one or more options. Each option is one run. No stage reads another option.**

- The design holds the shared project data once (step 1: the river, the DEM, the water level and the
  other project data).
- An option is one full chain of steps 2 to 6, with its own run inputs and its own stage results. It
  is one run as spec 0017 ([stage contracts](../specs/0017-stage-contracts.md)) defines a run: one
  design line and one set of results.
- To run an option, OWD joins the shared data and that option's data into one run view. Every stage
  reads its typed inputs from that view, as ADR 0015 says. No stage sees two options.
- No stage chooses between options. A comparison of options reads each option's stored outputs. It
  is a view (the Options tab, the report's table, `owd measures --json`), not a stage.

This supersedes decision 8 of ADR 0015. ADR 0015's other eight decisions still hold.

## Consequences

- The stages, their contracts, their tests and their dependency hashes do not change. Each option's
  stages give the same numbers as the same run in a one-option design (spec 0028, check 9).
- The document format moves to 0.6 (spec 0033): shared inputs, a list of options, the active option
  and the preferred option.
- Staleness is per option, with no new rule. A change to the shared data makes every option stale. A
  change inside an option makes only that option stale.
- The comparison of options moves into the app and the report, but stays out of the stages.
- The glossary defines option, active option, preferred option and run to match.

## Considered options

- **Keep decision 8: one option per file.** Rejected: the project data is copied into each file, and
  nothing compares the options.
- **Let a later stage choose between options.** Rejected: that stage would read several runs, and
  so lose what decision 8 protected, a stage that sees one design.

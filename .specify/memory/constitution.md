# ldgr Constitution

This constitution adopts the repository's agent instructions instead of
restating them, so the project has one source of principles. Agents load
`AGENTS.md` in every session; Spec Kit phases read this file and follow it
there.

## Core Principles

### I. AGENTS.md governs

`AGENTS.md` is authoritative. The sections listed under "Principle sections"
below are this project's non-negotiable principles. Read `AGENTS.md` in full
before any Spec Kit phase. Where a Spec Kit template or command conflicts with
it, `AGENTS.md` wins; note the conflict in the artifact.

### II. Product truth and scope

`PRODUCT.md` describes product truth: who ldgr is for, its purpose,
positioning, brand commitments and product principles.
`docs/release-alpha.md` is the scope source of truth for the iPhone + Mac
alpha: journeys J1–J12, requirements R-01…R-18 (functional) and N-01…N-13
(non-functional), stages M1 and M2, and the release gate. Every spec cites
the requirement IDs it serves, or states why none apply (for example a
security fix in dormant code). Where `PRODUCT.md`, `docs/roadmap.md` or
`docs/ldgr-architecture.md` describe more than the alpha, `release-alpha.md`
wins on scope; anything under its "Explicitly not in the alpha" needs a scope
change the maintainer approves first. ADRs in `docs/adr/` record why; vault
format, key custody and sync protocol work follows ADR-013, which needs the
maintainer's approval before that code.

### III. Maintainer approval gates

Each phase (specify, plan, tasks, implement) needs the maintainer's explicit
approval before the next begins. Agents never record an approval the
maintainer didn't give, and a recommendation is not a decision. Accepting a
plan doesn't authorize implementation unless the maintainer says so.

### IV. Evidence over claims

A requirement is met only when a named check demonstrates it. Record the
exact command or procedure and its result; mark anything that needs hardware,
credentials, or maintainer access as blocked rather than passed.

### V. Git and tracker boundaries

Follow the Git policy in `AGENTS.md`. Unless it says otherwise, agents leave
every change uncommitted for maintainer review and don't create or change
branches, commits, pull requests, issues, or milestones without explicit
authorization.

### VI. Specs are not releases

Implementing a spec adds `Unreleased` changelog entries; it doesn't bump a
version, tag, or publish. The maintainer cuts releases, following the release
policy in `AGENTS.md`.

## Principle sections

- Project Overview
- Current Scope — iPhone + Mac Alpha
- Key Design Constraints
- Key Hierarchy (Crypto)
- hledger Compatibility
- Sync & Conflicts
- Conventions
- Apple build invariants
- ADRs
- Spec-Driven Workflow
- Specs and releases
- Git Policy
- CI / Infrastructure Dependency

## Governance

Amend principles in `AGENTS.md` through the normal review process, not here.
Change this file only when the list of principle sections or the product
truth documents change, and bump its version: MINOR when a section is added
or removed, PATCH for wording.

**Version**: 1.0.0 | **Ratified**: Pending maintainer acceptance | **Last Amended**: 2026-12-13

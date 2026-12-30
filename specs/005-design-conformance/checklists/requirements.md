# Specification Quality Checklist: Design conformance for the vault, Settings, Accounts and Export screens

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-30
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous
- [x] Success criteria are measurable
- [x] Success criteria are technology-agnostic (no implementation details)
- [x] All acceptance scenarios are defined
- [x] Edge cases are identified
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

## Feature Readiness

- [x] All functional requirements have clear acceptance criteria
- [x] User scenarios cover primary flows
- [x] Feature meets measurable outcomes defined in Success Criteria
- [x] No implementation details leak into specification

## Notes

- Design tokens and named rules (ink, ember text, Accent Fill, the One Board Rule) are product
  design vocabulary from DESIGN.md, not implementation detail. Source file names appear only in
  the mandatory "Current behavior and evidence" table.
- Choices are recorded as decisions, not as [NEEDS CLARIFICATION] markers. D1–D13 are decided
  (2026-12-30); D8–D13 came from the Mac mockups.
- On iPhone, the recovery unlock and setup-filled states have no screenshot: the vault-setup
  capture failed at the password field on a fresh simulator, so those mockups were built from
  source. The Mac has screenshots for every in-scope screen.

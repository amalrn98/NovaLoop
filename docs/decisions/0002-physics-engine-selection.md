# 0002: Physics engine selection

Status: **Open**. No engine is selected.

## Problem

The architecture places the physics engine behind an adapter. The first prototype needs one simulation path that can be validated against the analytical mass-spring-damper solution. The roadmap lists a comparison of candidate engines as a Phase 0 task.

## Consideration specific to this prototype

A one-dimensional mass-spring-damper can be integrated with a standard ODE solver, without a general rigid-body engine. A rigid-body engine is closer to NovaLoop's longer-term direction (3D scenes, contacts, multiple bodies) but adds setup and its own numerical settings that affect the validation result.

So there are two separate questions:

1. What is the baseline simulation path for Phase 1 validation?
2. Which engine will the adapter target for later phases?

They may have different answers. If a simple ODE integrator is the Phase 1 baseline, the adapter interface should still be shaped so that a rigid-body engine can replace it without changing the other components.

## Candidate paths

To be filled in with verified information:

- A direct ODE integration of the equation of motion (reference baseline)
- Candidate rigid-body or multibody engines (names, licenses, bindings, and maintenance status to be checked)

## Criteria

- Can express a spring and damper, or an equivalent, with correct units
- Deterministic and reproducible runs, with controllable step size and solver settings
- Exposes solver diagnostics and failure status
- Bindings available for the language chosen in 0001
- License compatible with Apache 2.0 distribution
- Active maintenance and documentation
- Effort to build and run in the development environment

## Evidence needed before deciding

- Verified facts for each candidate against the criteria above, with sources
- A small spike per shortlisted option: run the baseline case and compare with the analytical solution

## Outcome

Not yet decided.

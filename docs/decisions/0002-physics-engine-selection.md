# 0002: Physics engine selection

Status: **Proposed**. No engine is selected. Research findings and a proposed next step are below; the choice is the project owner's.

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

## Research findings (2026-12-03)

Only facts found in the cited pages are listed as verified. Everything else is marked unverified and should be checked before it counts for the decision.

### Rapier (Rust-native)

Verified:
- 2D and 3D physics engines written in Rust, released under the Apache 2.0 license (https://rapier.rs/docs/).
- Locally deterministic by default. Optional cross-platform determinism through the `enhanced-determinism` feature, which cannot be combined with the `simd8` feature. Quantities supplied by the user must themselves be computed deterministically (https://rapier.rs/docs/user_guides/rust/determinism/).

Unverified: floating-point precision options, how a linear spring and damper are best expressed (for example joint motors), solver diagnostics available for failure reporting, release cadence and maintenance health.

### MuJoCo through Rust bindings

Verified:
- The `mujoco-rs` project provides bindings and higher-level wrappers, and its documentation states the wrapper license as MIT OR Apache-2.0 (https://mujoco-rs.readthedocs.io/). Another binding crate, `rusty_mujoco`, advertises Apache license terms (https://lib.rs/crates/rusty_mujoco). Neither is an official binding as far as the fetched pages show.

Unverified: the license and distribution terms of the MuJoCo C library itself, how it is linked or vendored, platform support, determinism guarantees, precision, and binding maintenance health.

### Direct ODE integration (no engine)

Verified:
- The `ode_solvers` crate provides Runge-Kutta methods, including Dormand-Prince 5(4) and 8(5,3) with dense output (https://docs.rs/ode_solvers/).

Note: NovaLoop already has a fixed-step RK4 baseline validated against the analytical solution. A new dependency is not needed for Phase 1.

### Not researched

Other rigid-body engines reachable from Rust (for example through C or C++ bindings) and any 3D framework were not looked at. The 3D scene and rendering framework is a separate open decision.

## Proposed next step

Rapier and MuJoCo are the two candidates worth testing. Neither choice is made here.

1. The owner picks a shortlist, or confirms these two.
2. On throwaway branches that are not merged, build a minimal adapter for each that runs the baseline mass-spring-damper case and compare the results with the analytical reference using the existing validation (`novaloop-core::record::Validation`).
3. Record the verified findings against the criteria above: precision, determinism, diagnostics, how the spring and damper are represented, license terms of every dependency, build effort.
4. The owner accepts one engine, or decides the baseline integrator is enough for now and postpones the choice.

Adding an engine as a dependency of the main branch needs the owner's agreement (see `docs/working-agreement.md`).

## Sources

- https://rapier.rs/docs/
- https://rapier.rs/docs/user_guides/rust/determinism/
- https://mujoco-rs.readthedocs.io/
- https://lib.rs/crates/rusty_mujoco
- https://docs.rs/ode_solvers/

## Outcome

Not yet decided.

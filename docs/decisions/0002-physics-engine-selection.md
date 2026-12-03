# 0002: Physics engine selection

Status: **Accepted**. MuJoCo, behind the physics adapter interface. Rapier is the recorded fallback.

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

## Spike results (2026-12-03)

Throwaway adapters were built on unmerged branches `spike/rapier` and `spike/mujoco`. Each runs the baseline case (m=1 kg, k=100 N/m, c=2 N s/m, x0=0.1 m, v0=0, 2 s) and is compared with the analytical solution using the same `compare_to_reference` and `normalize` code as the RK4 baseline. Raw output is in `crates/spike-*/RESULTS.txt` on those branches. The spike did not write full `ExperimentRecord`s. Release builds, one machine, one problem.

Acceptance tolerances: max displacement error 1e-4 m (1e-3 of |x0|); damping observations 1e-3 relative.

| Engine and setting | dt | Max displacement error (m) | Log decrement error | Meets tolerances |
|---|---|---|---|---|
| RK4 baseline (no engine) | 1e-2 | 3.1e-7 | 1.0e-5 | yes |
| MuJoCo, RK4 integrator | 1e-2 | 3.1e-7 | 1.0e-5 | yes |
| MuJoCo, Euler / implicit / implicitfast | 1e-2 | 3.8e-3 | 7.4e-3 | no |
| MuJoCo, Euler / implicit / implicitfast | 1e-3 | 3.7e-4 | 5.3e-4 | no (displacement) |
| MuJoCo, Euler / implicit / implicitfast | 1e-4 | 3.7e-5 | 5.1e-5 | yes |
| Rapier, 4 solver iterations | 1e-3 | 4.6e-4 | 1.3e-2 | no |
| Rapier, 16 solver iterations | 1e-3 | 1.2e-4 | 3.1e-3 | no |
| Rapier, 4 solver iterations | 1e-4 | 4.6e-5 | 1.3e-3 | no (log decrement) |
| Rapier, 16 solver iterations | 1e-4 | 1.2e-5 | 3.1e-4 | yes |

Other measurements:
- **Speed**, 20,000 steps at dt=1e-4: Rapier (16 iterations) 302 ms, MuJoCo RK4 56 ms, RK4 baseline 1 ms. This is one tiny system, so it mostly measures per-step overhead.
- **Determinism**: repeat runs were bitwise identical on this machine for both engines. Cross-platform behaviour was not tested.
- **Mass dependence (Rapier)**: the default acceleration-based motor model scales stiffness and damping by mass, so a 2 kg case with the same k and c gave a 8e-2 m error. The force-based model gave 1.2e-5 m. An adapter must set the force-based model explicitly.
- **Rapier numerical damping**: the solver is implicit, which adds damping. Its documentation says so, and the log-decrement errors above (1e-4 to 1e-2) agree with it. The error is first order in dt and falls roughly four times when iterations go from 4 to 16. This matters for any quantity that depends on the damping ratio.
- **MuJoCo RK4**: matches the baseline to every printed digit, as expected because it is the same method. It shows the adapter and model are set up correctly. It is not an independent check of MuJoCo itself. The other MuJoCo integrators are first order in dt here.

### Build and licensing findings

- Rapier: `rapier3d-f64` 0.36.1 is available from crates.io and builds with no extra setup. It is a pure Rust dependency. License: Apache-2.0 (from the project documentation cited above).
- MuJoCo: the C library 3.17.0 release tarball contains an Apache License 2.0 `LICENSE` file (checked in the downloaded archive). The `mujoco-rs` 7.2.0 binding requires Rust 1.95 or newer and links the C library dynamically. Its optional build-time download failed in this environment with a TLS error behind the session proxy, so the library was downloaded manually and `MUJOCO_DYNAMIC_LINK_DIR` was set. This adds a setup step for contributors and CI, and the shared library must be present at run time.

### Not tested

3D contact, collisions, friction, and larger articulated systems (the likely deciding factors for the longer term); cross-platform determinism; solver diagnostics available for failure reporting; behaviour on stiff or unstable parameter sets; Rapier's `enhanced-determinism` feature; a GPU path.

## Options summary

| | Rapier | MuJoCo (via `mujoco-rs`) |
|---|---|---|
| Accuracy on this problem | Needs dt=1e-4 and 16 iterations to meet tolerances | Meets tolerances at dt=1e-4 with default integrators, and with RK4 at 1e-2 |
| Speed on this problem | About 5 times slower per step than MuJoCo | Faster |
| Dependency | Pure Rust crate | C library plus Rust binding, extra setup |
| License | Apache-2.0 | Apache-2.0 (library and, per its documentation, the binding is MIT OR Apache-2.0) |
| Main risk | Numerical damping from the implicit solver | C dependency in CI and for contributors; binding maintenance not assessed |

## Recommendation (made before the decision)

On this one problem, MuJoCo fits better: it is more accurate at a given step, about five times faster per step, and its Apache-licensed library is verified. That also matches the owner's stated aim of keeping compute and resources low (decision 0001). The cost is a C library to ship and set up in CI, which the all-Rust Rapier option avoids. Rapier is the stronger choice if keeping the build pure Rust matters more than accuracy on damped dynamics.

Neither spike tested 3D contact, which is likely to matter more later. A reasonable path is to adopt one engine behind the physics adapter interface, keep the RK4 baseline as the reference, and revisit the choice when the first contact-based problem is specified.

## Sources

- https://rapier.rs/docs/
- https://rapier.rs/docs/user_guides/rust/determinism/
- https://mujoco-rs.readthedocs.io/
- https://lib.rs/crates/rusty_mujoco
- https://docs.rs/ode_solvers/
- https://github.com/google-deepmind/mujoco/releases/tag/3.17.0 (release archive, LICENSE inspected)
- https://crates.io/crates/mujoco-rs and https://crates.io/crates/rapier3d-f64 (versions used in the spikes)

## Outcome

**Decision:** MuJoCo is the physics engine for the first prototype, used through the `mujoco-rs` binding behind the physics adapter. Selected by the project owner on 2026-12-03, after reviewing the spike results.

**Rationale (stated by the owner):** The owner prefers to carry a C dependency over working with the small steps, many solver iterations and numerical damping that Rapier needed for the same accuracy. This is consistent with the project aim of low compute and resource use (decision 0001) and with the spike measurements: MuJoCo was more accurate per step and about five times faster per step on this problem.

**Consequences and trade-offs:**
- The MuJoCo C library (3.17.0, Apache-2.0) is a build and run dependency of `crates/novaloop-mujoco`. `scripts/setup-mujoco.sh` downloads it and checks its SHA-256. CI uses the same script.
- The workspace default members are the core crate only, so `cargo test` needs no C library. `cargo test --workspace` includes the adapter.
- Only the RK4 integrator met the acceptance tolerances at dt = 1e-3, so it is the adapter default. The other integrators are first order in dt on this problem.
- The adapter reports MuJoCo warnings and non-finite states as failed runs.
- Rapier remains a fallback. The spike is on branch `spike/rapier`. Its numerical damping and mass-dependent default motor model are recorded above.
- Linux x86_64 is the only platform covered by the setup script and CI.

**Not decided by this record:** the 3D scene and rendering framework, the compact-LLM runtime, behaviour for contact-rich or multi-body problems (not yet tested), cross-platform determinism.

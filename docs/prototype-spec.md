# Prototype Specification: Mass-Spring-Damper

Status: **Accepted** by the owner on 2026-12-03 (reviewed by the owner before this date; recorded when the owner confirmed it in chat).

## 1. Purpose

This is the first bounded problem for NovaLoop. It exists to demonstrate one complete, reproducible, checkable loop (see the README and `docs/roadmap.md`, Phases 0 to 2). It is not meant to show general physical intelligence.

The problem was chosen because it has a closed-form analytical solution. That lets Phase 1 validate the simulation path against an exact reference before any LLM is involved.

## 2. Physical system

A single mass `m` attached to a fixed support by a linear spring (stiffness `k`) and a linear viscous damper (coefficient `c`), moving along one axis. No external force in the baseline case.

Equation of motion:

```
m * x'' + c * x' + k * x = 0
```

Variables and units:

| Symbol | Meaning | Unit |
|---|---|---|
| `m` | mass | kg |
| `k` | spring stiffness | N/m |
| `c` | damping coefficient | N s/m |
| `x(t)` | displacement from equilibrium | m |
| `v(t)` | velocity, `x'(t)` | m/s |
| `x0`, `v0` | initial displacement and velocity | m, m/s |

Conventions: positive `x` is in the direction of spring extension. Equilibrium is `x = 0`. Time starts at `t = 0`.

Assumptions: linear spring, linear viscous damping, point mass, rigid support, no friction beyond the damper, no gravity along the axis of motion.

## 3. Analytical reference

Derived quantities:

```
wn   = sqrt(k / m)            natural frequency (rad/s)
zeta = c / (2 * sqrt(k * m))  damping ratio (dimensionless)
wd   = wn * sqrt(1 - zeta^2)  damped frequency (rad/s), for zeta < 1
```

Underdamped solution (`0 <= zeta < 1`):

```
x(t) = exp(-zeta * wn * t) * ( x0 * cos(wd * t) + ((v0 + zeta * wn * x0) / wd) * sin(wd * t) )
```

The critically damped (`zeta = 1`) and overdamped (`zeta > 1`) regimes have their own closed forms. They should be added to the reference implementation so the validation covers all three regimes.

## 4. Baseline test case (proposed)

| Parameter | Value |
|---|---|
| `m` | 1.0 kg |
| `k` | 100 N/m |
| `c` | 2.0 N s/m |
| `x0` | 0.1 m |
| `v0` | 0.0 m/s |

This gives `wn = 10 rad/s` and `zeta = 0.1` (underdamped). Additional cases should cover `zeta = 1`, `zeta > 1`, and `zeta = 0` (undamped).

## 5. Measurable outputs

- Displacement and velocity time series
- Peak displacement and its time (the largest |x|; for the baseline case this is the start)
- Peak interval (time between the first two peaks on the side of x0) and logarithmic decrement, damped case only; not defined for the undamped case
- Settling time (definition of tolerance band to be agreed, for example 2 percent of `x0`)
- Total mechanical energy over time, and energy lost to the damper
- Solver diagnostics: step size, step count, convergence or failure status

## 6. Acceptance criteria

### Phase 1 (no LLM)

Thresholds below were adopted on 2026-12-03 under the working agreement (`docs/working-agreement.md`). The MuJoCo adapter meets them with its RK4 integrator at dt = 1e-3.

1. A deterministic baseline run reproduces identical output from identical configuration.
2. Displacement error against the analytical solution satisfies max |x_sim - x_ref| <= 1e-3 * |x0| over the run, for the baseline case and the other damping regimes.
3. For underdamped systems with damping, the measured logarithmic decrement and peak interval match the analytical values with relative error <= 1e-3 (adopted 2026-12-03 under the working agreement). The damping ratio and damped frequency follow from these two quantities.
4. Energy behavior is consistent with the damping regime (monotone non-increasing for `c > 0`).
5. Units are recorded for every quantity, and dimensionally inconsistent inputs are rejected.
6. A failed or non-converged run is reported as a failure and not as a result.

### Phase 2 (with LLM)

Bounded task (implemented in `novaloop-core::orchestrator`): given `m` and `k`, the LLM proposes a value of `c` to meet a stated settling-time target, receives validated simulation feedback, and revises. Only damping may change, within 0 to 200 N s/m; at most 50 requests per run (default task: 10). Reference task in the tests: m = 1 kg, k = 100 N/m, target 1.4 s within 5 percent.

Note: with the 2 percent band, settling time is a step function of `c`, not a smooth one. It jumps when a peak of the oscillation crosses the band (for this system between c = 4.75 and 5.0 it falls from 1.66 s to 1.41 s). A target can therefore fall in a gap that no value of `c` reaches. The task fails in that case and the record says so. Success means the final proposal meets the target within tolerance, every iteration is recorded, and the LLM's stated prediction is stored separately from the simulation result.

## 7. Out of scope

- Nonlinear springs or dampers, multiple masses, 3D motion
- Any real-world measurement or equipment control
- Claims about physical accuracy beyond the stated model

## 8. Open items

- Settling time is taken as the first time after which |x| stays within 2 percent of |x0| (adopted; confirm if a different band is wanted)
- ~~Choose the first simulation path~~ Done: MuJoCo adapter, RK4 baseline as reference (see `docs/decisions/0002-physics-engine-selection.md`)
- ~~Choose the implementation language~~ Done: Rust (see `docs/decisions/0001-implementation-language.md`)

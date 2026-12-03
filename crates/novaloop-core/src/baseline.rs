//! Deterministic baseline simulation of the mass-spring-damper by fixed-step
//! RK4 integration. This is the Phase 1 baseline path: it uses no physics
//! engine, and exists so that later engine adapters have a trusted comparison.
//!
//! State is `(x, v)` with `x' = v` and `v' = -(c * v + k * x) / m`.
//! Time samples are computed as `i * dt`, not accumulated, so they do not
//! drift. Runs are deterministic for identical inputs on the same platform.

use crate::reference::{MassSpringDamper, ParamError};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Upper bound on integration steps, as a resource limit.
pub const MAX_STEPS: usize = 10_000_000;

/// Maximum allowed displacement error relative to |x0|, from the acceptance
/// criteria in `docs/prototype-spec.md`.
pub const SPEC_DISPLACEMENT_TOLERANCE_REL: f64 = 1e-3;

/// Maximum allowed relative error of the measured logarithmic decrement and
/// peak interval, from the acceptance criteria in `docs/prototype-spec.md`.
pub const SPEC_DAMPING_TOLERANCE_REL: f64 = 1e-3;

/// Integration settings. These are recorded with every trajectory.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SimConfig {
    pub dt_s: f64,
    pub t_end_s: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub t_s: f64,
    pub x_m: f64,
    pub v_m_per_s: f64,
}

/// Solver diagnostics reported alongside the samples.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Diagnostics {
    pub steps: usize,
    pub max_abs_x_m: f64,
    pub max_abs_v_m_per_s: f64,
}

/// A completed run with the inputs that produced it.
#[derive(Debug, Clone, PartialEq)]
pub struct Trajectory {
    pub system: MassSpringDamper,
    pub config: SimConfig,
    pub samples: Vec<Sample>,
    pub diagnostics: Diagnostics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimError {
    Param(ParamError),
    InvalidConfig(&'static str),
    /// The state became non-finite at this step. The run is reported as a failure.
    NonFiniteState {
        step: usize,
    },
}

impl fmt::Display for SimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SimError::Param(e) => write!(f, "invalid parameters: {e}"),
            SimError::InvalidConfig(msg) => write!(f, "invalid config: {msg}"),
            SimError::NonFiniteState { step } => {
                write!(f, "state became non-finite at step {step}")
            }
        }
    }
}

impl std::error::Error for SimError {}

impl From<ParamError> for SimError {
    fn from(e: ParamError) -> Self {
        SimError::Param(e)
    }
}

impl SimConfig {
    /// Number of steps, or an error if the config is unusable. `t_end_s` must
    /// be a whole number of steps (within 1e-9 relative).
    pub fn steps(&self) -> Result<usize, SimError> {
        if !self.dt_s.is_finite() || self.dt_s <= 0.0 {
            return Err(SimError::InvalidConfig("dt_s must be finite and > 0"));
        }
        if !self.t_end_s.is_finite() || self.t_end_s <= 0.0 {
            return Err(SimError::InvalidConfig("t_end_s must be finite and > 0"));
        }
        let raw = self.t_end_s / self.dt_s;
        if raw > MAX_STEPS as f64 {
            return Err(SimError::InvalidConfig("step count exceeds MAX_STEPS"));
        }
        let n = raw.round();
        if (n - raw).abs() > 1e-9 * raw.max(1.0) {
            return Err(SimError::InvalidConfig(
                "t_end_s must be a whole number of dt_s steps",
            ));
        }
        Ok(n as usize)
    }
}

fn deriv(p: &MassSpringDamper, x: f64, v: f64) -> (f64, f64) {
    (
        v,
        -(p.damping_n_s_per_m * v + p.stiffness_n_per_m * x) / p.mass_kg,
    )
}

/// Run the RK4 baseline. Includes the initial state as sample 0.
pub fn run(system: &MassSpringDamper, config: &SimConfig) -> Result<Trajectory, SimError> {
    system.validate()?;
    let n = config.steps()?;
    let dt = config.dt_s;

    let mut samples = Vec::with_capacity(n + 1);
    let (mut x, mut v) = (system.x0_m, system.v0_m_per_s);
    samples.push(Sample {
        t_s: 0.0,
        x_m: x,
        v_m_per_s: v,
    });
    let (mut max_x, mut max_v) = (x.abs(), v.abs());

    for i in 1..=n {
        let (k1x, k1v) = deriv(system, x, v);
        let (k2x, k2v) = deriv(system, x + 0.5 * dt * k1x, v + 0.5 * dt * k1v);
        let (k3x, k3v) = deriv(system, x + 0.5 * dt * k2x, v + 0.5 * dt * k2v);
        let (k4x, k4v) = deriv(system, x + dt * k3x, v + dt * k3v);
        x += dt / 6.0 * (k1x + 2.0 * k2x + 2.0 * k3x + k4x);
        v += dt / 6.0 * (k1v + 2.0 * k2v + 2.0 * k3v + k4v);
        if !x.is_finite() || !v.is_finite() {
            return Err(SimError::NonFiniteState { step: i });
        }
        max_x = max_x.max(x.abs());
        max_v = max_v.max(v.abs());
        samples.push(Sample {
            t_s: i as f64 * dt,
            x_m: x,
            v_m_per_s: v,
        });
    }

    Ok(Trajectory {
        system: *system,
        config: *config,
        samples,
        diagnostics: Diagnostics {
            steps: n,
            max_abs_x_m: max_x,
            max_abs_v_m_per_s: max_v,
        },
    })
}

/// Maximum absolute difference to the analytical reference over all samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReferenceError {
    pub max_abs_x_m: f64,
    pub max_abs_v_m_per_s: f64,
}

pub fn compare_to_reference(traj: &Trajectory) -> Result<ReferenceError, ParamError> {
    let (mut ex, mut ev) = (0.0f64, 0.0f64);
    for s in &traj.samples {
        let (xr, vr) = traj.system.state_at(s.t_s)?;
        ex = ex.max((s.x_m - xr).abs());
        ev = ev.max((s.v_m_per_s - vr).abs());
    }
    Ok(ReferenceError {
        max_abs_x_m: ex,
        max_abs_v_m_per_s: ev,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baseline() -> MassSpringDamper {
        MassSpringDamper {
            mass_kg: 1.0,
            stiffness_n_per_m: 100.0,
            damping_n_s_per_m: 2.0,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        }
    }

    fn cfg(dt: f64, t_end: f64) -> SimConfig {
        SimConfig {
            dt_s: dt,
            t_end_s: t_end,
        }
    }

    #[test]
    fn runs_are_deterministic() {
        let a = run(&baseline(), &cfg(1e-3, 2.0)).unwrap();
        let b = run(&baseline(), &cfg(1e-3, 2.0)).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn records_inputs_and_diagnostics() {
        let t = run(&baseline(), &cfg(1e-3, 2.0)).unwrap();
        assert_eq!(t.diagnostics.steps, 2000);
        assert_eq!(t.samples.len(), 2001);
        assert_eq!(t.config, cfg(1e-3, 2.0));
        assert_eq!(t.system, baseline());
        assert_eq!(t.samples[0].x_m, 0.1);
        assert!((t.samples[2000].t_s - 2.0).abs() < 1e-12);
    }

    #[test]
    fn matches_reference_within_spec_tolerance_in_all_regimes() {
        // Spec criterion: max |x_sim - x_ref| <= 1e-3 * |x0|.
        for c in [0.0, 2.0, 20.0, 40.0] {
            let sys = MassSpringDamper {
                damping_n_s_per_m: c,
                v0_m_per_s: 0.3,
                ..baseline()
            };
            let t = run(&sys, &cfg(1e-3, 2.0)).unwrap();
            let e = compare_to_reference(&t).unwrap();
            assert!(
                e.max_abs_x_m <= 1e-3 * sys.x0_m.abs(),
                "c={c} err={}",
                e.max_abs_x_m
            );
        }
    }

    #[test]
    fn error_converges_at_roughly_fourth_order() {
        let err = |dt: f64| {
            let t = run(&baseline(), &cfg(dt, 2.0)).unwrap();
            compare_to_reference(&t).unwrap().max_abs_x_m
        };
        let (e1, e2, e3) = (err(0.01), err(0.005), err(0.0025));
        for ratio in [e1 / e2, e2 / e3] {
            assert!((12.0..=20.0).contains(&ratio), "ratio={ratio}");
        }
    }

    #[test]
    fn energy_is_non_increasing_when_damped() {
        let sys = baseline();
        let t = run(&sys, &cfg(1e-3, 2.0)).unwrap();
        let mut prev = f64::INFINITY;
        for s in &t.samples {
            let e = sys.energy_j(s.x_m, s.v_m_per_s);
            assert!(e <= prev + 1e-12, "t={}", s.t_s);
            prev = e;
        }
    }

    #[test]
    fn rejects_invalid_config_and_params() {
        let sys = baseline();
        assert!(matches!(
            run(&sys, &cfg(0.0, 1.0)),
            Err(SimError::InvalidConfig(_))
        ));
        assert!(matches!(
            run(&sys, &cfg(-1.0, 1.0)),
            Err(SimError::InvalidConfig(_))
        ));
        assert!(matches!(
            run(&sys, &cfg(1e-3, 0.0)),
            Err(SimError::InvalidConfig(_))
        ));
        assert!(matches!(
            run(&sys, &cfg(f64::NAN, 1.0)),
            Err(SimError::InvalidConfig(_))
        ));
        assert!(matches!(
            run(&sys, &cfg(0.3, 1.0)),
            Err(SimError::InvalidConfig(_))
        ));
        assert!(matches!(
            run(&sys, &cfg(1e-9, 1.0)),
            Err(SimError::InvalidConfig(_))
        ));
        let bad = MassSpringDamper {
            mass_kg: 0.0,
            ..sys
        };
        assert!(matches!(
            run(&bad, &cfg(1e-3, 1.0)),
            Err(SimError::Param(_))
        ));
    }

    #[test]
    fn instability_is_reported_as_failure_not_result() {
        // dt far above the RK4 stability limit for wn = 10 rad/s.
        let sys = MassSpringDamper {
            damping_n_s_per_m: 0.0,
            ..baseline()
        };
        let r = run(&sys, &cfg(1.0, 2000.0));
        assert!(matches!(r, Err(SimError::NonFiniteState { .. })), "{r:?}");
    }
}

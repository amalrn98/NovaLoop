//! Analytical solution of the free mass-spring-damper system.
//!
//! Equation of motion: `m * x'' + c * x' + k * x = 0`.
//! Positive `x` is spring extension, equilibrium is `x = 0`, time starts at 0.
//! All quantities are SI: kg, N/m, N s/m, m, m/s, s.
//!
//! This module is the reference that later simulation results are compared
//! against. It validates the implementation for this case only. It says
//! nothing about whether the model matches a physical system.

use std::fmt;

/// Tolerance on `|zeta - 1|` below which the system is treated as critically
/// damped. Exact equality of floats is not a meaningful test.
const CRITICAL_TOLERANCE: f64 = 1e-9;

/// Parameters and initial conditions, with units in the field names.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MassSpringDamper {
    pub mass_kg: f64,
    pub stiffness_n_per_m: f64,
    pub damping_n_s_per_m: f64,
    pub x0_m: f64,
    pub v0_m_per_s: f64,
}

/// Reasons a parameter set is rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamError {
    NotFinite(&'static str),
    MassNotPositive,
    StiffnessNotPositive,
    DampingNegative,
}

impl fmt::Display for ParamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParamError::NotFinite(name) => write!(f, "{name} must be finite"),
            ParamError::MassNotPositive => write!(f, "mass_kg must be > 0"),
            ParamError::StiffnessNotPositive => write!(f, "stiffness_n_per_m must be > 0"),
            ParamError::DampingNegative => write!(f, "damping_n_s_per_m must be >= 0"),
        }
    }
}

impl std::error::Error for ParamError {}

/// Damping regime, derived from the damping ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regime {
    /// `0 <= zeta < 1` (includes the undamped case).
    Underdamped,
    /// `zeta = 1` within `CRITICAL_TOLERANCE`.
    Critical,
    /// `zeta > 1`.
    Overdamped,
}

impl MassSpringDamper {
    /// Check that the parameters describe a valid system.
    pub fn validate(&self) -> Result<(), ParamError> {
        let fields = [
            ("mass_kg", self.mass_kg),
            ("stiffness_n_per_m", self.stiffness_n_per_m),
            ("damping_n_s_per_m", self.damping_n_s_per_m),
            ("x0_m", self.x0_m),
            ("v0_m_per_s", self.v0_m_per_s),
        ];
        for (name, value) in fields {
            if !value.is_finite() {
                return Err(ParamError::NotFinite(name));
            }
        }
        if self.mass_kg <= 0.0 {
            return Err(ParamError::MassNotPositive);
        }
        if self.stiffness_n_per_m <= 0.0 {
            return Err(ParamError::StiffnessNotPositive);
        }
        if self.damping_n_s_per_m < 0.0 {
            return Err(ParamError::DampingNegative);
        }
        Ok(())
    }

    /// Natural frequency in rad/s.
    pub fn natural_frequency_rad_per_s(&self) -> f64 {
        (self.stiffness_n_per_m / self.mass_kg).sqrt()
    }

    /// Damping ratio (dimensionless).
    pub fn damping_ratio(&self) -> f64 {
        self.damping_n_s_per_m / (2.0 * (self.stiffness_n_per_m * self.mass_kg).sqrt())
    }

    /// Damped frequency in rad/s. Returns `None` unless underdamped.
    pub fn damped_frequency_rad_per_s(&self) -> Option<f64> {
        let zeta = self.damping_ratio();
        if self.regime() == Regime::Underdamped {
            Some(self.natural_frequency_rad_per_s() * (1.0 - zeta * zeta).sqrt())
        } else {
            None
        }
    }

    pub fn regime(&self) -> Regime {
        let zeta = self.damping_ratio();
        if (zeta - 1.0).abs() < CRITICAL_TOLERANCE {
            Regime::Critical
        } else if zeta < 1.0 {
            Regime::Underdamped
        } else {
            Regime::Overdamped
        }
    }

    /// Displacement and velocity at time `t_s` (seconds, `t_s >= 0`).
    ///
    /// Validates the parameters first. Returns `(x_m, v_m_per_s)`.
    pub fn state_at(&self, t_s: f64) -> Result<(f64, f64), ParamError> {
        self.validate()?;
        if !t_s.is_finite() {
            return Err(ParamError::NotFinite("t_s"));
        }
        let wn = self.natural_frequency_rad_per_s();
        let zeta = self.damping_ratio();
        let (x0, v0) = (self.x0_m, self.v0_m_per_s);

        let state = match self.regime() {
            Regime::Underdamped => {
                let sigma = zeta * wn;
                let wd = wn * (1.0 - zeta * zeta).sqrt();
                let a = x0;
                let b = (v0 + sigma * x0) / wd;
                let e = (-sigma * t_s).exp();
                let (s, c) = (wd * t_s).sin_cos();
                let x = e * (a * c + b * s);
                let v = e * ((-sigma * a + wd * b) * c + (-sigma * b - wd * a) * s);
                (x, v)
            }
            Regime::Critical => {
                let k1 = v0 + wn * x0;
                let e = (-wn * t_s).exp();
                let x = (x0 + k1 * t_s) * e;
                let v = (k1 - wn * (x0 + k1 * t_s)) * e;
                (x, v)
            }
            Regime::Overdamped => {
                let r = wn * (zeta * zeta - 1.0).sqrt();
                let s1 = -wn * zeta + r;
                let s2 = -wn * zeta - r;
                let c1 = (v0 - s2 * x0) / (s1 - s2);
                let c2 = (s1 * x0 - v0) / (s1 - s2);
                let (e1, e2) = ((s1 * t_s).exp(), (s2 * t_s).exp());
                (c1 * e1 + c2 * e2, c1 * s1 * e1 + c2 * s2 * e2)
            }
        };
        Ok(state)
    }

    /// Total mechanical energy in joules for a given state.
    pub fn energy_j(&self, x_m: f64, v_m_per_s: f64) -> f64 {
        0.5 * self.mass_kg * v_m_per_s * v_m_per_s + 0.5 * self.stiffness_n_per_m * x_m * x_m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Baseline case from docs/prototype-spec.md: wn = 10 rad/s, zeta = 0.1.
    fn baseline() -> MassSpringDamper {
        MassSpringDamper {
            mass_kg: 1.0,
            stiffness_n_per_m: 100.0,
            damping_n_s_per_m: 2.0,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        }
    }

    fn with_damping(c: f64) -> MassSpringDamper {
        MassSpringDamper {
            damping_n_s_per_m: c,
            ..baseline()
        }
    }

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn baseline_derived_quantities() {
        let p = baseline();
        assert!(close(p.natural_frequency_rad_per_s(), 10.0, 1e-12));
        assert!(close(p.damping_ratio(), 0.1, 1e-12));
        assert_eq!(p.regime(), Regime::Underdamped);
        let wd = p.damped_frequency_rad_per_s().unwrap();
        assert!(close(wd, 10.0 * (1.0f64 - 0.01).sqrt(), 1e-12));
    }

    #[test]
    fn regimes_are_classified() {
        assert_eq!(with_damping(0.0).regime(), Regime::Underdamped);
        assert_eq!(with_damping(20.0).regime(), Regime::Critical); // 2*sqrt(k*m) = 20
        assert_eq!(with_damping(40.0).regime(), Regime::Overdamped);
        assert!(with_damping(20.0).damped_frequency_rad_per_s().is_none());
    }

    #[test]
    fn initial_conditions_are_reproduced() {
        for c in [0.0, 2.0, 20.0, 40.0] {
            let mut p = with_damping(c);
            p.v0_m_per_s = 0.3;
            let (x, v) = p.state_at(0.0).unwrap();
            assert!(close(x, p.x0_m, 1e-12), "c={c}");
            assert!(close(v, p.v0_m_per_s, 1e-12), "c={c}");
        }
    }

    #[test]
    fn velocity_matches_derivative_of_displacement() {
        let h = 1e-6;
        for c in [0.0, 2.0, 20.0, 40.0] {
            let mut p = with_damping(c);
            p.v0_m_per_s = 0.3;
            for t in [0.05, 0.3, 1.0, 2.5] {
                let (xp, _) = p.state_at(t + h).unwrap();
                let (xm, _) = p.state_at(t - h).unwrap();
                let (_, v) = p.state_at(t).unwrap();
                assert!(close((xp - xm) / (2.0 * h), v, 1e-6), "c={c} t={t}");
            }
        }
    }

    #[test]
    fn equation_of_motion_residual_is_small() {
        // Residual of m*x'' + c*x' + k*x using a central second difference.
        let h = 1e-4;
        for c in [0.0, 2.0, 20.0, 40.0] {
            let p = with_damping(c);
            for t in [0.2, 0.7, 1.5] {
                let (xp, _) = p.state_at(t + h).unwrap();
                let (x, v) = p.state_at(t).unwrap();
                let (xm, _) = p.state_at(t - h).unwrap();
                let a = (xp - 2.0 * x + xm) / (h * h);
                let residual = p.mass_kg * a + p.damping_n_s_per_m * v + p.stiffness_n_per_m * x;
                assert!(residual.abs() < 1e-3, "c={c} t={t} residual={residual}");
            }
        }
    }

    #[test]
    fn energy_decreases_with_damping_and_is_conserved_without() {
        let undamped = with_damping(0.0);
        let e0 = undamped.energy_j(undamped.x0_m, undamped.v0_m_per_s);
        for i in 0..=100 {
            let (x, v) = undamped.state_at(i as f64 * 0.05).unwrap();
            assert!(close(undamped.energy_j(x, v), e0, 1e-12));
        }
        for c in [2.0, 20.0, 40.0] {
            let p = with_damping(c);
            let mut prev = f64::INFINITY;
            for i in 0..=200 {
                let (x, v) = p.state_at(i as f64 * 0.02).unwrap();
                let e = p.energy_j(x, v);
                assert!(e <= prev + 1e-15, "c={c} step={i}");
                prev = e;
            }
        }
    }

    #[test]
    fn rejects_invalid_parameters() {
        assert_eq!(
            MassSpringDamper {
                mass_kg: 0.0,
                ..baseline()
            }
            .validate(),
            Err(ParamError::MassNotPositive)
        );
        assert_eq!(
            MassSpringDamper {
                stiffness_n_per_m: -1.0,
                ..baseline()
            }
            .validate(),
            Err(ParamError::StiffnessNotPositive)
        );
        assert_eq!(
            with_damping(-0.1).validate(),
            Err(ParamError::DampingNegative)
        );
        assert_eq!(
            MassSpringDamper {
                x0_m: f64::NAN,
                ..baseline()
            }
            .validate(),
            Err(ParamError::NotFinite("x0_m"))
        );
        assert!(baseline().state_at(f64::INFINITY).is_err());
        assert!(MassSpringDamper {
            mass_kg: -1.0,
            ..baseline()
        }
        .state_at(0.0)
        .is_err());
    }
}

//! Normalization of raw baseline output into named observations with units.
//!
//! Everything here is a simulation result, derived from a trajectory by a
//! stated procedure. Nothing is dropped silently: when a quantity cannot be
//! reported, a note says why.
//!
//! The spec's "time of first peak" is reported as `time_of_max_abs_displacement`.
//! Damping is reported through the spacing and ratio of successive peaks on the
//! side of the initial displacement.

use crate::baseline::Trajectory;
use crate::units::{NamedQuantity, Unit};

/// Identifier stored with normalized observations. Increment the number when
/// the procedure changes.
pub const NORMALIZER_ID: &str = "novaloop-core::normalize v2";

/// Fraction of |x0| defining the settling band (2 percent).
pub const SETTLING_BAND_REL: f64 = 0.02;

#[derive(Debug, Clone, PartialEq)]
pub struct Normalized {
    pub observations: Vec<NamedQuantity>,
    pub notes: Vec<String>,
}

fn push(out: &mut Vec<NamedQuantity>, name: &str, value: f64, unit: Unit) {
    // Trajectory values are finite by construction (non-finite states abort the run).
    out.push(NamedQuantity::new(name, value, unit).expect("finite trajectory value"));
}

/// Derive observations from a completed trajectory.
///
/// - `max_abs_displacement` and `time_of_max_abs_displacement`: largest |x| over
///   all samples (first occurrence).
/// - `final_displacement`, `final_velocity`: last sample.
/// - `initial_energy`, `final_energy`, `energy_dissipated`: mechanical energy at the
///   first and last samples, and their difference (not clamped).
/// - `peak_interval` and `log_decrement`: time between, and `ln` of the height
///   ratio of, the first two peaks on the side of `x0` (the start counts as the
///   first peak when the response moves away from it). Peak times and heights are
///   refined with a parabola through three samples.
/// - `settling_time`: the first sample time after which |x| stays within
///   `SETTLING_BAND_REL * |x0|` of equilibrium until the end of the run.
pub fn normalize(traj: &Trajectory) -> Normalized {
    let sys = &traj.system;
    let first = traj.samples.first().expect("trajectory has samples");
    let last = traj.samples.last().expect("trajectory has samples");
    let mut obs = Vec::new();
    let mut notes = Vec::new();

    let mut peak = first;
    for s in &traj.samples {
        if s.x_m.abs() > peak.x_m.abs() {
            peak = s;
        }
    }
    push(
        &mut obs,
        "max_abs_displacement",
        peak.x_m.abs(),
        Unit::Metre,
    );
    push(
        &mut obs,
        "time_of_max_abs_displacement",
        peak.t_s,
        Unit::Second,
    );
    push(&mut obs, "final_displacement", last.x_m, Unit::Metre);
    push(
        &mut obs,
        "final_velocity",
        last.v_m_per_s,
        Unit::MetrePerSecond,
    );

    let e0 = sys.energy_j(first.x_m, first.v_m_per_s);
    let e1 = sys.energy_j(last.x_m, last.v_m_per_s);
    push(&mut obs, "initial_energy", e0, Unit::Joule);
    push(&mut obs, "final_energy", e1, Unit::Joule);
    push(&mut obs, "energy_dissipated", e0 - e1, Unit::Joule);

    let band = SETTLING_BAND_REL * sys.x0_m.abs();
    if band == 0.0 {
        notes.push(
            "settling_time not reported: x0 is zero, so the settling band is undefined".to_string(),
        );
    } else if last.x_m.abs() > band {
        notes.push(
            "settling_time not reported: the response had not settled within the band by the end of the run"
                .to_string(),
        );
    } else {
        let settle = match traj.samples.iter().rposition(|s| s.x_m.abs() > band) {
            Some(i) => traj.samples[i + 1].t_s,
            None => 0.0,
        };
        push(&mut obs, "settling_time", settle, Unit::Second);
    }

    match same_side_peaks(traj) {
        Some(p) if p.len() >= 2 && p[1].1 > 0.0 => {
            push(&mut obs, "peak_interval", p[1].0 - p[0].0, Unit::Second);
            push(&mut obs, "log_decrement", (p[0].1 / p[1].1).ln(), Unit::Dimensionless);
        }
        Some(_) => notes.push(
            "peak_interval and log_decrement not reported: fewer than two peaks on the side of x0 within the run"
                .to_string(),
        ),
        None => notes.push(
            "peak_interval and log_decrement not reported: x0 is zero, so the side is undefined"
                .to_string(),
        ),
    }

    Normalized {
        observations: obs,
        notes,
    }
}

/// Peaks `(time, height)` of the response on the side of `x0`, in time order.
/// Returns `None` when `x0` is zero.
fn same_side_peaks(traj: &Trajectory) -> Option<Vec<(f64, f64)>> {
    let x0 = traj.system.x0_m;
    if x0 == 0.0 {
        return None;
    }
    let sign = x0.signum();
    let y: Vec<f64> = traj.samples.iter().map(|s| sign * s.x_m).collect();
    let dt = traj.config.dt_s;
    let mut peaks = Vec::new();
    if y.len() > 1 && y[1] < y[0] {
        peaks.push((0.0, y[0]));
    }
    for i in 1..y.len().saturating_sub(1) {
        if y[i] >= y[i - 1] && y[i] > y[i + 1] && y[i] > 0.0 {
            let denom = y[i - 1] - 2.0 * y[i] + y[i + 1];
            let off = 0.5 * (y[i - 1] - y[i + 1]) / denom;
            let t = traj.samples[i].t_s + off * dt;
            let h = y[i] - 0.25 * (y[i - 1] - y[i + 1]) * off;
            peaks.push((t, h));
        }
    }
    Some(peaks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baseline::{run, SimConfig};
    use crate::reference::MassSpringDamper;

    fn baseline() -> MassSpringDamper {
        MassSpringDamper {
            mass_kg: 1.0,
            stiffness_n_per_m: 100.0,
            damping_n_s_per_m: 2.0,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        }
    }

    fn norm(sys: &MassSpringDamper, dt: f64, t_end: f64) -> Normalized {
        normalize(
            &run(
                sys,
                &SimConfig {
                    dt_s: dt,
                    t_end_s: t_end,
                },
            )
            .unwrap(),
        )
    }

    fn get(n: &Normalized, name: &str) -> Option<f64> {
        n.observations
            .iter()
            .find(|o| o.name == name)
            .map(|o| o.quantity.value)
    }

    #[test]
    fn reports_expected_observations_with_units() {
        let n = norm(&baseline(), 1e-3, 2.0);
        assert!((get(&n, "max_abs_displacement").unwrap() - 0.1).abs() < 1e-15);
        assert_eq!(get(&n, "time_of_max_abs_displacement"), Some(0.0));
        assert!((get(&n, "initial_energy").unwrap() - 0.5).abs() < 1e-12);
        let (e0, e1, d) = (
            get(&n, "initial_energy").unwrap(),
            get(&n, "final_energy").unwrap(),
            get(&n, "energy_dissipated").unwrap(),
        );
        assert!(e1 < e0 && d > 0.0);
        assert!((d - (e0 - e1)).abs() < 1e-15);
        let unit_of = |name: &str| {
            n.observations
                .iter()
                .find(|o| o.name == name)
                .unwrap()
                .quantity
                .unit
        };
        assert_eq!(unit_of("final_velocity"), Unit::MetrePerSecond);
        assert_eq!(unit_of("energy_dissipated"), Unit::Joule);
    }

    #[test]
    fn settling_time_matches_a_direct_scan_of_the_samples() {
        let traj = run(
            &baseline(),
            &SimConfig {
                dt_s: 1e-3,
                t_end_s: 10.0,
            },
        )
        .unwrap();
        let n = normalize(&traj);
        let ts = get(&n, "settling_time").expect("baseline settles within 10 s");
        let band = 0.02 * 0.1;
        let idx = (ts / 1e-3).round() as usize;
        assert!(traj.samples[idx..].iter().all(|s| s.x_m.abs() <= band));
        assert!(traj.samples[idx - 1].x_m.abs() > band);
        // Envelope is about 0.1 * exp(-t), so settling is expected near ln(50) = 3.9 s.
        assert!((3.3..4.0).contains(&ts), "ts={ts}");
    }

    #[test]
    fn damping_observations_match_the_analytical_values() {
        let sys = baseline();
        let n = norm(&sys, 1e-3, 5.0);
        let zeta = sys.damping_ratio();
        let wd = sys.damped_frequency_rad_per_s().unwrap();
        let delta = 2.0 * std::f64::consts::PI * zeta / (1.0 - zeta * zeta).sqrt();
        let period = 2.0 * std::f64::consts::PI / wd;
        let (d, p) = (
            get(&n, "log_decrement").unwrap(),
            get(&n, "peak_interval").unwrap(),
        );
        assert!(((d - delta) / delta).abs() < 1e-4, "d={d} expected={delta}");
        assert!(
            ((p - period) / period).abs() < 1e-4,
            "p={p} expected={period}"
        );
    }

    #[test]
    fn damping_observations_handle_a_negative_x0_and_missing_peaks() {
        let neg = MassSpringDamper {
            x0_m: -0.1,
            ..baseline()
        };
        let (a, b) = (norm(&baseline(), 1e-3, 5.0), norm(&neg, 1e-3, 5.0));
        assert_eq!(get(&a, "log_decrement"), get(&b, "log_decrement"));
        let over = MassSpringDamper {
            damping_n_s_per_m: 40.0,
            ..baseline()
        };
        let n = norm(&over, 1e-3, 5.0);
        assert!(get(&n, "log_decrement").is_none());
        assert!(n.notes.iter().any(|s| s.contains("fewer than two peaks")));
        let short = norm(&baseline(), 1e-3, 0.5);
        assert!(get(&short, "log_decrement").is_none());
    }

    #[test]
    fn unreportable_quantities_are_explained() {
        let n = norm(&baseline(), 1e-3, 1.0);
        assert!(get(&n, "settling_time").is_none());
        assert!(n.notes.iter().any(|s| s.contains("had not settled")));

        let undamped = MassSpringDamper {
            damping_n_s_per_m: 0.0,
            ..baseline()
        };
        let n = norm(&undamped, 1e-3, 5.0);
        assert!(get(&n, "settling_time").is_none());

        let at_rest = MassSpringDamper {
            x0_m: 0.0,
            ..baseline()
        };
        let n = norm(&at_rest, 1e-3, 1.0);
        assert!(n.notes.iter().any(|s| s.contains("x0 is zero")));
    }
}

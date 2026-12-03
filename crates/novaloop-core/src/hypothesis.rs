//! Phase 5 scientific exploration: explicit hypotheses, predicted outcomes,
//! discriminating experiments, uncertainty, and comparison with data.
//!
//! A [`Hypothesis`] asserts values (with optional standard uncertainty) for
//! parameters in the world graph, and lists its assumptions. An [`Experiment`]
//! sets the initial state and names one observable. [`predict`] simulates the
//! hypothesis in the experiment and propagates parameter uncertainty to the
//! prediction by finite differences. [`rank_experiments`] scores how well each
//! experiment separates the hypotheses, and [`assess`] compares predictions
//! with data.
//!
//! Evidence stays labeled. Every [`DataPoint`] says whether it is
//! [`EvidenceKind::Simulated`] or [`EvidenceKind::Empirical`], and each
//! assessment carries a claim that states which one the comparison rests on.
//! Agreement with simulated data is never reported as empirical validation.
//!
//! Support values are relative weights under equal priors and Gaussian errors.
//! They are not probabilities that a hypothesis is true, and a hypothesis
//! outside the set under test cannot receive any support.

use crate::baseline::SimConfig;
use crate::graph::{apply, Provenance, Schema, Transition, WorldGraph};
use crate::orchestrator::Simulator;
use crate::record::RunOutcome;
use crate::units::{Quantity, Unit};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

/// A parameter value asserted by a hypothesis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Setting {
    pub entity: String,
    pub property: String,
    pub unit: Unit,
    pub value: f64,
    /// Standard uncertainty of the asserted value, in `unit`.
    pub sigma: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hypothesis {
    pub id: String,
    pub statement: String,
    pub assumptions: Vec<String>,
    pub settings: Vec<Setting>,
}

/// One experiment: initial conditions to set and the quantity to observe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Experiment {
    pub id: String,
    pub description: String,
    pub initial_displacement_m: Option<f64>,
    pub initial_velocity_m_per_s: Option<f64>,
    pub observable: String,
    pub unit: Unit,
    /// Standard uncertainty of a measurement of the observable.
    pub measurement_sigma: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prediction {
    pub hypothesis_id: String,
    pub experiment_id: String,
    pub value: Quantity,
    /// Uncertainty from the asserted parameter uncertainties (0 when none).
    pub sigma: f64,
    pub method: String,
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    Simulated,
    Empirical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataPoint {
    pub experiment_id: String,
    pub value: Quantity,
    pub kind: EvidenceKind,
    /// Where it came from: a run id, a data file, an instrument.
    pub source: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HypothesisError {
    Empty(&'static str),
    DuplicateId(String),
    BadSetting(String),
    Graph(String),
    Simulation(String),
    MissingObservable(String),
}

impl fmt::Display for HypothesisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HypothesisError::Empty(what) => write!(f, "{what} must not be empty"),
            HypothesisError::DuplicateId(id) => write!(f, "id {id:?} is used twice"),
            HypothesisError::BadSetting(s) => write!(f, "invalid setting: {s}"),
            HypothesisError::Graph(s) => write!(f, "graph: {s}"),
            HypothesisError::Simulation(s) => write!(f, "simulation: {s}"),
            HypothesisError::MissingObservable(s) => {
                write!(f, "observable {s:?} was not reported by the run")
            }
        }
    }
}

impl std::error::Error for HypothesisError {}

/// Check that ids are unique and statements, settings and sigmas are usable.
pub fn check_hypotheses(hypotheses: &[Hypothesis]) -> Result<(), HypothesisError> {
    if hypotheses.is_empty() {
        return Err(HypothesisError::Empty("the hypothesis list"));
    }
    let mut ids = BTreeSet::new();
    for h in hypotheses {
        if h.id.trim().is_empty() || h.statement.trim().is_empty() {
            return Err(HypothesisError::Empty("a hypothesis id or statement"));
        }
        if !ids.insert(&h.id) {
            return Err(HypothesisError::DuplicateId(h.id.clone()));
        }
        if h.settings.is_empty() {
            return Err(HypothesisError::Empty("a hypothesis's settings"));
        }
        for s in &h.settings {
            let sigma_ok = s.sigma.is_none_or(|x| x.is_finite() && x >= 0.0);
            if !s.value.is_finite() || !sigma_ok {
                return Err(HypothesisError::BadSetting(format!(
                    "{}: {}.{}",
                    h.id, s.entity, s.property
                )));
            }
        }
    }
    Ok(())
}

pub fn check_experiments(experiments: &[Experiment]) -> Result<(), HypothesisError> {
    if experiments.is_empty() {
        return Err(HypothesisError::Empty("the experiment list"));
    }
    let mut ids = BTreeSet::new();
    for e in experiments {
        if e.id.trim().is_empty() || e.observable.trim().is_empty() {
            return Err(HypothesisError::Empty("an experiment id or observable"));
        }
        if !ids.insert(&e.id) {
            return Err(HypothesisError::DuplicateId(e.id.clone()));
        }
        let finite = e.initial_displacement_m.is_none_or(f64::is_finite)
            && e.initial_velocity_m_per_s.is_none_or(f64::is_finite);
        if !finite || !e.measurement_sigma.is_finite() || e.measurement_sigma < 0.0 {
            return Err(HypothesisError::BadSetting(format!("experiment {}", e.id)));
        }
    }
    Ok(())
}

fn asserted(source: &str) -> Provenance {
    Provenance::Asserted {
        source: source.to_string(),
    }
}

/// Simulate `settings` (values only) in `experiment` and return the observable.
fn observe(
    base: &WorldGraph,
    schema: &Schema,
    settings: &[(&Setting, f64)],
    experiment: &Experiment,
    simulator: &dyn Simulator,
    sim: &SimConfig,
    source: &str,
) -> Result<f64, HypothesisError> {
    let mut transitions: Vec<Transition> = settings
        .iter()
        .map(|(s, v)| Transition::SetProperty {
            entity: s.entity.clone(),
            property: s.property.clone(),
            value: Quantity {
                value: *v,
                unit: s.unit,
            },
            provenance: asserted(source),
            sigma: s.sigma,
        })
        .collect();
    let setup = format!("experiment {}", experiment.id);
    if let Some(x0) = experiment.initial_displacement_m {
        transitions.push(Transition::SetProperty {
            entity: "mass".into(),
            property: "displacement".into(),
            value: Quantity {
                value: x0,
                unit: Unit::Metre,
            },
            provenance: asserted(&setup),
            sigma: None,
        });
    }
    if let Some(v0) = experiment.initial_velocity_m_per_s {
        transitions.push(Transition::SetProperty {
            entity: "mass".into(),
            property: "velocity".into(),
            value: Quantity {
                value: v0,
                unit: Unit::MetrePerSecond,
            },
            provenance: asserted(&setup),
            sigma: None,
        });
    }
    let graph = apply(base, schema, &transitions).map_err(|issues| {
        HypothesisError::Graph(
            issues
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join("; "),
        )
    })?;
    let world = graph
        .to_world_state()
        .map_err(|e| HypothesisError::Graph(e.to_string()))?;
    match simulator.simulate(&world, sim).outcome {
        RunOutcome::Completed { observations, .. } => {
            let o = observations
                .iter()
                .find(|o| o.name == experiment.observable)
                .ok_or_else(|| HypothesisError::MissingObservable(experiment.observable.clone()))?;
            o.quantity
                .in_unit(experiment.unit)
                .map_err(|e| HypothesisError::Simulation(e.to_string()))
        }
        RunOutcome::Failed { error } => Err(HypothesisError::Simulation(error)),
    }
}

/// Predict the observable of `experiment` under `hypothesis`.
///
/// The value comes from one simulation at the asserted parameter values. The
/// uncertainty combines, in quadrature, the change of the observable when each
/// uncertain parameter moves by plus and minus one sigma (half the difference),
/// one parameter at a time. It assumes the response is close to linear over
/// that range and the parameter errors are independent.
pub fn predict(
    base: &WorldGraph,
    schema: &Schema,
    hypothesis: &Hypothesis,
    experiment: &Experiment,
    simulator: &dyn Simulator,
    sim: &SimConfig,
) -> Result<Prediction, HypothesisError> {
    let source = format!("hypothesis {}", hypothesis.id);
    let nominal: Vec<(&Setting, f64)> = hypothesis.settings.iter().map(|s| (s, s.value)).collect();
    let value = observe(base, schema, &nominal, experiment, simulator, sim, &source)?;
    let mut variance = 0.0;
    for (i, s) in hypothesis.settings.iter().enumerate() {
        let sigma = s.sigma.unwrap_or(0.0);
        if sigma == 0.0 {
            continue;
        }
        let at = |delta: f64| {
            let mut v = nominal.clone();
            v[i].1 = s.value + delta;
            observe(base, schema, &v, experiment, simulator, sim, &source)
        };
        // If a step leaves the allowed range, fall back to a one-sided difference.
        let contribution = match (at(sigma), at(-sigma)) {
            (Ok(hi), Ok(lo)) => (hi - lo).abs() / 2.0,
            (Ok(hi), Err(_)) => (hi - value).abs(),
            (Err(_), Ok(lo)) => (value - lo).abs(),
            (Err(e), Err(_)) => return Err(e),
        };
        variance += contribution * contribution;
    }
    Ok(Prediction {
        hypothesis_id: hypothesis.id.clone(),
        experiment_id: experiment.id.clone(),
        value: Quantity { value, unit: experiment.unit },
        sigma: variance.sqrt(),
        method: "one simulation at the asserted values; uncertainty by one-sigma finite differences per parameter, combined in quadrature".to_string(),
        assumptions: hypothesis.assumptions.clone(),
    })
}

/// An experiment that could not be predicted, with the reason: `(experiment id, reason)`.
pub type FailedExperiment = (String, String);

/// How well one experiment separates the hypotheses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExperimentScore {
    pub experiment_id: String,
    /// Smallest pairwise separation over all hypothesis pairs, in standard
    /// deviations: |difference| / sqrt(sigma_a^2 + sigma_b^2 + measurement_sigma^2).
    /// Larger means the hardest pair to tell apart is easier to tell apart.
    pub min_separation: f64,
    pub predictions: Vec<Prediction>,
}

/// Score every experiment by its worst-case pairwise separation and return
/// them best first. Experiments that cannot be predicted for some hypothesis
/// are returned in the second element with the reason, never silently dropped.
pub fn rank_experiments(
    base: &WorldGraph,
    schema: &Schema,
    hypotheses: &[Hypothesis],
    experiments: &[Experiment],
    simulator: &dyn Simulator,
    sim: &SimConfig,
) -> Result<(Vec<ExperimentScore>, Vec<FailedExperiment>), HypothesisError> {
    check_hypotheses(hypotheses)?;
    check_experiments(experiments)?;
    if hypotheses.len() < 2 {
        return Err(HypothesisError::Empty(
            "the competing hypotheses (at least two are needed to discriminate)",
        ));
    }
    let mut scores = Vec::new();
    let mut failed = Vec::new();
    'exp: for e in experiments {
        let mut preds = Vec::new();
        for h in hypotheses {
            match predict(base, schema, h, e, simulator, sim) {
                Ok(p) => preds.push(p),
                Err(err) => {
                    failed.push((e.id.clone(), format!("{}: {err}", h.id)));
                    continue 'exp;
                }
            }
        }
        let mut min_sep = f64::INFINITY;
        for i in 0..preds.len() {
            for j in (i + 1)..preds.len() {
                let spread =
                    (preds[i].sigma.powi(2) + preds[j].sigma.powi(2) + e.measurement_sigma.powi(2))
                        .sqrt();
                let diff = (preds[i].value.value - preds[j].value.value).abs();
                let sep = if spread == 0.0 {
                    if diff == 0.0 {
                        0.0
                    } else {
                        f64::INFINITY
                    }
                } else {
                    diff / spread
                };
                min_sep = min_sep.min(sep);
            }
        }
        scores.push(ExperimentScore {
            experiment_id: e.id.clone(),
            min_separation: min_sep,
            predictions: preds,
        });
    }
    scores.sort_by(|a, b| b.min_separation.total_cmp(&a.min_separation));
    Ok((scores, failed))
}

/// Largest |z| at which a data point still counts as consistent.
pub const CONSISTENCY_Z: f64 = 3.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Residual {
    pub experiment_id: String,
    pub predicted: f64,
    pub observed: f64,
    /// Combined standard deviation of prediction and measurement.
    pub sigma: f64,
    pub z: f64,
    pub kind: EvidenceKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assessment {
    pub hypothesis_id: String,
    pub residuals: Vec<Residual>,
    pub chi_squared: f64,
    pub degrees_of_freedom: usize,
    /// Every residual has |z| <= [`CONSISTENCY_Z`].
    pub consistent: bool,
    /// Relative support among the hypotheses tested, summing to 1. Equal priors,
    /// Gaussian errors. Not the probability that the hypothesis is true.
    pub relative_support: f64,
    /// What the comparison rests on, in words.
    pub claim: String,
}

/// Compare predictions with data. A data point is matched to predictions by
/// experiment id and must be in the observable's unit. Data without a
/// matching experiment, and experiments without data, are reported in `notes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssessmentReport {
    pub assessments: Vec<Assessment>,
    pub notes: Vec<String>,
}

pub fn assess(
    experiments: &[Experiment],
    predictions: &[Prediction],
    data: &[DataPoint],
) -> Result<AssessmentReport, HypothesisError> {
    check_experiments(experiments)?;
    let mut notes = Vec::new();
    for d in data {
        if !experiments.iter().any(|e| e.id == d.experiment_id) {
            notes.push(format!(
                "data from {:?} names unknown experiment {:?} and was not used",
                d.source, d.experiment_id
            ));
        }
        if !d.value.value.is_finite() {
            return Err(HypothesisError::BadSetting(format!(
                "data from {:?}",
                d.source
            )));
        }
    }
    for e in experiments {
        if !data.iter().any(|d| d.experiment_id == e.id) {
            notes.push(format!(
                "experiment {:?} has no data and was not used",
                e.id
            ));
        }
    }
    let ids: Vec<&String> = {
        let mut v: Vec<&String> = predictions.iter().map(|p| &p.hypothesis_id).collect();
        v.sort();
        v.dedup();
        v
    };
    let mut assessments = Vec::new();
    for hid in ids {
        let mut residuals = Vec::new();
        for d in data {
            let Some(e) = experiments.iter().find(|e| e.id == d.experiment_id) else {
                continue;
            };
            let Some(p) = predictions
                .iter()
                .find(|p| &p.hypothesis_id == hid && p.experiment_id == d.experiment_id)
            else {
                notes.push(format!(
                    "no prediction of {hid:?} for experiment {:?}",
                    d.experiment_id
                ));
                continue;
            };
            let observed = d
                .value
                .in_unit(e.unit)
                .map_err(|err| HypothesisError::Simulation(err.to_string()))?;
            let sigma = (p.sigma.powi(2) + e.measurement_sigma.powi(2)).sqrt();
            let diff = observed - p.value.value;
            let z = if sigma == 0.0 {
                if diff == 0.0 {
                    0.0
                } else {
                    f64::INFINITY
                }
            } else {
                diff / sigma
            };
            residuals.push(Residual {
                experiment_id: d.experiment_id.clone(),
                predicted: p.value.value,
                observed,
                sigma,
                z,
                kind: d.kind,
            });
        }
        let chi_squared: f64 = residuals.iter().map(|r| r.z * r.z).sum();
        let consistent =
            !residuals.is_empty() && residuals.iter().all(|r| r.z.abs() <= CONSISTENCY_Z);
        let claim = claim_for(&residuals, consistent);
        assessments.push(Assessment {
            hypothesis_id: hid.clone(),
            degrees_of_freedom: residuals.len(),
            residuals,
            chi_squared,
            consistent,
            relative_support: 0.0,
            claim,
        });
    }
    // Relative support: exp(-chi2 / 2), normalized, computed against the smallest
    // chi2 for numerical stability. Hypotheses without residuals get no support.
    let with_data: Vec<usize> = (0..assessments.len())
        .filter(|&i| !assessments[i].residuals.is_empty())
        .collect();
    let min_chi = with_data
        .iter()
        .map(|&i| assessments[i].chi_squared)
        .fold(f64::INFINITY, f64::min);
    let weights: Vec<f64> = with_data
        .iter()
        .map(|&i| {
            let c = assessments[i].chi_squared;
            if c.is_infinite() && min_chi.is_infinite() {
                1.0
            } else {
                (-(c - min_chi) / 2.0).exp()
            }
        })
        .collect();
    let total: f64 = weights.iter().sum();
    for (k, &i) in with_data.iter().enumerate() {
        assessments[i].relative_support = if total > 0.0 { weights[k] / total } else { 0.0 };
    }
    if !assessments.is_empty() && assessments.iter().all(|a| !a.consistent) {
        notes.push(
            "no hypothesis is consistent with the data; the set of explanations may be incomplete, or an assumption may be wrong"
                .to_string(),
        );
    }
    if assessments.iter().filter(|a| a.consistent).count() > 1 {
        notes.push(
            "more than one hypothesis is consistent with the data; the experiments do not separate them"
                .to_string(),
        );
    }
    Ok(AssessmentReport { assessments, notes })
}

fn claim_for(residuals: &[Residual], consistent: bool) -> String {
    if residuals.is_empty() {
        return "no data: nothing can be said".to_string();
    }
    let empirical = residuals
        .iter()
        .filter(|r| r.kind == EvidenceKind::Empirical)
        .count();
    let simulated = residuals.len() - empirical;
    let basis = match (empirical, simulated) {
        (0, _) => "simulated data only. This is not empirical validation",
        (_, 0) => "empirical data",
        _ => "a mix of empirical and simulated data. Only the empirical part counts as empirical evidence",
    };
    if consistent {
        format!("consistent with {basis}")
    } else {
        format!("inconsistent with {basis}")
    }
}

/// The complete, serializable record of an investigation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Investigation {
    pub id: String,
    pub question: String,
    pub hypotheses: Vec<Hypothesis>,
    pub experiments: Vec<Experiment>,
    pub predictions: Vec<Prediction>,
    pub data: Vec<DataPoint>,
    pub report: AssessmentReport,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrator::BaselineSimulator;
    use crate::reference::MassSpringDamper;

    fn base() -> WorldGraph {
        let sys = MassSpringDamper {
            mass_kg: 1.0,
            stiffness_n_per_m: 100.0,
            damping_n_s_per_m: 1.0,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        };
        WorldGraph::from_mass_spring_damper(&sys, 1, "test", "baseline")
    }

    fn sim() -> SimConfig {
        SimConfig {
            dt_s: 1e-3,
            t_end_s: 10.0,
        }
    }

    fn damping_hyp(id: &str, c: f64, sigma: Option<f64>) -> Hypothesis {
        Hypothesis {
            id: id.into(),
            statement: format!("the damping coefficient is {c} N s/m"),
            assumptions: vec!["viscous damping, linear in velocity".into()],
            settings: vec![Setting {
                entity: "damper".into(),
                property: "damping".into(),
                unit: Unit::NewtonSecondPerMetre,
                value: c,
                sigma,
            }],
        }
    }

    fn exp(id: &str, observable: &str, unit: Unit, sigma: f64) -> Experiment {
        Experiment {
            id: id.into(),
            description: format!("release from rest, observe {observable}"),
            initial_displacement_m: Some(0.1),
            initial_velocity_m_per_s: Some(0.0),
            observable: observable.into(),
            unit,
            measurement_sigma: sigma,
        }
    }

    fn hyps() -> Vec<Hypothesis> {
        vec![
            damping_hyp("c2", 2.0, Some(0.1)),
            damping_hyp("c4", 4.0, Some(0.1)),
            damping_hyp("c8", 8.0, Some(0.1)),
        ]
    }

    #[test]
    fn inputs_are_checked() {
        assert!(check_hypotheses(&[]).is_err());
        let mut h = hyps();
        h[1].id = "c2".into();
        assert!(matches!(
            check_hypotheses(&h),
            Err(HypothesisError::DuplicateId(_))
        ));
        let mut h = hyps();
        h[0].settings[0].sigma = Some(-1.0);
        assert!(matches!(
            check_hypotheses(&h),
            Err(HypothesisError::BadSetting(_))
        ));
        let mut h = hyps();
        h[0].statement = " ".into();
        assert!(check_hypotheses(&h).is_err());
        let e = exp("e", "log_decrement", Unit::Dimensionless, -0.1);
        assert!(check_experiments(&[e]).is_err());
        assert!(check_experiments(&[]).is_err());
    }

    #[test]
    fn prediction_matches_the_closed_form_and_carries_uncertainty() {
        let e = exp("e1", "log_decrement", Unit::Dimensionless, 0.01);
        let h = damping_hyp("c2", 2.0, Some(0.1));
        let p = predict(
            &base(),
            &Schema::mass_spring_damper(),
            &h,
            &e,
            &BaselineSimulator,
            &sim(),
        )
        .unwrap();
        // Logarithmic decrement of one period: 2 pi zeta / sqrt(1 - zeta^2), zeta = c / (2 sqrt(k m)).
        let zeta = 2.0 / 20.0;
        let exact = 2.0 * std::f64::consts::PI * zeta / (1.0 - zeta * zeta).sqrt();
        assert!(
            (p.value.value - exact).abs() < 1e-3 * exact,
            "{} vs {exact}",
            p.value.value
        );
        // A 0.1 uncertainty on c is a 5 percent uncertainty on the decrement, to first order.
        assert!(
            (p.sigma - 0.05 * exact).abs() < 0.02 * exact,
            "sigma {}",
            p.sigma
        );
        assert_eq!(p.assumptions, h.assumptions);
        // No uncertainty on the parameter means none on the prediction.
        let h0 = damping_hyp("c2", 2.0, None);
        assert_eq!(
            predict(
                &base(),
                &Schema::mass_spring_damper(),
                &h0,
                &e,
                &BaselineSimulator,
                &sim()
            )
            .unwrap()
            .sigma,
            0.0
        );
    }

    #[test]
    fn prediction_errors_are_reported() {
        let s = Schema::mass_spring_damper();
        let e = exp("e", "no_such_observable", Unit::Second, 0.1);
        assert!(matches!(
            predict(
                &base(),
                &s,
                &damping_hyp("a", 2.0, None),
                &e,
                &BaselineSimulator,
                &sim()
            ),
            Err(HypothesisError::MissingObservable(_))
        ));
        let e = exp("e", "settling_time", Unit::Second, 0.1);
        assert!(matches!(
            predict(
                &base(),
                &s,
                &damping_hyp("a", -2.0, None),
                &e,
                &BaselineSimulator,
                &sim()
            ),
            Err(HypothesisError::Graph(_))
        ));
    }

    #[test]
    fn ranking_prefers_the_experiment_that_separates_the_hypotheses() {
        let s = Schema::mass_spring_damper();
        let experiments = vec![
            // The logarithmic decrement differs strongly between c = 2, 4 and 8.
            exp("decrement", "log_decrement", Unit::Dimensionless, 0.02),
            // Final displacement is about zero for all three: a poor experiment.
            exp("final_x", "final_displacement", Unit::Metre, 0.001),
            exp("missing", "peak_interval_typo", Unit::Second, 0.01),
        ];
        let (scores, failed) = rank_experiments(
            &base(),
            &s,
            &hyps(),
            &experiments,
            &BaselineSimulator,
            &sim(),
        )
        .unwrap();
        assert_eq!(scores[0].experiment_id, "decrement");
        assert!(
            scores[0].min_separation > 3.0,
            "{}",
            scores[0].min_separation
        );
        assert!(
            scores[1].min_separation < 1.0,
            "{}",
            scores[1].min_separation
        );
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, "missing");
        assert_eq!(scores[0].predictions.len(), 3);
        assert!(rank_experiments(
            &base(),
            &s,
            &hyps()[..1],
            &experiments,
            &BaselineSimulator,
            &sim()
        )
        .is_err());
    }

    /// Synthetic data from a simulation with known damping: the investigation can
    /// single out the right hypothesis, and the report says it is simulated only.
    #[test]
    fn investigation_on_simulated_data_picks_the_true_value_and_does_not_claim_validation() {
        let s = Schema::mass_spring_damper();
        let experiments = vec![
            exp("decrement", "log_decrement", Unit::Dimensionless, 0.02),
            exp("dissipated", "energy_dissipated", Unit::Joule, 0.01),
        ];
        // Truth: c = 4. Data from a run at c = 4 plus a fixed offset of about one sigma.
        let truth = damping_hyp("truth", 4.0, None);
        let offsets = [0.015, -0.008];
        let data: Vec<DataPoint> = experiments
            .iter()
            .zip(offsets)
            .map(|(e, off)| {
                let p = predict(&base(), &s, &truth, e, &BaselineSimulator, &sim()).unwrap();
                DataPoint {
                    experiment_id: e.id.clone(),
                    value: Quantity {
                        value: p.value.value + off,
                        unit: e.unit,
                    },
                    kind: EvidenceKind::Simulated,
                    source: "run with c = 4 plus a fixed offset (synthetic)".into(),
                }
            })
            .collect();
        let predictions: Vec<Prediction> = hyps()
            .iter()
            .flat_map(|h| experiments.iter().map(move |e| (h, e)))
            .map(|(h, e)| predict(&base(), &s, h, e, &BaselineSimulator, &sim()).unwrap())
            .collect();
        let report = assess(&experiments, &predictions, &data).unwrap();
        let by = |id: &str| {
            report
                .assessments
                .iter()
                .find(|a| a.hypothesis_id == id)
                .unwrap()
        };
        assert!(by("c4").consistent);
        assert!(!by("c2").consistent && !by("c8").consistent);
        assert!(by("c4").relative_support > 0.99);
        let total: f64 = report.assessments.iter().map(|a| a.relative_support).sum();
        assert!((total - 1.0).abs() < 1e-12);
        assert!(by("c4").claim.contains("simulated data only"));
        assert!(by("c4").claim.contains("not empirical validation"));
        assert_eq!(by("c4").degrees_of_freedom, 2);
        // The record round-trips.
        let inv = Investigation {
            id: "inv-1".into(),
            question: "What is the damping coefficient?".into(),
            hypotheses: hyps(),
            experiments,
            predictions,
            data,
            report,
        };
        let back: Investigation =
            serde_json::from_str(&serde_json::to_string(&inv).unwrap()).unwrap();
        assert_eq!(back, inv);
    }

    #[test]
    fn empirical_and_mixed_evidence_are_labeled_differently() {
        let s = Schema::mass_spring_damper();
        let experiments = vec![
            exp("a", "log_decrement", Unit::Dimensionless, 0.05),
            exp("b", "energy_dissipated", Unit::Joule, 0.05),
        ];
        let h = [
            damping_hyp("c4", 4.0, Some(0.1)),
            damping_hyp("c8", 8.0, Some(0.1)),
        ];
        let predictions: Vec<Prediction> = h
            .iter()
            .flat_map(|h| experiments.iter().map(move |e| (h, e)))
            .map(|(h, e)| predict(&base(), &s, h, e, &BaselineSimulator, &sim()).unwrap())
            .collect();
        let value_of = |hid: &str, eid: &str| {
            predictions
                .iter()
                .find(|p| p.hypothesis_id == hid && p.experiment_id == eid)
                .unwrap()
                .value
        };
        let point = |eid: &str, kind| DataPoint {
            experiment_id: eid.into(),
            value: value_of("c4", eid),
            kind,
            source: "fixture".into(),
        };
        let all_emp = assess(
            &experiments,
            &predictions,
            &[
                point("a", EvidenceKind::Empirical),
                point("b", EvidenceKind::Empirical),
            ],
        )
        .unwrap();
        assert_eq!(
            all_emp.assessments[0].claim,
            "consistent with empirical data"
        );
        let mixed = assess(
            &experiments,
            &predictions,
            &[
                point("a", EvidenceKind::Empirical),
                point("b", EvidenceKind::Simulated),
            ],
        )
        .unwrap();
        assert!(mixed.assessments[0]
            .claim
            .contains("mix of empirical and simulated"));
    }

    #[test]
    fn gaps_and_ambiguity_are_reported_not_hidden() {
        let s = Schema::mass_spring_damper();
        let experiments = vec![
            exp("a", "final_displacement", Unit::Metre, 0.05),
            exp("b", "log_decrement", Unit::Dimensionless, 0.02),
        ];
        let h = [damping_hyp("c4", 4.0, None), damping_hyp("c8", 8.0, None)];
        let predictions: Vec<Prediction> = h
            .iter()
            .flat_map(|h| experiments.iter().map(move |e| (h, e)))
            .map(|(h, e)| predict(&base(), &s, h, e, &BaselineSimulator, &sim()).unwrap())
            .collect();
        // Only the experiment that cannot separate them has data, plus data for an unknown experiment.
        let data = vec![
            DataPoint {
                experiment_id: "a".into(),
                value: Quantity {
                    value: 0.0,
                    unit: Unit::Metre,
                },
                kind: EvidenceKind::Empirical,
                source: "fixture".into(),
            },
            DataPoint {
                experiment_id: "zzz".into(),
                value: Quantity {
                    value: 1.0,
                    unit: Unit::Metre,
                },
                kind: EvidenceKind::Empirical,
                source: "fixture".into(),
            },
        ];
        let r = assess(&experiments, &predictions, &data).unwrap();
        assert!(r.notes.iter().any(|n| n.contains("unknown experiment")));
        assert!(r.notes.iter().any(|n| n.contains("\"b\" has no data")));
        assert!(r.notes.iter().any(|n| n.contains("do not separate")));
        assert!(r.assessments.iter().all(|a| a.consistent));
        // Data that fits nothing says so.
        let off = vec![DataPoint {
            experiment_id: "b".into(),
            value: Quantity {
                value: 9.0,
                unit: Unit::Dimensionless,
            },
            kind: EvidenceKind::Empirical,
            source: "fixture".into(),
        }];
        let r = assess(&experiments, &predictions, &off).unwrap();
        assert!(r
            .notes
            .iter()
            .any(|n| n.contains("no hypothesis is consistent")));
        // A wrong unit is an error, not a conversion.
        let bad = vec![DataPoint {
            experiment_id: "b".into(),
            value: Quantity {
                value: 0.5,
                unit: Unit::Second,
            },
            kind: EvidenceKind::Empirical,
            source: "fixture".into(),
        }];
        assert!(assess(&experiments, &predictions, &bad).is_err());
    }
}

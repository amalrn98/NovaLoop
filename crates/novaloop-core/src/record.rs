//! Experiment record: the stored account of one experiment.
//!
//! Three kinds of information are kept in separate fields on purpose, so that
//! they cannot be confused (see `docs/architecture.md`, section 3):
//!
//! - `predictions`: claims made before the relevant simulation or experiment
//! - `simulation_runs`: outputs of a named simulator under recorded settings
//! - `experimental_observations`: measurements from a physical or other
//!   identified empirical source (none are produced by this crate)
//!
//! Failed runs are stored as failures. Raw trajectories are kept next to the
//! normalized observations. No clock is read, so a record is a pure function
//! of its inputs.

use crate::baseline::{
    compare_to_reference, run, Diagnostics, SimConfig, SimError, Trajectory,
    SPEC_DAMPING_TOLERANCE_REL, SPEC_DISPLACEMENT_TOLERANCE_REL,
};
use crate::normalize::{normalize, NORMALIZER_ID};
use crate::proposal::{ModelInfo, Proposal};
use crate::reference::ParamError;
use crate::units::{NamedQuantity, Quantity, Unit};
use crate::world::{WorldError, WorldState};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Version of this record layout. Increment on any incompatible change.
pub const RECORD_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prediction {
    /// Who or what made the claim, for example a model identifier.
    pub made_by: String,
    pub statement: String,
    pub quantities: Vec<NamedQuantity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExperimentalObservation {
    /// Identified empirical source.
    pub source: String,
    pub description: String,
    pub quantities: Vec<NamedQuantity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineInfo {
    pub name: String,
    pub version: String,
    pub description: String,
}

impl EngineInfo {
    pub fn baseline_rk4() -> Self {
        EngineInfo {
            name: "novaloop-baseline-rk4".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            description: "fixed-step RK4 integration of the mass-spring-damper equation of motion"
                .to_string(),
        }
    }
}

/// Raw output, as column arrays of equal length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawTrajectory {
    pub t_s: Vec<f64>,
    pub x_m: Vec<f64>,
    pub v_m_per_s: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum RunOutcome {
    Completed {
        diagnostics: Diagnostics,
        raw: RawTrajectory,
        /// Procedure that produced `observations`.
        normalized_by: String,
        observations: Vec<NamedQuantity>,
        notes: Vec<String>,
    },
    /// The run did not produce a result. The message is the simulator's own.
    Failed { error: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulationRun {
    pub engine: EngineInfo,
    pub config: SimConfig,
    pub world_state_version: u64,
    pub outcome: RunOutcome,
}

/// A comparison of a simulation result with a stated reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Validation {
    pub reference: String,
    pub metric: String,
    pub value: Quantity,
    pub threshold: Quantity,
    pub passed: bool,
    /// What the comparison does and does not establish.
    pub scope: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExperimentRecord {
    pub schema_version: u32,
    pub record_id: String,
    pub objective: String,
    pub hypothesis: Option<String>,
    pub initial_world_state: WorldState,
    /// World states derived from the initial one by accepted proposals, in
    /// order. Each names its parent. Absent in records written before
    /// proposals existed, which read as empty.
    #[serde(default)]
    pub world_states: Vec<WorldState>,
    /// One entry per request to the language model, in order, including
    /// failed and rejected ones. Absent in older records, which read as empty.
    #[serde(default)]
    pub iterations: Vec<IterationRecord>,
    pub predictions: Vec<Prediction>,
    pub simulation_runs: Vec<SimulationRun>,
    pub experimental_observations: Vec<ExperimentalObservation>,
    pub validations: Vec<Validation>,
    pub stopping_reason: Option<String>,
}

/// What happened to one request to the language model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IterationRecord {
    /// Starts at 1 and increases by 1.
    pub iteration: u32,
    pub model: ModelInfo,
    /// The model's text exactly as received. `None` if no text was returned.
    pub raw_output: Option<String>,
    pub outcome: IterationOutcome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum IterationOutcome {
    /// The model could not be reached or returned no usable reply.
    ModelError { error: String },
    /// The text is not a well-formed proposal.
    Unparseable { error: String },
    /// A proposal that failed validation. It was not simulated.
    Rejected { reasons: Vec<String> },
    /// The proposal was accepted, applied and simulated.
    Simulated {
        proposal: Proposal,
        /// Version of the world state the proposal produced (in `world_states`).
        world_state_version: u64,
        /// Index into `predictions` of the model's expectations.
        prediction_index: usize,
        /// Index into `simulation_runs` of the run of that state.
        simulation_run_index: usize,
        /// Whether the task's success criterion was met by this run.
        target_met: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum RecordError {
    Json(String),
    World(WorldError),
    Invalid(String),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecordError::Json(m) => write!(f, "json error: {m}"),
            RecordError::World(e) => write!(f, "world state: {e}"),
            RecordError::Invalid(m) => write!(f, "invalid record: {m}"),
        }
    }
}

impl std::error::Error for RecordError {}

impl From<WorldError> for RecordError {
    fn from(e: WorldError) -> Self {
        RecordError::World(e)
    }
}

fn invalid<T>(msg: impl Into<String>) -> Result<T, RecordError> {
    Err(RecordError::Invalid(msg.into()))
}

fn check_named(what: &str, items: &[NamedQuantity]) -> Result<(), RecordError> {
    for it in items {
        if it.name.trim().is_empty() {
            return invalid(format!("{what}: quantity with empty name"));
        }
        if !it.quantity.value.is_finite() {
            return invalid(format!("{what}: quantity {:?} is not finite", it.name));
        }
    }
    Ok(())
}

impl SimulationRun {
    /// Store the result of a baseline run, including a failure.
    pub fn from_result(
        world_state_version: u64,
        config: SimConfig,
        result: Result<Trajectory, SimError>,
    ) -> SimulationRun {
        SimulationRun::from_result_with_engine(
            EngineInfo::baseline_rk4(),
            world_state_version,
            config,
            result,
        )
    }

    /// Store the result of a run by any engine, including a failure. The
    /// error is stored as its display text.
    pub fn from_result_with_engine<E: std::fmt::Display>(
        engine: EngineInfo,
        world_state_version: u64,
        config: SimConfig,
        result: Result<Trajectory, E>,
    ) -> SimulationRun {
        let outcome = match result {
            Ok(traj) => {
                let n = normalize(&traj);
                RunOutcome::Completed {
                    diagnostics: traj.diagnostics,
                    raw: RawTrajectory {
                        t_s: traj.samples.iter().map(|s| s.t_s).collect(),
                        x_m: traj.samples.iter().map(|s| s.x_m).collect(),
                        v_m_per_s: traj.samples.iter().map(|s| s.v_m_per_s).collect(),
                    },
                    normalized_by: NORMALIZER_ID.to_string(),
                    observations: n.observations,
                    notes: n.notes,
                }
            }
            Err(e) => RunOutcome::Failed {
                error: e.to_string(),
            },
        };
        SimulationRun {
            engine,
            config,
            world_state_version,
            outcome,
        }
    }

    /// Run the baseline on a world state. A world state that is not a valid
    /// mass-spring-damper is stored as a failed run.
    pub fn from_baseline(world: &WorldState, config: &SimConfig) -> SimulationRun {
        let result = match world.to_mass_spring_damper() {
            Ok(system) => run(&system, config),
            Err(WorldError::Param(p)) => Err(SimError::Param(p)),
            Err(e) => {
                return SimulationRun {
                    engine: EngineInfo::baseline_rk4(),
                    config: *config,
                    world_state_version: world.state_version,
                    outcome: RunOutcome::Failed {
                        error: e.to_string(),
                    },
                }
            }
        };
        SimulationRun::from_result(world.state_version, *config, result)
    }
}

impl Validation {
    /// Compare a trajectory with the analytical reference using the spec
    /// criterion: max |x_sim - x_ref| <= tolerance * |x0|.
    pub fn displacement_vs_reference(traj: &Trajectory) -> Result<Validation, ParamError> {
        let err = compare_to_reference(traj)?;
        let threshold = SPEC_DISPLACEMENT_TOLERANCE_REL * traj.system.x0_m.abs();
        Ok(Validation {
            reference:
                "analytical free response of m x'' + c x' + k x = 0 (novaloop-core::reference)"
                    .to_string(),
            metric: "max_abs_displacement_error".to_string(),
            value: Quantity {
                value: err.max_abs_x_m,
                unit: Unit::Metre,
            },
            threshold: Quantity {
                value: threshold,
                unit: Unit::Metre,
            },
            passed: err.max_abs_x_m <= threshold,
            scope: "validates the integrator against the closed-form solution for this system and configuration only; says nothing about whether the model matches a physical system".to_string(),
        })
    }
}

impl Validation {
    /// Compare the measured logarithmic decrement and peak interval with the
    /// analytical values, as relative errors against the spec tolerance.
    /// Returns an empty list when the system is not underdamped, is undamped
    /// (the expected decrement is zero, so a relative error is undefined), or
    /// the observations are not available (the normalizer's notes say why).
    pub fn damping_vs_reference(traj: &Trajectory) -> Result<Vec<Validation>, ParamError> {
        traj.system.validate()?;
        let Some(wd) = traj.system.damped_frequency_rad_per_s() else {
            return Ok(vec![]);
        };
        let zeta = traj.system.damping_ratio();
        if zeta == 0.0 {
            return Ok(vec![]);
        }
        let pi2 = 2.0 * std::f64::consts::PI;
        let norm = normalize(traj);
        let get = |name: &str| {
            norm.observations
                .iter()
                .find(|o| o.name == name)
                .map(|o| o.quantity.value)
        };
        let mut out = Vec::new();
        for (name, metric, expected) in [
            (
                "log_decrement",
                "log_decrement_relative_error",
                pi2 * zeta / (1.0 - zeta * zeta).sqrt(),
            ),
            ("peak_interval", "peak_interval_relative_error", pi2 / wd),
        ] {
            let Some(measured) = get(name) else { continue };
            let err = ((measured - expected) / expected).abs();
            out.push(Validation {
                reference: format!(
                    "analytical underdamped response (novaloop-core::reference): {name} = {expected:e}"
                ),
                metric: metric.to_string(),
                value: Quantity { value: err, unit: Unit::Dimensionless },
                threshold: Quantity {
                    value: SPEC_DAMPING_TOLERANCE_REL,
                    unit: Unit::Dimensionless,
                },
                passed: err <= SPEC_DAMPING_TOLERANCE_REL,
                scope: "validates the integrator's damping behavior for this system and configuration only; says nothing about whether the model matches a physical system".to_string(),
            });
        }
        Ok(out)
    }
}

impl ExperimentRecord {
    pub fn new(record_id: &str, objective: &str, initial_world_state: WorldState) -> Self {
        ExperimentRecord {
            schema_version: RECORD_SCHEMA_VERSION,
            record_id: record_id.to_string(),
            objective: objective.to_string(),
            hypothesis: None,
            initial_world_state,
            world_states: vec![],
            iterations: vec![],
            predictions: vec![],
            simulation_runs: vec![],
            experimental_observations: vec![],
            validations: vec![],
            stopping_reason: None,
        }
    }

    pub fn validate(&self) -> Result<(), RecordError> {
        if self.schema_version != RECORD_SCHEMA_VERSION {
            return invalid(format!(
                "unsupported record schema version {}",
                self.schema_version
            ));
        }
        if self.record_id.trim().is_empty() {
            return invalid("record_id is empty");
        }
        if self.objective.trim().is_empty() {
            return invalid("objective is empty");
        }
        self.initial_world_state.validate()?;
        for p in &self.predictions {
            if p.made_by.trim().is_empty() || p.statement.trim().is_empty() {
                return invalid("prediction needs made_by and statement");
            }
            check_named("prediction", &p.quantities)?;
        }
        for o in &self.experimental_observations {
            if o.source.trim().is_empty() {
                return invalid("experimental observation needs an identified source");
            }
            check_named("experimental observation", &o.quantities)?;
        }
        let mut known_versions = vec![self.initial_world_state.state_version];
        for w in &self.world_states {
            w.validate()?;
            match w.parent_state_version {
                Some(p) if known_versions.contains(&p) => {}
                _ => {
                    return invalid(
                        "a derived world state does not name an earlier state as its parent",
                    )
                }
            }
            if known_versions.contains(&w.state_version) {
                return invalid(format!("duplicate world state version {}", w.state_version));
            }
            known_versions.push(w.state_version);
        }
        for (n, it) in self.iterations.iter().enumerate() {
            if it.iteration as usize != n + 1 {
                return invalid("iterations are not numbered 1, 2, 3, ...");
            }
            if let IterationOutcome::Simulated {
                world_state_version,
                prediction_index,
                simulation_run_index,
                ..
            } = &it.outcome
            {
                if !self
                    .world_states
                    .iter()
                    .any(|w| w.state_version == *world_state_version)
                {
                    return invalid("iteration refers to a world state that is not in the record");
                }
                if *prediction_index >= self.predictions.len() {
                    return invalid("iteration refers to a prediction that is not in the record");
                }
                match self.simulation_runs.get(*simulation_run_index) {
                    Some(r) if r.world_state_version == *world_state_version => {}
                    _ => {
                        return invalid(
                            "iteration refers to a missing or mismatched simulation run",
                        )
                    }
                }
            }
        }
        for run in &self.simulation_runs {
            if !known_versions.contains(&run.world_state_version) {
                return invalid(format!(
                    "run refers to world state version {}, which is not in the record",
                    run.world_state_version
                ));
            }
            if let RunOutcome::Completed {
                diagnostics,
                raw,
                observations,
                ..
            } = &run.outcome
            {
                let n = raw.t_s.len();
                if raw.x_m.len() != n || raw.v_m_per_s.len() != n {
                    return invalid("raw trajectory columns differ in length");
                }
                if n != diagnostics.steps + 1 {
                    return invalid("raw trajectory length does not match diagnostics.steps + 1");
                }
                let all = raw.t_s.iter().chain(&raw.x_m).chain(&raw.v_m_per_s);
                if all.into_iter().any(|v| !v.is_finite()) {
                    return invalid("raw trajectory contains a non-finite value");
                }
                check_named("simulation observation", observations)?;
            }
        }
        for v in &self.validations {
            if v.reference.trim().is_empty() || v.metric.trim().is_empty() {
                return invalid("validation needs a reference and a metric");
            }
            if v.value.unit != v.threshold.unit {
                return invalid("validation value and threshold have different units");
            }
            if !v.value.value.is_finite() || !v.threshold.value.is_finite() {
                return invalid("validation contains a non-finite value");
            }
        }
        Ok(())
    }

    /// Validate, then serialize as pretty-printed JSON.
    pub fn to_json(&self) -> Result<String, RecordError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|e| RecordError::Json(e.to_string()))
    }

    /// Parse JSON, then validate.
    pub fn from_json(s: &str) -> Result<ExperimentRecord, RecordError> {
        let rec: ExperimentRecord =
            serde_json::from_str(s).map_err(|e| RecordError::Json(e.to_string()))?;
        rec.validate()?;
        Ok(rec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn cfg() -> SimConfig {
        SimConfig {
            dt_s: 1e-3,
            t_end_s: 5.0,
        }
    }

    /// The full Phase 1 path with no LLM: world state, baseline run,
    /// normalization, validation against the reference, and a record.
    fn full_record() -> ExperimentRecord {
        let world = WorldState::from_mass_spring_damper(&baseline(), 0);
        let system = world.to_mass_spring_damper().unwrap();
        let traj = run(&system, &cfg()).unwrap();
        let mut rec = ExperimentRecord::new(
            "msd-baseline-001",
            "Baseline mass-spring-damper run",
            world.clone(),
        );
        rec.predictions.push(Prediction {
            made_by: "test".to_string(),
            statement: "peak displacement stays at x0".to_string(),
            quantities: vec![NamedQuantity::new("max_abs_displacement", 0.1, Unit::Metre).unwrap()],
        });
        rec.simulation_runs
            .push(SimulationRun::from_baseline(&world, &cfg()));
        rec.validations
            .push(Validation::displacement_vs_reference(&traj).unwrap());
        rec.stopping_reason = Some("fixed end time reached".to_string());
        rec
    }

    #[test]
    fn full_pipeline_record_round_trips_and_validates() {
        let rec = full_record();
        assert!(rec.validations[0].passed);
        let json = rec.to_json().unwrap();
        let back = ExperimentRecord::from_json(&json).unwrap();
        // Exact equality of every f64 depends on serde_json's float_roundtrip feature.
        assert_eq!(back, rec);
    }

    /// Phase 1 end to end, with no LLM: for each damping regime, build the world
    /// state, run the baseline, validate against the analytical reference, store
    /// a record, reload it, and check that the stored validations hold.
    #[test]
    fn phase1_end_to_end_across_damping_regimes() {
        for (c, expect_damping_validations) in [(0.0, 0), (2.0, 2), (20.0, 0), (40.0, 0)] {
            let sys = MassSpringDamper {
                damping_n_s_per_m: c,
                v0_m_per_s: 0.3,
                ..baseline()
            };
            let world = WorldState::from_mass_spring_damper(&sys, 0);
            let traj = run(&world.to_mass_spring_damper().unwrap(), &cfg()).unwrap();
            let mut rec =
                ExperimentRecord::new(&format!("e2e-c{c}"), "Phase 1 end to end", world.clone());
            rec.simulation_runs
                .push(SimulationRun::from_baseline(&world, &cfg()));
            rec.validations
                .push(Validation::displacement_vs_reference(&traj).unwrap());
            let damping = Validation::damping_vs_reference(&traj).unwrap();
            assert_eq!(damping.len(), expect_damping_validations, "c={c}");
            rec.validations.extend(damping);
            let back = ExperimentRecord::from_json(&rec.to_json().unwrap()).unwrap();
            assert_eq!(back, rec, "c={c}");
            assert!(
                back.validations.iter().all(|v| v.passed),
                "c={c}: {:?}",
                back.validations
            );
        }
    }

    #[test]
    fn damping_validation_flags_a_wrong_integrator_setting() {
        // A coarse step makes the measured damping drift from the reference.
        let coarse = SimConfig {
            dt_s: 0.05,
            t_end_s: 5.0,
        };
        let traj = run(&baseline(), &coarse).unwrap();
        let v = Validation::damping_vs_reference(&traj).unwrap();
        assert_eq!(v.len(), 2);
        assert!(v.iter().any(|x| !x.passed), "{v:?}");
        let units_ok = v.iter().all(|x| x.value.unit == Unit::Dimensionless);
        assert!(units_ok);
    }

    #[test]
    fn evidence_kinds_are_separate_fields() {
        let json = full_record().to_json().unwrap();
        for key in [
            "\"predictions\"",
            "\"simulation_runs\"",
            "\"experimental_observations\"",
        ] {
            assert!(json.contains(key), "missing {key}");
        }
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["experimental_observations"].as_array().unwrap().len(), 0);
        assert_eq!(v["predictions"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn raw_output_and_normalized_observations_are_both_kept() {
        let rec = full_record();
        match &rec.simulation_runs[0].outcome {
            RunOutcome::Completed {
                raw,
                observations,
                diagnostics,
                normalized_by,
                ..
            } => {
                assert_eq!(raw.t_s.len(), 5001);
                assert_eq!(diagnostics.steps, 5000);
                assert_eq!(normalized_by, NORMALIZER_ID);
                assert!(observations.iter().any(|o| o.name == "settling_time"));
            }
            other => panic!("expected completed run, got {other:?}"),
        }
    }

    #[test]
    fn failed_runs_are_stored_as_failures() {
        let world = WorldState::from_mass_spring_damper(&baseline(), 0);
        let unstable = SimConfig {
            dt_s: 1.0,
            t_end_s: 2000.0,
        };
        let mut rec = ExperimentRecord::new("msd-unstable", "Unstable step size", world.clone());
        rec.simulation_runs
            .push(SimulationRun::from_baseline(&world, &unstable));
        match &rec.simulation_runs[0].outcome {
            RunOutcome::Failed { error } => assert!(error.contains("non-finite")),
            other => panic!("expected failure, got {other:?}"),
        }
        let back = ExperimentRecord::from_json(&rec.to_json().unwrap()).unwrap();
        assert_eq!(back, rec);
    }

    #[test]
    fn a_world_state_that_is_not_a_mass_spring_damper_is_a_failed_run() {
        let mut world = WorldState::from_mass_spring_damper(&baseline(), 0);
        world.entities.pop();
        let run = SimulationRun::from_baseline(&world, &cfg());
        assert!(matches!(run.outcome, RunOutcome::Failed { .. }));
    }

    #[test]
    fn loader_rejects_invalid_records() {
        let good = full_record();

        let mut r = good.clone();
        r.schema_version = 7;
        assert!(matches!(r.validate(), Err(RecordError::Invalid(_))));

        let mut r = good.clone();
        r.objective = " ".to_string();
        assert!(r.validate().is_err());

        let mut r = good.clone();
        r.simulation_runs[0].world_state_version = 5;
        assert!(r.validate().is_err());

        let mut r = good.clone();
        if let RunOutcome::Completed { raw, .. } = &mut r.simulation_runs[0].outcome {
            raw.x_m.pop();
        }
        assert!(r.validate().is_err());

        let mut r = good.clone();
        r.validations[0].threshold.unit = Unit::Second;
        assert!(r.validate().is_err());

        let mut r = good.clone();
        r.experimental_observations.push(ExperimentalObservation {
            source: String::new(),
            description: "unlabelled".to_string(),
            quantities: vec![],
        });
        assert!(r.validate().is_err());

        let mut r = good;
        r.initial_world_state.schema_version = 9;
        assert!(matches!(r.validate(), Err(RecordError::World(_))));

        assert!(matches!(
            ExperimentRecord::from_json("{"),
            Err(RecordError::Json(_))
        ));
    }

    #[test]
    fn serialization_refuses_an_invalid_record() {
        let mut r = full_record();
        r.record_id.clear();
        assert!(r.to_json().is_err());
    }
}

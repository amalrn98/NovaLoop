//! The bounded Phase 2 loop: a language model proposes a damping coefficient,
//! each accepted proposal is simulated, and normalized results go back to the
//! model until the settling-time target is met or the iteration limit is hit.
//!
//! The orchestrator is the only place where model output can reach the
//! simulator, and it always goes through strict parsing, validation and a
//! versioned world-state update first. Every request is recorded, including
//! failed, unparseable and rejected ones, with the model's text kept verbatim.
//! The model's predictions are stored apart from simulation results.

use crate::baseline::{SimConfig, SimError};
use crate::normalize::SETTLING_BAND_REL;
use crate::proposal::{
    apply, validate, Feedback, FeedbackOutcome, GoalCheck, Limits, LlmAdapter, ParameterChange,
    Proposal, ProposalRequest,
};
use crate::record::{
    ExperimentRecord, IterationOutcome, IterationRecord, RecordError, RunOutcome, SimulationRun,
    Validation,
};
use crate::units::{Quantity, Unit};
use crate::world::WorldState;
use std::fmt;

/// Resource limit on the number of requests to the model in one run.
pub const MAX_ITERATIONS: u32 = 50;

/// The run stops after this many model errors in a row (no reply, a reply cut
/// off at the token limit, an HTTP error). A single error is recorded, reported
/// back to the model, and the run continues.
pub const MAX_CONSECUTIVE_MODEL_ERRORS: u32 = 2;

/// Name of the settling-time observation produced by the normalizer.
const SETTLING_TIME: &str = "settling_time";

/// Runs one world state through a simulator and stores the outcome.
pub trait Simulator {
    fn simulate(&self, world: &WorldState, config: &SimConfig) -> SimulationRun;
}

/// Called after every simulated iteration, before the next request. A world
/// model can follow the loop step by step this way. An `Err` stops the run;
/// the record keeps everything up to that point and names the reason.
pub trait StepHook {
    fn on_simulated(&mut self, step: &SimulatedStep<'_>) -> Result<(), String>;
}

/// What a [`StepHook`] sees for one simulated iteration.
#[derive(Debug, Clone, Copy)]
pub struct SimulatedStep<'a> {
    pub record_id: &'a str,
    pub iteration: u32,
    pub model_name: &'a str,
    /// The accepted world state that was simulated.
    pub world_state: &'a WorldState,
    /// Index of the run in `ExperimentRecord::simulation_runs`.
    pub simulation_run_index: usize,
    pub run: &'a SimulationRun,
}

/// A [`StepHook`] that does nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoHook;

impl StepHook for NoHook {
    fn on_simulated(&mut self, _step: &SimulatedStep<'_>) -> Result<(), String> {
        Ok(())
    }
}

/// The RK4 baseline as a [`Simulator`].
#[derive(Debug, Clone, Copy, Default)]
pub struct BaselineSimulator;

impl Simulator for BaselineSimulator {
    fn simulate(&self, world: &WorldState, config: &SimConfig) -> SimulationRun {
        SimulationRun::from_baseline(world, config)
    }
}

/// The task: choose damping so that the settling time reaches a target.
#[derive(Debug, Clone, PartialEq)]
pub struct SettlingTask {
    pub target_settling_time_s: f64,
    /// Accepted relative error of the settling time, in (0, 1).
    pub tolerance_rel: f64,
    pub max_iterations: u32,
    /// Simulation settings. `t_end_s` must be long enough for the response to settle.
    pub sim: SimConfig,
    pub limits: Limits,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TaskError {
    InvalidTask(&'static str),
    Sim(SimError),
    Record(RecordError),
}

impl fmt::Display for TaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskError::InvalidTask(m) => write!(f, "invalid task: {m}"),
            TaskError::Sim(e) => write!(f, "{e}"),
            TaskError::Record(e) => write!(f, "{e:?}"),
        }
    }
}

impl std::error::Error for TaskError {}

impl SettlingTask {
    pub fn check(&self) -> Result<(), TaskError> {
        let t = self.target_settling_time_s;
        if !t.is_finite() || t <= 0.0 {
            return Err(TaskError::InvalidTask("target must be finite and > 0"));
        }
        if !(self.tolerance_rel.is_finite() && self.tolerance_rel > 0.0 && self.tolerance_rel < 1.0)
        {
            return Err(TaskError::InvalidTask("tolerance must be in (0, 1)"));
        }
        if self.max_iterations == 0 || self.max_iterations > MAX_ITERATIONS {
            return Err(TaskError::InvalidTask(
                "max_iterations must be 1 to MAX_ITERATIONS",
            ));
        }
        if self.sim.t_end_s <= t {
            return Err(TaskError::InvalidTask(
                "simulation must run longer than the target",
            ));
        }
        self.sim.steps().map_err(TaskError::Sim)?;
        Ok(())
    }

    /// The objective text given to the model and stored in the record.
    pub fn objective(&self) -> String {
        format!(
            "Choose the damping coefficient so that the response settles in {} s, within {} percent. \
Settling time is the first time after which the displacement stays within {} percent of the \
initial displacement. Change only what the limits allow. Each reply is checked, simulated, and \
the observed values are returned to you. Each feedback entry names the change that was \
simulated (`applied`), how the result compares with the target (`goal`), and whether the same \
system was already simulated (`repeat_of_iteration`). Use all earlier entries, not only the last.",
            self.target_settling_time_s,
            self.tolerance_rel * 100.0,
            SETTLING_BAND_REL * 100.0
        )
    }
}

fn settling_time(run: &SimulationRun) -> Option<Quantity> {
    match &run.outcome {
        RunOutcome::Completed { observations, .. } => observations
            .iter()
            .find(|o| o.name == SETTLING_TIME)
            .map(|o| o.quantity),
        RunOutcome::Failed { .. } => None,
    }
}

/// The iteration that already simulated an identical system, if any.
fn earlier_identical(record: &ExperimentRecord, next: &WorldState) -> Option<u32> {
    let sys = next.to_mass_spring_damper().ok()?;
    record.iterations.iter().find_map(|it| match &it.outcome {
        IterationOutcome::Simulated {
            world_state_version,
            ..
        } => record
            .world_states
            .iter()
            .find(|w| w.state_version == *world_state_version)
            .and_then(|w| w.to_mass_spring_damper().ok())
            .filter(|s| *s == sys)
            .map(|_| it.iteration),
        _ => None,
    })
}

/// Run the loop and return the complete record. A failure of the model or the
/// simulator ends or continues the run as described in the record; only an
/// invalid task or an inconsistent record is an `Err`.
pub fn run_settling_task(
    llm: &mut dyn LlmAdapter,
    simulator: &dyn Simulator,
    initial: WorldState,
    task: &SettlingTask,
    record_id: &str,
) -> Result<ExperimentRecord, TaskError> {
    run_settling_task_with_hook(llm, simulator, initial, task, record_id, &mut NoHook)
}

/// [`run_settling_task`] with a hook called after every simulated iteration.
/// If the hook refuses a step, the run stops there and the stopping reason
/// says why; the step itself stays in the record.
pub fn run_settling_task_with_hook(
    llm: &mut dyn LlmAdapter,
    simulator: &dyn Simulator,
    initial: WorldState,
    task: &SettlingTask,
    record_id: &str,
    hook: &mut dyn StepHook,
) -> Result<ExperimentRecord, TaskError> {
    task.check()?;
    let objective = task.objective();
    let mut record = ExperimentRecord::new(record_id, &objective, initial.clone());
    let mut current = initial;
    let mut feedback: Vec<Feedback> = vec![];
    let mut last_error: Option<f64> = None;
    let mut consecutive_model_errors = 0u32;

    for i in 1..=task.max_iterations {
        let request = ProposalRequest {
            objective: objective.clone(),
            world_state: current.clone(),
            limits: task.limits.clone(),
            feedback: feedback.clone(),
        };
        let raw = llm.propose(&request);
        let model = llm.model_info();

        let raw = match raw {
            Ok(text) => {
                consecutive_model_errors = 0;
                text
            }
            Err(e) => {
                record.iterations.push(IterationRecord {
                    iteration: i,
                    model,
                    raw_output: None,
                    outcome: IterationOutcome::ModelError {
                        error: e.to_string(),
                    },
                });
                consecutive_model_errors += 1;
                if consecutive_model_errors >= MAX_CONSECUTIVE_MODEL_ERRORS {
                    record.stopping_reason = Some(format!(
                        "model error at iteration {i} ({consecutive_model_errors} in a row): {e}"
                    ));
                    break;
                }
                feedback.push(Feedback {
                    iteration: i,
                    outcome: FeedbackOutcome::ModelError {
                        error: e.to_string(),
                    },
                });
                continue;
            }
        };

        let mut reject = |reasons: Vec<String>,
                          proposed: Vec<ParameterChange>,
                          unparseable: bool,
                          record: &mut ExperimentRecord| {
            let outcome = if unparseable {
                IterationOutcome::Unparseable {
                    error: reasons.join("; "),
                }
            } else {
                IterationOutcome::Rejected {
                    reasons: reasons.clone(),
                }
            };
            record.iterations.push(IterationRecord {
                iteration: i,
                model: model.clone(),
                raw_output: Some(raw.clone()),
                outcome,
            });
            feedback.push(Feedback {
                iteration: i,
                outcome: FeedbackOutcome::Rejected { proposed, reasons },
            });
        };

        let proposal = match Proposal::from_model_output(&raw) {
            Ok(p) => p,
            Err(e) => {
                reject(vec![e.to_string()], vec![], true, &mut record);
                continue;
            }
        };
        let validated = match validate(proposal.clone(), &current, &task.limits) {
            Ok(v) => v,
            Err(issues) => {
                reject(
                    issues.iter().map(|x| x.to_string()).collect(),
                    proposal.changes.clone(),
                    false,
                    &mut record,
                );
                continue;
            }
        };
        let next = match apply(&validated, &current) {
            Ok(w) => w,
            Err(e) => {
                reject(
                    vec![e.to_string()],
                    proposal.changes.clone(),
                    false,
                    &mut record,
                );
                continue;
            }
        };

        let repeat_of_iteration = earlier_identical(&record, &next);
        let applied = proposal.changes.clone();
        record.predictions.push(proposal.to_prediction(&model.name));
        let prediction_index = record.predictions.len() - 1;
        record.world_states.push(next.clone());
        let run = simulator.simulate(&next, &task.sim);
        let goal = settling_time(&run).map(|observed| {
            GoalCheck::new(
                SETTLING_TIME,
                observed,
                Quantity {
                    value: task.target_settling_time_s,
                    unit: Unit::Second,
                },
                task.tolerance_rel,
            )
        });
        let rel_error = goal.as_ref().map(|g| g.relative_error);
        let target_met = rel_error.is_some_and(|e| e <= task.tolerance_rel);
        last_error = rel_error;

        feedback.push(Feedback {
            iteration: i,
            outcome: match &run.outcome {
                RunOutcome::Completed {
                    observations,
                    notes,
                    ..
                } => FeedbackOutcome::Simulated {
                    applied,
                    goal,
                    repeat_of_iteration,
                    observations: observations.clone(),
                    notes: notes.clone(),
                },
                RunOutcome::Failed { error } => FeedbackOutcome::SimulationFailed {
                    applied,
                    error: error.clone(),
                },
            },
        });
        record.simulation_runs.push(run);
        let simulation_run_index = record.simulation_runs.len() - 1;
        let hook_result = hook.on_simulated(&SimulatedStep {
            record_id,
            iteration: i,
            model_name: &model.name,
            world_state: &next,
            simulation_run_index,
            run: &record.simulation_runs[simulation_run_index],
        });
        record.iterations.push(IterationRecord {
            iteration: i,
            model,
            raw_output: Some(raw),
            outcome: IterationOutcome::Simulated {
                proposal,
                world_state_version: next.state_version,
                prediction_index,
                simulation_run_index,
                target_met,
            },
        });
        current = next;

        if let Err(reason) = hook_result {
            record.stopping_reason = Some(format!("world model refused iteration {i}: {reason}"));
            break;
        }

        if target_met {
            record.stopping_reason = Some(format!("target met at iteration {i}"));
            break;
        }
    }

    if record.stopping_reason.is_none() {
        record.stopping_reason = Some(format!(
            "iteration limit ({}) reached without meeting the target",
            task.max_iterations
        ));
    }
    if let Some(err) = last_error {
        record.validations.push(Validation {
            reference: "target settling time stated in the objective".to_string(),
            metric: "relative settling-time error of the last simulated proposal".to_string(),
            value: Quantity {
                value: err,
                unit: Unit::Dimensionless,
            },
            threshold: Quantity {
                value: task.tolerance_rel,
                unit: Unit::Dimensionless,
            },
            passed: err <= task.tolerance_rel,
            scope:
                "Compares a simulated result with the goal of the task. It does not show that the \
simulated model matches a physical system."
                    .to_string(),
        });
    }
    record.validate().map_err(TaskError::Record)?;
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proposal::{
        LlmError, ModelInfo, Parameter, ParameterChange, PredictedValue, ScriptedAdapter,
        PROPOSAL_SCHEMA_VERSION,
    };
    use crate::reference::MassSpringDamper;
    use crate::world::EntityKind;
    use std::cell::RefCell;

    fn initial() -> WorldState {
        WorldState::from_mass_spring_damper(
            &MassSpringDamper {
                mass_kg: 1.0,
                stiffness_n_per_m: 100.0,
                damping_n_s_per_m: 2.0,
                x0_m: 0.1,
                v0_m_per_s: 0.0,
            },
            1,
        )
    }

    fn task() -> SettlingTask {
        SettlingTask {
            target_settling_time_s: 1.4,
            tolerance_rel: 0.05,
            max_iterations: 10,
            sim: SimConfig {
                dt_s: 1e-3,
                t_end_s: 10.0,
            },
            limits: Limits::damping_only(),
        }
    }

    fn damper_id(w: &WorldState) -> String {
        w.entities
            .iter()
            .find(|e| matches!(e.kind, EntityKind::LinearDamper { .. }))
            .unwrap()
            .id
            .clone()
    }

    fn text_for(w: &WorldState, c: f64) -> String {
        serde_json::to_string(&Proposal {
            schema_version: PROPOSAL_SCHEMA_VERSION,
            changes: vec![ParameterChange {
                entity_id: damper_id(w),
                parameter: Parameter::Damping,
                value: c,
                unit: Unit::NewtonSecondPerMetre,
            }],
            rationale: format!("try c = {c}"),
            assumptions: vec!["linear damper".to_string()],
            predicted: vec![PredictedValue {
                name: "settling_time".to_string(),
                value: 1.4,
                unit: Unit::Second,
            }],
            reject_if: vec![],
        })
        .unwrap()
    }

    /// Not a language model. A fixed strategy that reads the feedback it is
    /// given and bisects the damping coefficient, so that the loop can be
    /// tested for traceable revision without a model.
    struct BisectionStub {
        target: f64,
        lo: f64,
        hi: f64,
        last: Option<f64>,
        w: WorldState,
    }

    impl BisectionStub {
        fn new(target: f64) -> Self {
            BisectionStub {
                target,
                lo: 0.0,
                hi: 6.0,
                last: None,
                w: initial(),
            }
        }
    }

    impl LlmAdapter for BisectionStub {
        fn model_info(&self) -> ModelInfo {
            ModelInfo {
                name: "bisection-stub".to_string(),
                version: "test".to_string(),
                settings: "not a language model".to_string(),
            }
        }
        fn propose(&mut self, req: &ProposalRequest) -> Result<String, LlmError> {
            if let (Some(c), Some(last)) = (self.last, req.feedback.last()) {
                let settled = match &last.outcome {
                    FeedbackOutcome::Simulated { observations, .. } => observations
                        .iter()
                        .find(|o| o.name == "settling_time")
                        .map(|o| o.quantity.value),
                    _ => None,
                };
                match settled {
                    Some(s) if s <= self.target => self.hi = c,
                    _ => self.lo = c,
                }
            }
            let c = (self.lo + self.hi) / 2.0;
            self.last = Some(c);
            Ok(text_for(&self.w, c))
        }
    }

    #[test]
    fn loop_revises_from_feedback_and_meets_the_target() {
        let mut llm = BisectionStub::new(1.4);
        let record =
            run_settling_task(&mut llm, &BaselineSimulator, initial(), &task(), "t1").unwrap();

        let n = record.iterations.len();
        assert!((2..=10).contains(&n), "iterations: {n}");
        assert!(record
            .iterations
            .iter()
            .all(|i| matches!(i.outcome, IterationOutcome::Simulated { .. })));
        let last = record.iterations.last().unwrap();
        assert!(matches!(
            last.outcome,
            IterationOutcome::Simulated {
                target_met: true,
                ..
            }
        ));
        assert_eq!(
            record.stopping_reason,
            Some(format!("target met at iteration {n}"))
        );

        // each proposal differs from the one before: the model revised
        let cs: Vec<f64> = record
            .iterations
            .iter()
            .map(|i| match &i.outcome {
                IterationOutcome::Simulated { proposal, .. } => proposal.changes[0].value,
                _ => unreachable!(),
            })
            .collect();
        assert!(cs.windows(2).all(|w| w[0] != w[1]), "{cs:?}");

        // predictions, simulations and world states line up and stay separate
        assert_eq!(record.predictions.len(), n);
        assert_eq!(record.simulation_runs.len(), n);
        assert_eq!(record.world_states.len(), n);
        assert_eq!(record.world_states[0].parent_state_version, Some(1));
        assert_eq!(record.world_states[n - 1].state_version, 1 + n as u64);
        assert!(record.experimental_observations.is_empty());
        assert!(record
            .predictions
            .iter()
            .all(|p| p.made_by == "bisection-stub"));

        assert_eq!(record.validations.len(), 1);
        assert!(record.validations[0].passed);

        // the final state really has the last proposed damping
        let final_sys = record.world_states[n - 1].to_mass_spring_damper().unwrap();
        assert_eq!(final_sys.damping_n_s_per_m, *cs.last().unwrap());

        // survives a JSON round trip
        let json = record.to_json().unwrap();
        assert_eq!(ExperimentRecord::from_json(&json).unwrap(), record);
    }

    #[test]
    fn bad_replies_are_recorded_and_reported_back_to_the_model() {
        struct Capture {
            inner: ScriptedAdapter,
            seen: RefCell<Vec<usize>>,
            last_feedback: RefCell<Vec<Feedback>>,
        }
        impl LlmAdapter for Capture {
            fn model_info(&self) -> ModelInfo {
                self.inner.model_info()
            }
            fn propose(&mut self, r: &ProposalRequest) -> Result<String, LlmError> {
                self.seen.borrow_mut().push(r.feedback.len());
                *self.last_feedback.borrow_mut() = r.feedback.clone();
                self.inner.propose(r)
            }
        }
        let w = initial();
        let garbage = "  Sure! Here you go: {\"oops\": 1}  ".to_string();
        let mut llm = Capture {
            inner: ScriptedAdapter::new(vec![
                garbage.clone(),
                text_for(&w, 500.0),
                text_for(&w, 5.25),
            ]),
            seen: RefCell::new(vec![]),
            last_feedback: RefCell::new(vec![]),
        };
        let record =
            run_settling_task(&mut llm, &BaselineSimulator, initial(), &task(), "t2").unwrap();

        assert_eq!(*llm.seen.borrow(), vec![0, 1, 2]);
        assert!(matches!(
            record.iterations[0].outcome,
            IterationOutcome::Unparseable { .. }
        ));
        assert_eq!(
            record.iterations[0].raw_output.as_deref(),
            Some(garbage.as_str())
        );
        match &record.iterations[1].outcome {
            IterationOutcome::Rejected { reasons } => {
                assert!(reasons.iter().any(|r| r.contains("outside")), "{reasons:?}")
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            record.iterations[2].outcome,
            IterationOutcome::Simulated { .. }
        ));
        // rejected proposals create no world state, prediction or run
        assert_eq!(record.world_states.len(), 1);
        assert_eq!(record.predictions.len(), 1);
        assert_eq!(record.simulation_runs.len(), 1);
        let fb = llm.last_feedback.borrow();
        assert!(matches!(fb[0].outcome, FeedbackOutcome::Rejected { .. }));
        assert!(matches!(fb[1].outcome, FeedbackOutcome::Rejected { .. }));
        record.to_json().unwrap();
    }

    /// Replies from a script, where `None` is a model error.
    struct Flaky {
        script: std::collections::VecDeque<Option<String>>,
        requests: Vec<ProposalRequest>,
    }

    impl Flaky {
        fn new(script: Vec<Option<String>>) -> Flaky {
            Flaky {
                script: script.into(),
                requests: vec![],
            }
        }
    }

    impl LlmAdapter for Flaky {
        fn model_info(&self) -> ModelInfo {
            ModelInfo {
                name: "flaky".to_string(),
                version: "test".to_string(),
                settings: "scripted".to_string(),
            }
        }
        fn propose(&mut self, r: &ProposalRequest) -> Result<String, LlmError> {
            self.requests.push(r.clone());
            match self.script.pop_front() {
                Some(Some(text)) => Ok(text),
                _ => Err(LlmError("reply was cut off".to_string())),
            }
        }
    }

    #[test]
    fn one_model_error_is_reported_back_and_the_run_continues() {
        let w = initial();
        let mut llm = Flaky::new(vec![
            Some(text_for(&w, 3.0)),
            None,
            Some(text_for(&w, 5.25)),
        ]);
        let record =
            run_settling_task(&mut llm, &BaselineSimulator, initial(), &task(), "t3").unwrap();
        assert_eq!(record.iterations.len(), 3);
        assert!(matches!(
            record.iterations[1].outcome,
            IterationOutcome::ModelError { .. }
        ));
        assert!(record.iterations[1].raw_output.is_none());
        assert_eq!(
            record.stopping_reason.as_deref(),
            Some("target met at iteration 3")
        );
        // the third request told the model about the failed second one
        let fb = &llm.requests[2].feedback;
        assert_eq!(fb.len(), 2);
        assert_eq!(fb[1].iteration, 2);
        match &fb[1].outcome {
            FeedbackOutcome::ModelError { error } => assert!(error.contains("cut off")),
            other => panic!("{other:?}"),
        }
        record.to_json().unwrap();
    }

    #[test]
    fn consecutive_model_errors_end_the_run_and_keep_what_happened() {
        let w = initial();
        let mut llm = Flaky::new(vec![Some(text_for(&w, 3.0)), None, None, None]);
        let record =
            run_settling_task(&mut llm, &BaselineSimulator, initial(), &task(), "t3b").unwrap();
        let n = 1 + MAX_CONSECUTIVE_MODEL_ERRORS as usize;
        assert_eq!(record.iterations.len(), n);
        assert!(record.iterations[1..]
            .iter()
            .all(|i| matches!(i.outcome, IterationOutcome::ModelError { .. })));
        let reason = record.stopping_reason.clone().unwrap();
        assert!(
            reason.contains(&format!("model error at iteration {n}")),
            "{reason}"
        );
        assert!(reason.contains("in a row"), "{reason}");
        assert_eq!(record.simulation_runs.len(), 1);
        // the last simulated result is still validated against the target
        assert_eq!(record.validations.len(), 1);
        assert_eq!(llm.requests.len(), n);
    }

    #[test]
    fn feedback_names_the_simulated_change_the_goal_and_repeats() {
        let w = initial();
        let damper = damper_id(&w);
        // 2.0 is the initial damping, so the first proposal repeats nothing
        // that was simulated; the third repeats the first.
        let mut llm = Flaky::new(vec![
            Some(text_for(&w, 3.0)),
            Some(text_for(&w, 40.0)),
            Some(text_for(&w, 3.0)),
            Some(text_for(&w, 900.0)),
            Some(text_for(&w, 5.25)),
        ]);
        let record =
            run_settling_task(&mut llm, &BaselineSimulator, initial(), &task(), "t7").unwrap();
        assert_eq!(record.iterations.len(), 5);
        let fb = &llm.requests[4].feedback;
        assert_eq!(fb.len(), 4);

        let sim = |k: usize| match &fb[k].outcome {
            FeedbackOutcome::Simulated {
                applied,
                goal,
                repeat_of_iteration,
                observations,
                ..
            } => (
                applied.clone(),
                goal.clone().unwrap(),
                *repeat_of_iteration,
                observations.clone(),
            ),
            other => panic!("{other:?}"),
        };

        // c = 3: underdamped, settles too slowly
        let (applied, goal, repeat, obs) = sim(0);
        assert_eq!(applied.len(), 1);
        assert_eq!(applied[0].entity_id, damper);
        assert_eq!(applied[0].value, 3.0);
        assert_eq!(goal.observation, "settling_time");
        assert_eq!(goal.status, crate::proposal::GoalStatus::AboveTarget);
        assert_eq!(goal.target.value, 1.4);
        assert_eq!(goal.target.unit, Unit::Second);
        let observed = obs.iter().find(|o| o.name == "settling_time").unwrap();
        assert_eq!(goal.observed, observed.quantity);
        assert!((goal.relative_error - (goal.observed.value - 1.4).abs() / 1.4).abs() < 1e-12);
        assert_eq!(repeat, None);

        // c = 40: overdamped, about 1.49 s, just above the tolerance band
        let (applied, goal, repeat, _) = sim(1);
        assert_eq!(applied[0].value, 40.0);
        assert_eq!(goal.status, crate::proposal::GoalStatus::AboveTarget);
        assert_eq!(repeat, None);

        // c = 3 again: flagged as a repeat of iteration 1, same result
        let (applied, goal3, repeat, _) = sim(2);
        assert_eq!(applied[0].value, 3.0);
        assert_eq!(repeat, Some(1));
        assert_eq!(goal3, sim(0).1);

        // out of range: rejected, and the rejected change is reported
        match &fb[3].outcome {
            FeedbackOutcome::Rejected { proposed, reasons } => {
                assert_eq!(proposed.len(), 1);
                assert_eq!(proposed[0].value, 900.0);
                assert!(!reasons.is_empty());
            }
            other => panic!("{other:?}"),
        }

        // the reference value meets the goal
        assert!(matches!(
            record.iterations[4].outcome,
            IterationOutcome::Simulated {
                target_met: true,
                ..
            }
        ));

        // the request the model sees carries these fields as JSON
        let json = serde_json::to_value(&llm.requests[4]).unwrap();
        let first = &json["feedback"][0]["outcome"];
        assert_eq!(first["status"], "Simulated");
        assert_eq!(first["applied"][0]["value"], 3.0);
        assert_eq!(first["goal"]["status"], "above_target");
        assert!(first.get("repeat_of_iteration").is_none());
        assert_eq!(json["feedback"][2]["outcome"]["repeat_of_iteration"], 1);
        assert_eq!(
            json["feedback"][3]["outcome"]["proposed"][0]["value"],
            900.0
        );
    }

    #[test]
    fn goal_check_classifies_against_the_tolerance() {
        use crate::proposal::GoalStatus;
        let q = |v: f64| Quantity {
            value: v,
            unit: Unit::Second,
        };
        let check = |v: f64| GoalCheck::new("settling_time", q(v), q(1.4), 0.05).status;
        assert_eq!(check(1.4), GoalStatus::Met);
        assert_eq!(check(1.4 * 1.049), GoalStatus::Met);
        assert_eq!(check(1.4 * 0.951), GoalStatus::Met);
        assert_eq!(check(1.488), GoalStatus::AboveTarget);
        assert_eq!(check(0.808), GoalStatus::BelowTarget);
    }

    #[test]
    fn iteration_limit_stops_the_run_and_the_validation_fails() {
        let w = initial();
        let mut t = task();
        t.max_iterations = 3;
        let mut llm = ScriptedAdapter::new((0..3).map(|_| text_for(&w, 2.0)));
        let record = run_settling_task(&mut llm, &BaselineSimulator, initial(), &t, "t4").unwrap();
        assert_eq!(record.iterations.len(), 3);
        assert!(record
            .stopping_reason
            .unwrap()
            .contains("iteration limit (3)"));
        assert_eq!(record.validations.len(), 1);
        assert!(!record.validations[0].passed);
        assert!(record.iterations.iter().all(|i| matches!(
            i.outcome,
            IterationOutcome::Simulated {
                target_met: false,
                ..
            }
        )));
    }

    #[test]
    fn simulation_failure_is_reported_to_the_model_and_the_run_continues() {
        struct FailsFirst(RefCell<u32>);
        impl Simulator for FailsFirst {
            fn simulate(&self, world: &WorldState, config: &SimConfig) -> SimulationRun {
                let mut n = self.0.borrow_mut();
                *n += 1;
                if *n == 1 {
                    let mut r = SimulationRun::from_baseline(world, config);
                    r.outcome = RunOutcome::Failed {
                        error: "solver blew up".to_string(),
                    };
                    r
                } else {
                    SimulationRun::from_baseline(world, config)
                }
            }
        }
        let w = initial();
        let mut llm = ScriptedAdapter::new(vec![text_for(&w, 3.0), text_for(&w, 5.25)]);
        let record = run_settling_task(
            &mut llm,
            &FailsFirst(RefCell::new(0)),
            initial(),
            &task(),
            "t5",
        )
        .unwrap();
        assert!(matches!(
            record.simulation_runs[0].outcome,
            RunOutcome::Failed { .. }
        ));
        assert!(matches!(
            record.iterations[0].outcome,
            IterationOutcome::Simulated {
                target_met: false,
                ..
            }
        ));
        assert!(record.iterations.len() >= 2);
    }

    #[test]
    fn a_refusing_hook_stops_the_run_and_keeps_the_step() {
        struct RefuseSecond;
        impl StepHook for RefuseSecond {
            fn on_simulated(&mut self, step: &SimulatedStep<'_>) -> Result<(), String> {
                if step.iteration == 2 {
                    Err("test refusal".to_string())
                } else {
                    Ok(())
                }
            }
        }
        let w = initial();
        let mut llm = ScriptedAdapter::new(vec![
            text_for(&w, 3.0),
            text_for(&w, 4.0),
            text_for(&w, 5.25),
        ]);
        let record = run_settling_task_with_hook(
            &mut llm,
            &BaselineSimulator,
            w,
            &task(),
            "hook",
            &mut RefuseSecond,
        )
        .unwrap();
        assert_eq!(record.iterations.len(), 2);
        assert_eq!(record.simulation_runs.len(), 2);
        let reason = record.stopping_reason.as_deref().unwrap();
        assert!(reason.contains("refused iteration 2"), "{reason}");
        assert!(reason.contains("test refusal"), "{reason}");
    }

    #[test]
    fn invalid_tasks_are_refused() {
        let mut llm = ScriptedAdapter::new(vec![]);
        for bad in [
            SettlingTask {
                target_settling_time_s: 0.0,
                ..task()
            },
            SettlingTask {
                target_settling_time_s: f64::NAN,
                ..task()
            },
            SettlingTask {
                tolerance_rel: 0.0,
                ..task()
            },
            SettlingTask {
                tolerance_rel: 1.0,
                ..task()
            },
            SettlingTask {
                max_iterations: 0,
                ..task()
            },
            SettlingTask {
                max_iterations: MAX_ITERATIONS + 1,
                ..task()
            },
            SettlingTask {
                sim: SimConfig {
                    dt_s: 1e-3,
                    t_end_s: 1.0,
                },
                ..task()
            },
        ] {
            assert!(
                matches!(
                    run_settling_task(&mut llm, &BaselineSimulator, initial(), &bad, "x"),
                    Err(TaskError::InvalidTask(_))
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn records_without_iterations_still_load_and_bad_references_do_not() {
        let rec = ExperimentRecord::new("old", "objective", initial());
        let mut v: serde_json::Value = serde_json::from_str(&rec.to_json().unwrap()).unwrap();
        v.as_object_mut().unwrap().remove("world_states");
        v.as_object_mut().unwrap().remove("iterations");
        assert!(ExperimentRecord::from_json(&v.to_string()).is_ok());

        let mut llm = BisectionStub::new(1.4);
        let good =
            run_settling_task(&mut llm, &BaselineSimulator, initial(), &task(), "t6").unwrap();
        let mut bad = good.clone();
        if let IterationOutcome::Simulated {
            simulation_run_index,
            ..
        } = &mut bad.iterations[0].outcome
        {
            *simulation_run_index = 99;
        }
        assert!(bad.validate().is_err());
        let mut bad = good.clone();
        bad.iterations[0].iteration = 7;
        assert!(bad.validate().is_err());
        let mut bad = good.clone();
        bad.world_states[0].parent_state_version = Some(42);
        assert!(bad.validate().is_err());
        let mut bad = good;
        bad.simulation_runs[0].world_state_version = 99;
        assert!(bad.validate().is_err());
    }
}

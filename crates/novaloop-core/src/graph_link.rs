//! Links the Phase 2 experiment record to the Phase 3 world graph.
//!
//! The loop in [`crate::orchestrator`] works on the Phase 1 world state and
//! writes a complete [`ExperimentRecord`]. [`replay_into_graph`] rebuilds the
//! same history in a [`GraphHistory`]: each accepted proposal becomes an
//! asserted parameter change, and the simulation result of that state is
//! recorded as simulated observations, with the run named in the provenance.
//! After every step the graph is checked against the world state the record
//! stored for that version, so the two representations cannot drift apart
//! without an error.
//!
//! Requests that failed, could not be parsed or were rejected changed no
//! state and add no graph version; they stay visible in the record.

use crate::graph::{
    apply, observation_transitions, GraphConversionError, GraphHistory, GraphIssue, ObservationMap,
    Provenance, Schema, Transition, WorldGraph,
};
use crate::orchestrator::{run_settling_task, SettlingTask, Simulator, TaskError};
use crate::proposal::LlmAdapter;
use crate::record::{ExperimentRecord, IterationOutcome, RunOutcome};
use crate::units::{Quantity, Unit};
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum ReplayError {
    /// The starting graph is not the system the record started from.
    InitialMismatch(String),
    /// A record index or world-state version does not exist.
    BrokenRecord(String),
    /// The graph rejected a change, or no longer matches the record.
    Graph(Vec<GraphIssue>),
    /// After a step the graph's parameters differ from the record's world state.
    Diverged { iteration: u32, detail: String },
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplayError::InitialMismatch(s) => write!(f, "initial graph and record differ: {s}"),
            ReplayError::BrokenRecord(s) => write!(f, "inconsistent record: {s}"),
            ReplayError::Graph(issues) => {
                write!(f, "graph rejected the replay: ")?;
                for (i, issue) in issues.iter().enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{issue}")?;
                }
                Ok(())
            }
            ReplayError::Diverged { iteration, detail } => {
                write!(
                    f,
                    "graph and record diverge at iteration {iteration}: {detail}"
                )
            }
        }
    }
}

impl std::error::Error for ReplayError {}

fn set(entity: &str, property: &str, value: f64, unit: Unit, source: &str) -> Transition {
    Transition::SetProperty {
        entity: entity.to_string(),
        property: property.to_string(),
        value: Quantity { value, unit },
        provenance: Provenance::Asserted {
            source: source.to_string(),
        },
        sigma: None,
    }
}

/// Rebuild the record's history as graph versions. `initial` must describe the
/// same system as the record's initial world state.
pub fn replay_into_graph(
    initial: &WorldGraph,
    schema: &Schema,
    record: &ExperimentRecord,
) -> Result<GraphHistory, ReplayError> {
    let start = initial
        .to_mass_spring_damper()
        .map_err(|e| ReplayError::InitialMismatch(e.to_string()))?;
    let recorded = record
        .initial_world_state
        .to_mass_spring_damper()
        .map_err(|e| ReplayError::BrokenRecord(e.to_string()))?;
    if start != recorded {
        return Err(ReplayError::InitialMismatch(format!(
            "graph has {start:?}, record has {recorded:?}"
        )));
    }
    let map = ObservationMap::mass_spring_damper();
    let mut history = GraphHistory::new(initial.clone(), schema).map_err(ReplayError::Graph)?;
    for it in &record.iterations {
        let IterationOutcome::Simulated {
            world_state_version,
            simulation_run_index,
            ..
        } = &it.outcome
        else {
            continue;
        };
        let state = record
            .world_states
            .iter()
            .find(|w| w.state_version == *world_state_version)
            .ok_or_else(|| {
                ReplayError::BrokenRecord(format!(
                    "no world state with version {world_state_version}"
                ))
            })?;
        let system = state
            .to_mass_spring_damper()
            .map_err(|e| ReplayError::BrokenRecord(e.to_string()))?;
        let run = record
            .simulation_runs
            .get(*simulation_run_index)
            .ok_or_else(|| {
                ReplayError::BrokenRecord(format!("no simulation run {simulation_run_index}"))
            })?;
        let source = format!("{} iteration {}", it.model.name, it.iteration);
        let current = history.current();
        let mut transitions = Vec::new();
        // Only parameters that changed are written, so the history shows real changes.
        let wanted = [
            ("mass", "mass", system.mass_kg, Unit::Kilogram),
            (
                "spring",
                "stiffness",
                system.stiffness_n_per_m,
                Unit::NewtonPerMetre,
            ),
            (
                "damper",
                "damping",
                system.damping_n_s_per_m,
                Unit::NewtonSecondPerMetre,
            ),
            ("mass", "displacement", system.x0_m, Unit::Metre),
            ("mass", "velocity", system.v0_m_per_s, Unit::MetrePerSecond),
        ];
        for (entity, property, value, unit) in wanted {
            if current.value(entity, property, unit) != Some(value) {
                transitions.push(set(entity, property, value, unit, &source));
            }
        }
        if let RunOutcome::Completed { observations, .. } = &run.outcome {
            let prov = Provenance::Simulated {
                run_id: format!("{}/run-{}", record.record_id, simulation_run_index),
            };
            transitions.extend(observation_transitions(&map, observations, &prov, None).0);
        }
        // Changes first, so results are recorded against the new parameters. They
        // go into one version; a parameter change alone would leave stale results.
        let next = apply(current, schema, &transitions).map_err(ReplayError::Graph)?;
        let graph_system = next
            .to_mass_spring_damper()
            .map_err(|e| ReplayError::Diverged {
                iteration: it.iteration,
                detail: e.to_string(),
            })?;
        if graph_system != system {
            return Err(ReplayError::Diverged {
                iteration: it.iteration,
                detail: format!("graph has {graph_system:?}, record has {system:?}"),
            });
        }
        history
            .commit(schema, transitions)
            .map_err(ReplayError::Graph)?;
    }
    Ok(history)
}

/// Failure of [`run_settling_task_on_graph`].
#[derive(Debug, Clone, PartialEq)]
pub enum GraphTaskError {
    /// The starting graph could not be turned into a world state.
    Graph(GraphConversionError),
    Task(TaskError),
    /// The finished record does not match the graph history built from it.
    Replay(ReplayError),
}

impl fmt::Display for GraphTaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GraphTaskError::Graph(e) => write!(f, "{e}"),
            GraphTaskError::Task(e) => write!(f, "{e}"),
            GraphTaskError::Replay(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for GraphTaskError {}

/// Run the settling-time loop starting from a world graph and return the
/// record together with the graph history it produced. The history is built
/// from the finished record and checked against it, so a successful return
/// means the graph and the record agree at every accepted step. The loop
/// itself still runs on the Phase 1 world state.
pub fn run_settling_task_on_graph(
    llm: &mut dyn LlmAdapter,
    simulator: &dyn Simulator,
    initial: &WorldGraph,
    schema: &Schema,
    task: &SettlingTask,
    record_id: &str,
) -> Result<(ExperimentRecord, GraphHistory), GraphTaskError> {
    let world = initial.to_world_state().map_err(GraphTaskError::Graph)?;
    let record =
        run_settling_task(llm, simulator, world, task, record_id).map_err(GraphTaskError::Task)?;
    let history = replay_into_graph(initial, schema, &record).map_err(GraphTaskError::Replay)?;
    Ok((record, history))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baseline::SimConfig;
    use crate::orchestrator::{run_settling_task, BaselineSimulator, SettlingTask};
    use crate::proposal::{
        Limits, Parameter, ParameterChange, PredictedValue, Proposal, ScriptedAdapter,
        PROPOSAL_SCHEMA_VERSION,
    };
    use crate::reference::MassSpringDamper;
    use crate::world::WorldState;

    fn sys() -> MassSpringDamper {
        MassSpringDamper {
            mass_kg: 1.0,
            stiffness_n_per_m: 100.0,
            damping_n_s_per_m: 2.0,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        }
    }

    fn reply(c: f64) -> String {
        serde_json::to_string(&Proposal {
            schema_version: PROPOSAL_SCHEMA_VERSION,
            changes: vec![ParameterChange {
                entity_id: "damper".into(),
                parameter: Parameter::Damping,
                value: c,
                unit: Unit::NewtonSecondPerMetre,
            }],
            rationale: format!("try c = {c}"),
            assumptions: vec![],
            predicted: vec![PredictedValue {
                name: "settling_time".into(),
                value: 1.4,
                unit: Unit::Second,
            }],
            reject_if: vec![],
        })
        .unwrap()
    }

    fn run_record() -> ExperimentRecord {
        let task = SettlingTask {
            target_settling_time_s: 1.4,
            tolerance_rel: 0.05,
            max_iterations: 10,
            sim: SimConfig {
                dt_s: 1e-3,
                t_end_s: 10.0,
            },
            limits: Limits::damping_only(),
        };
        // One unparseable reply and one over the damping limit sit between the good ones.
        let mut llm = ScriptedAdapter::new(vec![
            reply(3.0),
            "this is not json".to_string(),
            reply(500.0),
            reply(4.5),
            reply(5.25),
        ]);
        run_settling_task(
            &mut llm,
            &BaselineSimulator,
            WorldState::from_mass_spring_damper(&sys(), 1),
            &task,
            "link-test",
        )
        .unwrap()
    }

    fn graph() -> WorldGraph {
        WorldGraph::from_mass_spring_damper(&sys(), 1, "test", "baseline")
    }

    #[test]
    fn replay_matches_the_record_and_skips_failed_requests() {
        let record = run_record();
        assert_eq!(record.iterations.len(), 5);
        let s = Schema::mass_spring_damper();
        let h = replay_into_graph(&graph(), &s, &record).unwrap();
        // Three accepted proposals, one graph version each, on top of the base.
        assert_eq!(h.steps().len(), 3);
        assert_eq!(h.current().version, 4);
        let last = h.current();
        assert_eq!(
            last.value("damper", "damping", Unit::NewtonSecondPerMetre),
            Some(5.25)
        );
        let t = &last.entities["mass"].properties["settling_time"];
        assert!(
            matches!(&t.provenance, Provenance::Simulated { run_id } if run_id == "link-test/run-2")
        );
        assert!((t.quantity.value - 1.4).abs() < 0.07);
        // The parameter itself stays asserted, and names the model and iteration.
        match &last.entities["damper"].properties["damping"].provenance {
            Provenance::Asserted { source } => assert!(source.ends_with("iteration 5"), "{source}"),
            other => panic!("unexpected provenance {other:?}"),
        }
        // Every version rebuilds and every graph version matches the world state of the record.
        for ws in &record.world_states {
            let idx = ws.state_version as usize - 2;
            let g = h.at(idx as u64 + 2, &s).unwrap();
            assert_eq!(
                g.to_mass_spring_damper().unwrap(),
                ws.to_mass_spring_damper().unwrap()
            );
        }
    }

    #[test]
    fn a_graph_for_another_system_is_refused() {
        let record = run_record();
        let other = WorldGraph::from_mass_spring_damper(
            &MassSpringDamper {
                stiffness_n_per_m: 200.0,
                ..sys()
            },
            1,
            "test",
            "baseline",
        );
        assert!(matches!(
            replay_into_graph(&other, &Schema::mass_spring_damper(), &record),
            Err(ReplayError::InitialMismatch(_))
        ));
    }

    #[test]
    fn graph_in_graph_history_out() {
        let task = SettlingTask {
            target_settling_time_s: 1.4,
            tolerance_rel: 0.05,
            max_iterations: 10,
            sim: SimConfig {
                dt_s: 1e-3,
                t_end_s: 10.0,
            },
            limits: Limits::damping_only(),
        };
        let mut llm = ScriptedAdapter::new(vec![reply(4.0), reply(5.25)]);
        let (record, history) = run_settling_task_on_graph(
            &mut llm,
            &BaselineSimulator,
            &graph(),
            &Schema::mass_spring_damper(),
            &task,
            "on-graph",
        )
        .unwrap();
        assert_eq!(record.iterations.len(), 2);
        assert_eq!(history.steps().len(), 2);
        assert_eq!(
            history
                .current()
                .value("damper", "damping", Unit::NewtonSecondPerMetre),
            Some(5.25)
        );
        // An invalid starting graph is refused before any request is made.
        let mut bad = graph();
        bad.entities.remove("damper");
        let mut llm = ScriptedAdapter::new(vec![reply(4.0)]);
        assert!(matches!(
            run_settling_task_on_graph(
                &mut llm,
                &BaselineSimulator,
                &bad,
                &Schema::mass_spring_damper(),
                &task,
                "bad"
            ),
            Err(GraphTaskError::Graph(_))
        ));
    }

    #[test]
    fn a_tampered_record_is_detected() {
        let mut record = run_record();
        // Point an accepted iteration at a run index that does not exist.
        for it in &mut record.iterations {
            if let IterationOutcome::Simulated {
                simulation_run_index,
                ..
            } = &mut it.outcome
            {
                *simulation_run_index = 99;
            }
        }
        assert!(matches!(
            replay_into_graph(&graph(), &Schema::mass_spring_damper(), &record),
            Err(ReplayError::BrokenRecord(_))
        ));
        let mut record = run_record();
        record.world_states.clear();
        assert!(matches!(
            replay_into_graph(&graph(), &Schema::mass_spring_damper(), &record),
            Err(ReplayError::BrokenRecord(_))
        ));
    }
}

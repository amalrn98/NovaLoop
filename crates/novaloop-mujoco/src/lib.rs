//! MuJoCo adapter for the mass-spring-damper.
//!
//! The system is built as a single body on a slide joint along x, with the
//! joint stiffness (spring, rest position 0) and damping (damper) as the
//! physical parameters, no gravity and contacts disabled. Output is returned
//! as the same [`Trajectory`] type the RK4 baseline produces, so the same
//! comparison, normalizer and experiment records apply.
//!
//! Findings behind the design are in `docs/decisions/0002-physics-engine-selection.md`.
//! In particular, only [`Integrator::Rk4`] met the acceptance tolerances at
//! `dt = 1e-3`; the other MuJoCo integrators are first order in `dt` here.
//!
//! The adapter reports a run as a failure, not a result, if the state becomes
//! non-finite or MuJoCo raises any warning (which includes the unstable
//! states it silently resets).

use mujoco_rs::prelude::*;
use novaloop_core::baseline::{Diagnostics, Sample, SimConfig, SimError, Trajectory};
use novaloop_core::graph::ReportedProperty;
use novaloop_core::record::{EngineInfo, SimulationRun};
use novaloop_core::reference::MassSpringDamper;
use novaloop_core::units::{Quantity, Unit};
use novaloop_core::world::{WorldError, WorldState};
use std::fmt;

/// MuJoCo C library version this adapter is built and tested against.
/// `mujoco-rs` checks the linked library against this version when a model is loaded.
pub const MUJOCO_VERSION: &str = "3.17.0";

/// MuJoCo time integrator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Integrator {
    /// Fourth-order Runge-Kutta. The only option validated against the
    /// acceptance tolerances at `dt = 1e-3`. Default.
    #[default]
    Rk4,
    /// Semi-implicit Euler (MuJoCo default). First order in `dt`.
    Euler,
    ImplicitFast,
    Implicit,
}

impl Integrator {
    fn mjcf_name(self) -> &'static str {
        match self {
            Integrator::Rk4 => "RK4",
            Integrator::Euler => "Euler",
            Integrator::ImplicitFast => "implicitfast",
            Integrator::Implicit => "implicit",
        }
    }
}

/// Failure of a MuJoCo run.
#[derive(Debug, Clone, PartialEq)]
pub enum AdapterError {
    /// Invalid parameters or configuration, or a non-finite state.
    Sim(SimError),
    /// MuJoCo rejected the generated model.
    Model(String),
    /// MuJoCo raised a warning during the run (for example an unstable state).
    Warning { step: usize },
}

impl fmt::Display for AdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AdapterError::Sim(e) => write!(f, "{e}"),
            AdapterError::Model(m) => write!(f, "MuJoCo rejected the model: {m}"),
            AdapterError::Warning { step } => {
                write!(f, "MuJoCo raised a warning at step {step}")
            }
        }
    }
}

impl std::error::Error for AdapterError {}

impl From<SimError> for AdapterError {
    fn from(e: SimError) -> Self {
        AdapterError::Sim(e)
    }
}

/// The MJCF model for a system. Public so that runs can be inspected.
pub fn model_xml(system: &MassSpringDamper, dt_s: f64, integrator: Integrator) -> String {
    // `{:e}` prints the shortest string that parses back to the same f64.
    format!(
        r#"<mujoco model="mass_spring_damper">
  <option timestep="{dt:e}" integrator="{integ}" gravity="0 0 0">
    <flag contact="disable"/>
  </option>
  <worldbody>
    <body name="mass">
      <joint name="slide" type="slide" axis="1 0 0" stiffness="{k:e}" damping="{c:e}" springref="0"/>
      <geom type="sphere" size="0.05" mass="{m:e}"/>
    </body>
  </worldbody>
</mujoco>"#,
        dt = dt_s,
        integ = integrator.mjcf_name(),
        k = system.stiffness_n_per_m,
        c = system.damping_n_s_per_m,
        m = system.mass_kg,
    )
}

/// Run the mass-spring-damper in MuJoCo. Samples are taken at `i * dt`.
pub fn run(
    system: &MassSpringDamper,
    config: &SimConfig,
    integrator: Integrator,
) -> Result<Trajectory, AdapterError> {
    system.validate().map_err(SimError::Param)?;
    let n = config.steps()?;

    let model = MjModel::from_xml_string(&model_xml(system, config.dt_s, integrator))
        .map_err(|e| AdapterError::Model(e.to_string()))?;
    let mut data = MjData::new(&model);
    data.qpos_mut()[0] = system.x0_m;
    data.qvel_mut()[0] = system.v0_m_per_s;

    let mut samples = Vec::with_capacity(n + 1);
    samples.push(Sample {
        t_s: 0.0,
        x_m: system.x0_m,
        v_m_per_s: system.v0_m_per_s,
    });
    let (mut max_x, mut max_v) = (system.x0_m.abs(), system.v0_m_per_s.abs());

    for i in 1..=n {
        data.step();
        let (x, v) = (data.qpos()[0], data.qvel()[0]);
        if !x.is_finite() || !v.is_finite() {
            return Err(SimError::NonFiniteState { step: i }.into());
        }
        if data.warning().iter().any(|w| w.number > 0) {
            return Err(AdapterError::Warning { step: i });
        }
        max_x = max_x.max(x.abs());
        max_v = max_v.max(v.abs());
        samples.push(Sample {
            t_s: i as f64 * config.dt_s,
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

/// Parameter values read back from the compiled MuJoCo model, as graph
/// properties, so [`novaloop_core::graph::check_consistency`] can compare them
/// with the world graph. The initial state is not part of the compiled model,
/// so displacement and velocity are not reported.
pub fn reported_parameters(
    system: &MassSpringDamper,
    integrator: Integrator,
) -> Result<Vec<ReportedProperty>, AdapterError> {
    system.validate().map_err(SimError::Param)?;
    let model = MjModel::from_xml_string(&model_xml(system, 1e-3, integrator))
        .map_err(|e| AdapterError::Model(e.to_string()))?;
    let q = |value, unit| Quantity { value, unit };
    let rp = |entity: &str, property: &str, value| ReportedProperty {
        entity: entity.to_string(),
        property: property.to_string(),
        value,
    };
    Ok(vec![
        // Body 0 is the world; body 1 is "mass". The slide joint is joint 0 and dof 0.
        rp("mass", "mass", q(model.body_mass()[1], Unit::Kilogram)),
        rp(
            "spring",
            "stiffness",
            q(model.jnt_stiffness()[0], Unit::NewtonPerMetre),
        ),
        rp(
            "damper",
            "damping",
            q(model.dof_damping()[0], Unit::NewtonSecondPerMetre),
        ),
    ])
}

/// Engine description stored with every run.
pub fn engine_info(integrator: Integrator) -> EngineInfo {
    EngineInfo {
        name: "mujoco".to_string(),
        version: format!(
            "{MUJOCO_VERSION} (mujoco-rs 7.2.0, integrator {})",
            integrator.mjcf_name()
        ),
        description:
            "MuJoCo slide joint with joint stiffness and damping; gravity and contacts disabled"
                .to_string(),
    }
}

/// Run a world state through MuJoCo and store the outcome, including a failure.
pub fn simulation_run(
    world: &WorldState,
    config: &SimConfig,
    integrator: Integrator,
) -> SimulationRun {
    let result = match world.to_mass_spring_damper() {
        Ok(system) => run(&system, config, integrator),
        Err(WorldError::Param(p)) => Err(AdapterError::Sim(SimError::Param(p))),
        Err(e) => Err(AdapterError::Model(e.to_string())),
    };
    SimulationRun::from_result_with_engine(
        engine_info(integrator),
        world.state_version,
        *config,
        result,
    )
}

/// MuJoCo as a [`novaloop_core::orchestrator::Simulator`].
#[derive(Debug, Clone, Copy, Default)]
pub struct MujocoSimulator {
    pub integrator: Integrator,
}

impl novaloop_core::orchestrator::Simulator for MujocoSimulator {
    fn simulate(&self, world: &WorldState, config: &SimConfig) -> SimulationRun {
        simulation_run(world, config, self.integrator)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaloop_core::baseline::{compare_to_reference, SPEC_DISPLACEMENT_TOLERANCE_REL};
    use novaloop_core::orchestrator::Simulator;
    use novaloop_core::record::{ExperimentRecord, RunOutcome, Validation};

    fn system(c: f64) -> MassSpringDamper {
        MassSpringDamper {
            mass_kg: 1.0,
            stiffness_n_per_m: 100.0,
            damping_n_s_per_m: c,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        }
    }

    fn cfg(dt: f64) -> SimConfig {
        SimConfig {
            dt_s: dt,
            t_end_s: 2.0,
        }
    }

    #[test]
    fn rk4_matches_reference_in_every_damping_regime() {
        // undamped, underdamped, critical (2*sqrt(m*k) = 20), overdamped
        for c in [0.0, 2.0, 20.0, 40.0] {
            let traj = run(&system(c), &cfg(1e-3), Integrator::Rk4).unwrap();
            let err = compare_to_reference(&traj).unwrap().max_abs_x_m;
            assert!(
                err <= SPEC_DISPLACEMENT_TOLERANCE_REL * 0.1,
                "c = {c}: max displacement error {err}"
            );
        }
    }

    #[test]
    fn nonzero_initial_velocity_matches_reference() {
        let mut s = system(2.0);
        s.v0_m_per_s = -0.5;
        let traj = run(&s, &cfg(1e-3), Integrator::Rk4).unwrap();
        let err = compare_to_reference(&traj).unwrap();
        assert!(err.max_abs_x_m < 1e-6, "{err:?}");
        assert!(err.max_abs_v_m_per_s < 1e-5, "{err:?}");
    }

    #[test]
    fn mass_is_respected() {
        // m = 2 with doubled k and c has the same wn and zeta, so the
        // displacement equals the m = 1 case. A wrong mass model would not.
        let s = MassSpringDamper {
            mass_kg: 2.0,
            stiffness_n_per_m: 200.0,
            damping_n_s_per_m: 4.0,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        };
        let traj = run(&s, &cfg(1e-3), Integrator::Rk4).unwrap();
        assert!(compare_to_reference(&traj).unwrap().max_abs_x_m < 1e-6);
    }

    #[test]
    fn full_record_with_validations_round_trips() {
        let world = WorldState::from_mass_spring_damper(&system(2.0), 1);
        let config = cfg(1e-3);
        let run_record = simulation_run(&world, &config, Integrator::Rk4);
        assert!(matches!(run_record.outcome, RunOutcome::Completed { .. }));
        assert_eq!(run_record.engine.name, "mujoco");

        let traj = run(&system(2.0), &config, Integrator::Rk4).unwrap();
        let mut rec = ExperimentRecord::new("mj-1", "MuJoCo adapter check", world);
        rec.simulation_runs.push(run_record);
        rec.validations
            .push(Validation::displacement_vs_reference(&traj).unwrap());
        rec.validations
            .extend(Validation::damping_vs_reference(&traj).unwrap());
        assert!(
            rec.validations.iter().all(|v| v.passed),
            "{:?}",
            rec.validations
        );
        rec.validate().unwrap();
        let json = rec.to_json().unwrap();
        assert_eq!(ExperimentRecord::from_json(&json).unwrap(), rec);
    }

    #[test]
    fn first_order_integrators_are_not_accepted_at_dt_1e_3() {
        // Documents the finding in decision 0002: this is why RK4 is the default.
        let traj = run(&system(2.0), &cfg(1e-3), Integrator::Euler).unwrap();
        let v = Validation::displacement_vs_reference(&traj).unwrap();
        assert!(!v.passed);
    }

    #[test]
    fn runs_are_bitwise_repeatable() {
        let a = run(&system(2.0), &cfg(1e-3), Integrator::Rk4).unwrap();
        let b = run(&system(2.0), &cfg(1e-3), Integrator::Rk4).unwrap();
        assert_eq!(a.samples.len(), b.samples.len());
        for (p, q) in a.samples.iter().zip(&b.samples) {
            assert_eq!(p.x_m.to_bits(), q.x_m.to_bits());
            assert_eq!(p.v_m_per_s.to_bits(), q.v_m_per_s.to_bits());
        }
    }

    #[test]
    fn unstable_run_is_a_failure_not_a_result() {
        let mut s = system(2.0);
        s.stiffness_n_per_m = 1e9;
        let err = run(&s, &cfg(1e-2), Integrator::Rk4).unwrap_err();
        assert!(
            matches!(
                err,
                AdapterError::Warning { .. } | AdapterError::Sim(SimError::NonFiniteState { .. })
            ),
            "{err:?}"
        );
        // and it is stored as a failed run
        let world = WorldState::from_mass_spring_damper(&s, 1);
        let stored = simulation_run(&world, &cfg(1e-2), Integrator::Rk4);
        assert!(matches!(stored.outcome, RunOutcome::Failed { .. }));
    }

    #[test]
    fn invalid_parameters_and_config_are_rejected() {
        let mut s = system(2.0);
        s.mass_kg = -1.0;
        assert!(matches!(
            run(&s, &cfg(1e-3), Integrator::Rk4),
            Err(AdapterError::Sim(SimError::Param(_)))
        ));
        let bad = SimConfig {
            dt_s: 0.0,
            t_end_s: 1.0,
        };
        assert!(matches!(
            run(&system(2.0), &bad, Integrator::Rk4),
            Err(AdapterError::Sim(SimError::InvalidConfig(_)))
        ));
    }

    #[test]
    fn model_xml_round_trips_floats_exactly() {
        let mut s = system(2.0);
        s.stiffness_n_per_m = 123.456789012345;
        let xml = model_xml(&s, 1e-3, Integrator::Rk4);
        assert!(xml.contains("stiffness=\"1.23456789012345e2\""), "{xml}");
    }

    #[test]
    fn orchestrator_loop_runs_on_mujoco() {
        use novaloop_core::orchestrator::{run_settling_task, SettlingTask};
        use novaloop_core::proposal::{
            Limits, Parameter, ParameterChange, Proposal, ScriptedAdapter, PROPOSAL_SCHEMA_VERSION,
        };
        use novaloop_core::record::IterationOutcome;
        use novaloop_core::units::Unit;

        let world = WorldState::from_mass_spring_damper(&system(2.0), 1);
        let damper = world
            .entities
            .iter()
            .find(|e| {
                matches!(
                    e.kind,
                    novaloop_core::world::EntityKind::LinearDamper { .. }
                )
            })
            .unwrap()
            .id
            .clone();
        let reply = |c: f64| {
            serde_json::to_string(&Proposal {
                schema_version: PROPOSAL_SCHEMA_VERSION,
                changes: vec![ParameterChange {
                    entity_id: damper.clone(),
                    parameter: Parameter::Damping,
                    value: c,
                    unit: Unit::NewtonSecondPerMetre,
                }],
                rationale: format!("try {c}"),
                assumptions: vec![],
                predicted: vec![],
                reject_if: vec![],
            })
            .unwrap()
        };
        let task = SettlingTask {
            target_settling_time_s: 1.4,
            tolerance_rel: 0.05,
            max_iterations: 5,
            sim: SimConfig {
                dt_s: 1e-3,
                t_end_s: 10.0,
            },
            limits: Limits::damping_only(),
        };
        let mut llm = ScriptedAdapter::new(vec![reply(3.0), reply(4.5), reply(5.25)]);
        let record = run_settling_task(
            &mut llm,
            &MujocoSimulator::default(),
            world,
            &task,
            "mj-loop",
        )
        .unwrap();
        assert_eq!(record.iterations.len(), 3);
        assert!(matches!(
            record.iterations[2].outcome,
            IterationOutcome::Simulated {
                target_met: true,
                ..
            }
        ));
        assert!(record
            .simulation_runs
            .iter()
            .all(|r| r.engine.name == "mujoco"));
        assert!(record.validations[0].passed);
        let json = record.to_json().unwrap();
        assert_eq!(ExperimentRecord::from_json(&json).unwrap(), record);
    }

    #[test]
    fn world_graph_is_consistent_with_the_compiled_mujoco_model() {
        use novaloop_core::graph::{
            apply, check_consistency, Provenance, Schema, Transition, WorldGraph,
        };
        let sys = system(2.0);
        let schema = Schema::mass_spring_damper();
        let g = WorldGraph::from_mass_spring_damper(&sys, 1, "test", "mujoco");
        let reported =
            reported_parameters(&g.to_mass_spring_damper().unwrap(), Integrator::Rk4).unwrap();
        let r = check_consistency(&g, &schema, &reported, 1e-12);
        assert!(r.is_consistent(), "{r:?}");
        // Initial state is not in the compiled model, so it is listed as unchecked.
        assert!(r.unchecked.contains(&"mass.displacement".to_string()));

        // A graph edit changes what MuJoCo is built from, and the check follows.
        let g2 = apply(
            &g,
            &schema,
            &[Transition::SetProperty {
                entity: "damper".into(),
                property: "damping".into(),
                value: Quantity {
                    value: 5.25,
                    unit: Unit::NewtonSecondPerMetre,
                },
                provenance: Provenance::Asserted {
                    source: "test".into(),
                },
                sigma: None,
            }],
        )
        .unwrap();
        let reported2 =
            reported_parameters(&g2.to_mass_spring_damper().unwrap(), Integrator::Rk4).unwrap();
        assert!(check_consistency(&g2, &schema, &reported2, 1e-12).is_consistent());
        // Values read back from the old model no longer match the new graph.
        let stale = check_consistency(&g2, &schema, &reported, 1e-12);
        assert_eq!(stale.mismatches.len(), 1);
        assert_eq!(stale.mismatches[0].property, "damping");

        // The graph drives a run through the same simulator interface.
        let run = MujocoSimulator::default().simulate(&g2.to_world_state().unwrap(), &cfg(1e-3));
        assert!(
            matches!(run.outcome, RunOutcome::Completed { .. }),
            "{:?}",
            run.outcome
        );
    }

    fn graph_for(c: f64) -> novaloop_core::graph::WorldGraph {
        novaloop_core::graph::WorldGraph::from_mass_spring_damper(&system(c), 1, "test", "mujoco")
    }

    /// Phase 4 on MuJoCo: the reference problem gives the same answer as the RK4 baseline.
    #[test]
    fn design_optimizer_agrees_between_mujoco_and_the_baseline() {
        use novaloop_core::design::*;
        use novaloop_core::graph::Schema;
        use novaloop_core::orchestrator::BaselineSimulator;
        let problem = DesignProblem {
            base: graph_for(2.0),
            schema: Schema::mass_spring_damper(),
            variables: vec![DesignVariable {
                entity: "damper".into(),
                property: "damping".into(),
                unit: Unit::NewtonSecondPerMetre,
                min: 0.0,
                max: 20.0,
                scale: Scale::Linear,
            }],
            constraints: vec![Constraint {
                observation: "settling_time".into(),
                unit: Unit::Second,
                comparison: Comparison::AtMost,
                limit: 2.0,
            }],
            objective: Objective::MinimizeVariable {
                entity: "damper".into(),
                property: "damping".into(),
            },
            sim: cfg(1e-3),
        };
        let mj = problem
            .optimize_1d(&MujocoSimulator::default(), 41, 30)
            .unwrap();
        let base = problem.optimize_1d(&BaselineSimulator, 41, 30).unwrap();
        assert!(mj.best.feasible && base.best.feasible);
        assert!(
            (mj.best.values[0] - base.best.values[0]).abs() < 0.02,
            "mujoco {} vs baseline {}",
            mj.best.values[0],
            base.best.values[0]
        );
    }

    /// Phase 5 on MuJoCo: predictions match the baseline and the experiment ranking is the same.
    #[test]
    fn hypothesis_predictions_agree_between_mujoco_and_the_baseline() {
        use novaloop_core::graph::Schema;
        use novaloop_core::hypothesis::*;
        use novaloop_core::orchestrator::BaselineSimulator;
        let hyp = |id: &str, c: f64| Hypothesis {
            id: id.into(),
            statement: format!("damping is {c}"),
            assumptions: vec!["viscous damping".into()],
            settings: vec![Setting {
                entity: "damper".into(),
                property: "damping".into(),
                unit: Unit::NewtonSecondPerMetre,
                value: c,
                sigma: Some(0.1),
            }],
        };
        let exp = |id: &str, obs: &str, unit, sigma| Experiment {
            id: id.into(),
            description: "release from rest".into(),
            initial_displacement_m: Some(0.1),
            initial_velocity_m_per_s: Some(0.0),
            observable: obs.into(),
            unit,
            measurement_sigma: sigma,
        };
        let hyps = [hyp("c2", 2.0), hyp("c4", 4.0), hyp("c8", 8.0)];
        let exps = [
            exp("decrement", "log_decrement", Unit::Dimensionless, 0.02),
            exp("final_x", "final_displacement", Unit::Metre, 0.001),
        ];
        let s = Schema::mass_spring_damper();
        let g = graph_for(1.0);
        let mj = rank_experiments(
            &g,
            &s,
            &hyps,
            &exps,
            &MujocoSimulator::default(),
            &cfg(1e-3),
        )
        .unwrap();
        let bl = rank_experiments(&g, &s, &hyps, &exps, &BaselineSimulator, &cfg(1e-3)).unwrap();
        assert_eq!(mj.0[0].experiment_id, "decrement");
        assert_eq!(
            mj.0.iter().map(|x| &x.experiment_id).collect::<Vec<_>>(),
            bl.0.iter().map(|x| &x.experiment_id).collect::<Vec<_>>()
        );
        for (a, b) in mj.0[0].predictions.iter().zip(&bl.0[0].predictions) {
            assert!((a.value.value - b.value.value).abs() < 1e-3 * b.value.value.abs());
            assert!((a.sigma - b.sigma).abs() < 1e-2 * b.sigma.abs() + 1e-9);
        }
    }

    /// The record of a MuJoCo run replays into the world graph without divergence.
    #[test]
    fn mujoco_record_replays_into_the_graph() {
        use novaloop_core::graph::Schema;
        use novaloop_core::graph_link::replay_into_graph;
        use novaloop_core::orchestrator::{run_settling_task, SettlingTask};
        use novaloop_core::proposal::{
            Limits, Parameter, ParameterChange, Proposal, ScriptedAdapter, PROPOSAL_SCHEMA_VERSION,
        };
        let reply = |c: f64| {
            serde_json::to_string(&Proposal {
                schema_version: PROPOSAL_SCHEMA_VERSION,
                changes: vec![ParameterChange {
                    entity_id: "damper".into(),
                    parameter: Parameter::Damping,
                    value: c,
                    unit: Unit::NewtonSecondPerMetre,
                }],
                rationale: "try".into(),
                assumptions: vec![],
                predicted: vec![],
                reject_if: vec![],
            })
            .unwrap()
        };
        let task = SettlingTask {
            target_settling_time_s: 1.4,
            tolerance_rel: 0.05,
            max_iterations: 5,
            sim: cfg(1e-3),
            limits: Limits::damping_only(),
        };
        let mut llm = ScriptedAdapter::new(vec![reply(3.0), reply(5.25)]);
        let record = run_settling_task(
            &mut llm,
            &MujocoSimulator::default(),
            WorldState::from_mass_spring_damper(&system(2.0), 1),
            &task,
            "mj-link",
        )
        .unwrap();
        let h = replay_into_graph(&graph_for(2.0), &Schema::mass_spring_damper(), &record).unwrap();
        assert_eq!(h.steps().len(), 2);
        assert!(h.current().entities["mass"]
            .properties
            .contains_key("settling_time"));
    }
}

//! Phase 4 engineering workflow: design variables, constraints and an
//! objective over the world graph, evaluated by any [`Simulator`].
//!
//! A [`DesignProblem`] names the graph parameters that may change (with
//! bounds), the limits on simulated observations, and what to minimize,
//! maximize or hit. [`DesignProblem::evaluate`] sets the parameters in a new
//! graph version, simulates it, and reports observations, constraint margins
//! and the objective. On top of that:
//!
//! - [`DesignProblem::sweep_grid`] runs a full-factorial parameter sweep.
//! - [`rank`] and [`comparison`] order candidates by explicit metrics.
//! - [`DesignProblem::optimize_1d`] searches one variable: a grid, then a
//!   golden-section refinement around the best grid point.
//!
//! Limits of the optimizer: it does not prove a global optimum. The refinement
//! assumes the order of candidates is unimodal inside the bracket around the
//! best grid point, which settling time (a step function of damping) only
//! approximately satisfies. The result always includes every evaluation, so
//! it can be checked, and it is never worse than the grid.

use crate::baseline::SimConfig;
use crate::graph::{apply, GraphIssue, Provenance, Schema, Transition, WorldGraph};
use crate::orchestrator::Simulator;
use crate::record::RunOutcome;
use crate::units::{NamedQuantity, Quantity, Unit};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;

/// Most evaluations one sweep may request.
pub const MAX_EVALUATIONS: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    Linear,
    Log,
}

/// A graph parameter that the design may change, within bounds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignVariable {
    pub entity: String,
    pub property: String,
    pub unit: Unit,
    pub min: f64,
    pub max: f64,
    pub scale: Scale,
}

impl DesignVariable {
    pub fn label(&self) -> String {
        format!("{}.{}", self.entity, self.property)
    }

    /// Value at position `u` in [0, 1] along the variable's range and scale.
    fn at(&self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        match self.scale {
            Scale::Linear => self.min + u * (self.max - self.min),
            Scale::Log => self.min * (self.max / self.min).powf(u),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    AtMost,
    AtLeast,
}

/// A limit on a simulated observation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Constraint {
    pub observation: String,
    pub unit: Unit,
    pub comparison: Comparison,
    pub limit: f64,
}

/// What to optimize. The score is lower-is-better.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "goal", rename_all = "snake_case")]
pub enum Objective {
    Minimize {
        observation: String,
        unit: Unit,
    },
    Maximize {
        observation: String,
        unit: Unit,
    },
    /// Minimize the absolute distance to `value`.
    Target {
        observation: String,
        unit: Unit,
        value: f64,
    },
    /// Minimize one of the design variables itself, for example the smallest
    /// damper that meets the constraints. Must name a design variable.
    MinimizeVariable {
        entity: String,
        property: String,
    },
}

impl Objective {
    fn observation(&self) -> Option<(&str, Unit)> {
        match self {
            Objective::Minimize { observation, unit }
            | Objective::Maximize { observation, unit }
            | Objective::Target {
                observation, unit, ..
            } => Some((observation, *unit)),
            Objective::MinimizeVariable { .. } => None,
        }
    }

    fn score(&self, value: f64) -> f64 {
        match self {
            Objective::Minimize { .. } | Objective::MinimizeVariable { .. } => value,
            Objective::Maximize { .. } => -value,
            Objective::Target { value: t, .. } => (value - t).abs(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DesignError {
    NoVariables,
    BadBounds(String),
    DuplicateVariable(String),
    BadConstraint(String),
    BadObjective(String),
    BadConfig(&'static str),
    WrongVariableCount { expected: usize, found: usize },
    TooManyEvaluations(usize),
    GridTooSmall,
    BaseGraph(Vec<GraphIssue>),
}

impl fmt::Display for DesignError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DesignError::NoVariables => write!(f, "the problem has no design variables"),
            DesignError::BadBounds(v) => write!(f, "invalid bounds for {v}"),
            DesignError::DuplicateVariable(v) => write!(f, "variable {v} appears twice"),
            DesignError::BadConstraint(c) => write!(f, "invalid constraint on {c}"),
            DesignError::BadObjective(o) => write!(f, "invalid objective on {o}"),
            DesignError::BadConfig(why) => write!(f, "invalid setting: {why}"),
            DesignError::WrongVariableCount { expected, found } => {
                write!(f, "expected {expected} design variables, found {found}")
            }
            DesignError::TooManyEvaluations(n) => {
                write!(
                    f,
                    "{n} evaluations requested, the limit is {MAX_EVALUATIONS}"
                )
            }
            DesignError::GridTooSmall => write!(f, "each variable needs at least 2 grid points"),
            DesignError::BaseGraph(_) => write!(f, "the base graph does not validate"),
        }
    }
}

impl std::error::Error for DesignError {}

/// The result of one candidate. Lower `violation` and lower `score` are better.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evaluation {
    /// Variable values, in the order of the problem's variables.
    pub values: Vec<f64>,
    pub observations: Vec<NamedQuantity>,
    /// Per constraint: margin in the constraint's unit, positive when satisfied.
    pub margins: Vec<f64>,
    pub feasible: bool,
    /// Sum of relative constraint violations; 0 when feasible; infinite on error.
    pub violation: f64,
    /// The objective score when the objective observation exists.
    pub score: Option<f64>,
    /// Why the candidate could not be evaluated, if it could not.
    pub error: Option<String>,
}

/// Total order: less violation first, then lower score. Candidates without a
/// score come after those with one.
pub fn better(a: &Evaluation, b: &Evaluation) -> Ordering {
    a.violation
        .total_cmp(&b.violation)
        .then_with(|| match (a.score, b.score) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        })
}

#[derive(Debug, Clone, PartialEq)]
pub struct DesignProblem {
    pub base: WorldGraph,
    pub schema: Schema,
    pub variables: Vec<DesignVariable>,
    pub constraints: Vec<Constraint>,
    pub objective: Objective,
    pub sim: SimConfig,
}

impl DesignProblem {
    pub fn check(&self) -> Result<(), DesignError> {
        if self.variables.is_empty() {
            return Err(DesignError::NoVariables);
        }
        let mut seen = std::collections::BTreeSet::new();
        for v in &self.variables {
            let label = v.label();
            let ok = v.min.is_finite()
                && v.max.is_finite()
                && v.min < v.max
                && (v.scale == Scale::Linear || v.min > 0.0);
            if !ok {
                return Err(DesignError::BadBounds(label));
            }
            if !seen.insert(label.clone()) {
                return Err(DesignError::DuplicateVariable(label));
            }
        }
        for c in &self.constraints {
            if c.observation.trim().is_empty() || !c.limit.is_finite() {
                return Err(DesignError::BadConstraint(c.observation.clone()));
            }
        }
        match &self.objective {
            Objective::MinimizeVariable { entity, property } => {
                if !self
                    .variables
                    .iter()
                    .any(|v| &v.entity == entity && &v.property == property)
                {
                    return Err(DesignError::BadObjective(format!("{entity}.{property}")));
                }
            }
            other => {
                let (obs, _) = other.observation().expect("observation objective");
                let bad_target =
                    matches!(other, Objective::Target { value, .. } if !value.is_finite());
                if obs.trim().is_empty() || bad_target {
                    return Err(DesignError::BadObjective(obs.to_string()));
                }
            }
        }
        if !(self.sim.dt_s > 0.0 && self.sim.t_end_s > 0.0) {
            return Err(DesignError::BadConfig(
                "simulation dt and t_end must be positive",
            ));
        }
        let issues = self.base.validate(&self.schema);
        if !issues.is_empty() {
            return Err(DesignError::BaseGraph(issues));
        }
        Ok(())
    }

    fn failed(&self, values: &[f64], why: String) -> Evaluation {
        Evaluation {
            values: values.to_vec(),
            observations: vec![],
            margins: vec![f64::NAN; self.constraints.len()],
            feasible: false,
            violation: f64::INFINITY,
            score: None,
            error: Some(why),
        }
    }

    /// Evaluate one candidate. Never panics on bad input: a candidate that
    /// cannot be evaluated is returned as infeasible with an error message.
    pub fn evaluate(&self, simulator: &dyn Simulator, values: &[f64]) -> Evaluation {
        if values.len() != self.variables.len() {
            return self.failed(
                values,
                format!(
                    "expected {} values, got {}",
                    self.variables.len(),
                    values.len()
                ),
            );
        }
        let mut transitions = Vec::new();
        for (v, &x) in self.variables.iter().zip(values) {
            if !x.is_finite() || x < v.min || x > v.max {
                return self.failed(values, format!("{} = {x} is outside its bounds", v.label()));
            }
            transitions.push(Transition::SetProperty {
                entity: v.entity.clone(),
                property: v.property.clone(),
                value: Quantity {
                    value: x,
                    unit: v.unit,
                },
                provenance: Provenance::Asserted {
                    source: "design candidate".to_string(),
                },
                sigma: None,
            });
        }
        let graph = match apply(&self.base, &self.schema, &transitions) {
            Ok(g) => g,
            Err(issues) => {
                let text: Vec<String> = issues.iter().map(|i| i.to_string()).collect();
                return self.failed(values, text.join("; "));
            }
        };
        let world = match graph.to_world_state() {
            Ok(w) => w,
            Err(e) => return self.failed(values, e.to_string()),
        };
        let run = simulator.simulate(&world, &self.sim);
        let observations = match run.outcome {
            RunOutcome::Completed { observations, .. } => observations,
            RunOutcome::Failed { error } => {
                return self.failed(values, format!("run failed: {error}"))
            }
        };
        self.judge(values, observations)
    }

    fn judge(&self, values: &[f64], observations: Vec<NamedQuantity>) -> Evaluation {
        let find = |name: &str, unit: Unit| -> Result<f64, String> {
            let o = observations
                .iter()
                .find(|o| o.name == name)
                .ok_or_else(|| format!("observation {name:?} was not reported"))?;
            o.quantity.in_unit(unit).map_err(|e| format!("{name}: {e}"))
        };
        let mut margins = Vec::new();
        let mut violation = 0.0;
        let mut error = None;
        for c in &self.constraints {
            match find(&c.observation, c.unit) {
                Ok(x) => {
                    let margin = match c.comparison {
                        Comparison::AtMost => c.limit - x,
                        Comparison::AtLeast => x - c.limit,
                    };
                    if margin < 0.0 {
                        violation += -margin / c.limit.abs().max(f64::MIN_POSITIVE);
                    }
                    margins.push(margin);
                }
                Err(e) => {
                    margins.push(f64::NAN);
                    violation = f64::INFINITY;
                    error.get_or_insert(e);
                }
            }
        }
        let score = match (&self.objective, self.objective.observation()) {
            (Objective::MinimizeVariable { entity, property }, _) => self
                .variables
                .iter()
                .position(|v| &v.entity == entity && &v.property == property)
                .map(|i| self.objective.score(values[i])),
            (_, Some((name, unit))) => match find(name, unit) {
                Ok(x) => Some(self.objective.score(x)),
                Err(e) => {
                    violation = f64::INFINITY;
                    error.get_or_insert(e);
                    None
                }
            },
            (_, None) => None,
        };
        Evaluation {
            values: values.to_vec(),
            observations,
            margins,
            feasible: violation == 0.0,
            violation,
            score,
            error,
        }
    }

    /// Full-factorial sweep with `points[i]` points for variable `i`, evenly
    /// spaced in the variable's scale. The first variable varies slowest.
    pub fn sweep_grid(
        &self,
        simulator: &dyn Simulator,
        points: &[usize],
    ) -> Result<Vec<Evaluation>, DesignError> {
        self.check()?;
        if points.len() != self.variables.len() {
            return Err(DesignError::WrongVariableCount {
                expected: self.variables.len(),
                found: points.len(),
            });
        }
        if points.iter().any(|&p| p < 2) {
            return Err(DesignError::GridTooSmall);
        }
        let total = points
            .iter()
            .try_fold(1usize, |acc, &p| acc.checked_mul(p))
            .filter(|&n| n <= MAX_EVALUATIONS)
            .ok_or(DesignError::TooManyEvaluations(
                points.iter().fold(1usize, |a, &p| a.saturating_mul(p)),
            ))?;
        let mut out = Vec::with_capacity(total);
        for index in 0..total {
            let mut rest = index;
            let mut values = vec![0.0; points.len()];
            for i in (0..points.len()).rev() {
                let k = rest % points[i];
                rest /= points[i];
                values[i] = self.variables[i].at(k as f64 / (points[i] - 1) as f64);
            }
            out.push(self.evaluate(simulator, &values));
        }
        Ok(out)
    }

    /// Grid, then golden-section refinement, along variable `index` with the
    /// other variables fixed at `point`. Returns the grid and refinement evaluations.
    fn line_search(
        &self,
        simulator: &dyn Simulator,
        index: usize,
        point: &[f64],
        grid_points: usize,
        refine_steps: usize,
    ) -> (Vec<Evaluation>, Vec<Evaluation>) {
        let var = &self.variables[index];
        let at = |u: f64| {
            let mut v = point.to_vec();
            v[index] = var.at(u);
            v
        };
        let u_of = |i: usize| i as f64 / (grid_points - 1) as f64;
        let grid: Vec<Evaluation> = (0..grid_points)
            .map(|i| self.evaluate(simulator, &at(u_of(i))))
            .collect();
        let best_i = (0..grid.len())
            .min_by(|&a, &b| better(&grid[a], &grid[b]))
            .expect("grid is not empty");
        let (mut lo, mut hi) = (
            u_of(best_i.saturating_sub(1)),
            u_of((best_i + 1).min(grid_points - 1)),
        );
        let phi = (5f64.sqrt() - 1.0) / 2.0;
        let mut refinement: Vec<Evaluation> = Vec::new();
        let eval_u = |u: f64, store: &mut Vec<Evaluation>| -> usize {
            store.push(self.evaluate(simulator, &at(u)));
            store.len() - 1
        };
        let (mut x1, mut x2) = (hi - phi * (hi - lo), lo + phi * (hi - lo));
        let (mut i1, mut i2) = (eval_u(x1, &mut refinement), eval_u(x2, &mut refinement));
        for _ in 0..refine_steps {
            if better(&refinement[i1], &refinement[i2]) != Ordering::Greater {
                hi = x2;
                x2 = x1;
                i2 = i1;
                x1 = hi - phi * (hi - lo);
                i1 = eval_u(x1, &mut refinement);
            } else {
                lo = x1;
                x1 = x2;
                i1 = i2;
                x2 = lo + phi * (hi - lo);
                i2 = eval_u(x2, &mut refinement);
            }
        }
        (grid, refinement)
    }

    /// Coordinate search for any number of variables: starting from the middle
    /// of every range, optimize one variable at a time (grid, then
    /// golden-section) with the others fixed, and repeat for up to `cycles`
    /// passes or until a full pass changes nothing. Slower to converge than a
    /// joint method and it can stop on a ridge or a local optimum, so the notes
    /// say so and every evaluation is kept.
    pub fn optimize_coordinate(
        &self,
        simulator: &dyn Simulator,
        grid_points: usize,
        refine_steps: usize,
        cycles: usize,
    ) -> Result<Optimization, DesignError> {
        self.check()?;
        if grid_points < 3 {
            return Err(DesignError::GridTooSmall);
        }
        let per_line = grid_points + refine_steps + 2;
        let total = per_line
            .saturating_mul(self.variables.len())
            .saturating_mul(cycles.max(1));
        if total > MAX_EVALUATIONS {
            return Err(DesignError::TooManyEvaluations(total));
        }
        let mut point: Vec<f64> = self.variables.iter().map(|v| v.at(0.5)).collect();
        let mut all_grid = Vec::new();
        let mut all_refine = Vec::new();
        let mut best = self.evaluate(simulator, &point);
        let mut cycles_run = 0;
        for _ in 0..cycles.max(1) {
            cycles_run += 1;
            let before = point.clone();
            for i in 0..self.variables.len() {
                let (grid, refine) =
                    self.line_search(simulator, i, &point, grid_points, refine_steps);
                let line_best = grid
                    .iter()
                    .chain(refine.iter())
                    .min_by(|a, b| better(a, b))
                    .expect("at least one evaluation")
                    .clone();
                all_grid.extend(grid);
                all_refine.extend(refine);
                // Move only if the line found something at least as good as the current point.
                if better(&line_best, &best) != Ordering::Greater {
                    point = line_best.values.clone();
                    best = line_best;
                }
            }
            if point == before {
                break;
            }
        }
        let evaluations = 1 + all_grid.len() + all_refine.len();
        let mut notes = vec![format!(
            "Coordinate search, {cycles_run} pass(es). No proof of a global optimum; it can stop on a ridge or a local optimum."
        )];
        if !best.feasible {
            notes.push(
                "No feasible candidate was found; the best candidate has the smallest violation."
                    .to_string(),
            );
        }
        Ok(Optimization {
            best,
            grid: all_grid,
            refinement: all_refine,
            evaluations,
            notes,
        })
    }

    /// Grid search followed by golden-section refinement. Exactly one variable.
    pub fn optimize_1d(
        &self,
        simulator: &dyn Simulator,
        grid_points: usize,
        refine_steps: usize,
    ) -> Result<Optimization, DesignError> {
        self.check()?;
        if self.variables.len() != 1 {
            return Err(DesignError::WrongVariableCount {
                expected: 1,
                found: self.variables.len(),
            });
        }
        if grid_points < 3 {
            return Err(DesignError::GridTooSmall);
        }
        if grid_points + refine_steps + 2 > MAX_EVALUATIONS {
            return Err(DesignError::TooManyEvaluations(
                grid_points + refine_steps + 2,
            ));
        }
        let start = [self.variables[0].at(0.0)];
        let (grid, refinement) = self.line_search(simulator, 0, &start, grid_points, refine_steps);
        let evaluations = grid.len() + refinement.len();
        let best = grid
            .iter()
            .chain(refinement.iter())
            .min_by(|a, b| better(a, b))
            .expect("at least one evaluation")
            .clone();
        let mut notes = vec![
            "No proof of a global optimum: grid search, then golden-section refinement around the best grid point."
                .to_string(),
        ];
        if !best.feasible {
            notes.push(
                "No feasible candidate was found; the best candidate has the smallest violation."
                    .to_string(),
            );
        }
        Ok(Optimization {
            best,
            grid,
            refinement,
            evaluations,
            notes,
        })
    }
}

/// Outcome of [`DesignProblem::optimize_1d`], with every evaluation kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Optimization {
    pub best: Evaluation,
    pub grid: Vec<Evaluation>,
    pub refinement: Vec<Evaluation>,
    pub evaluations: usize,
    pub notes: Vec<String>,
}

/// Indices of `evals` from best to worst. Ties keep their input order.
pub fn rank(evals: &[Evaluation]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..evals.len()).collect();
    idx.sort_by(|&a, &b| better(&evals[a], &evals[b]));
    idx
}

/// One row of a comparison table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparisonRow {
    pub rank: usize,
    pub index: usize,
    pub values: Vec<f64>,
    pub feasible: bool,
    pub score: Option<f64>,
    /// `(constraint observation, margin)`; positive margins are satisfied.
    pub margins: Vec<(String, f64)>,
}

/// Rank candidates and list the metrics that decided the order.
pub fn comparison(problem: &DesignProblem, evals: &[Evaluation]) -> Vec<ComparisonRow> {
    rank(evals)
        .into_iter()
        .enumerate()
        .map(|(r, i)| ComparisonRow {
            rank: r + 1,
            index: i,
            values: evals[i].values.clone(),
            feasible: evals[i].feasible,
            score: evals[i].score,
            margins: problem
                .constraints
                .iter()
                .zip(&evals[i].margins)
                .map(|(c, m)| (c.observation.clone(), *m))
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrator::BaselineSimulator;
    use crate::reference::MassSpringDamper;

    fn sys() -> MassSpringDamper {
        MassSpringDamper {
            mass_kg: 1.0,
            stiffness_n_per_m: 100.0,
            damping_n_s_per_m: 2.0,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        }
    }

    fn damping_var(min: f64, max: f64) -> DesignVariable {
        DesignVariable {
            entity: "damper".into(),
            property: "damping".into(),
            unit: Unit::NewtonSecondPerMetre,
            min,
            max,
            scale: Scale::Linear,
        }
    }

    fn problem(
        vars: Vec<DesignVariable>,
        constraints: Vec<Constraint>,
        objective: Objective,
    ) -> DesignProblem {
        DesignProblem {
            base: WorldGraph::from_mass_spring_damper(&sys(), 1, "test", "baseline"),
            schema: Schema::mass_spring_damper(),
            variables: vars,
            constraints,
            objective,
            sim: SimConfig {
                dt_s: 1e-3,
                t_end_s: 10.0,
            },
        }
    }

    fn settle_at_most(t: f64) -> Constraint {
        Constraint {
            observation: "settling_time".into(),
            unit: Unit::Second,
            comparison: Comparison::AtMost,
            limit: t,
        }
    }

    fn minimize(name: &str, unit: Unit) -> Objective {
        Objective::Minimize {
            observation: name.into(),
            unit,
        }
    }

    /// Independent reference: settling time from the closed-form solution,
    /// sampled finely, with the same band and rule as the normalizer.
    fn analytic_settling(c: f64) -> Option<f64> {
        let s = MassSpringDamper {
            damping_n_s_per_m: c,
            ..sys()
        };
        let band = crate::normalize::SETTLING_BAND_REL * s.x0_m.abs();
        let dt = 5e-4;
        let n = 20_000;
        let mut last_out = None;
        for i in 0..=n {
            let (x, _) = s.state_at(i as f64 * dt).unwrap();
            if x.abs() > band {
                last_out = Some(i);
            }
        }
        match last_out {
            Some(i) if i < n => Some((i + 1) as f64 * dt),
            Some(_) => None,
            None => Some(0.0),
        }
    }

    #[test]
    fn problems_are_checked() {
        let sim = BaselineSimulator;
        let obj = minimize("settling_time", Unit::Second);
        let mut p = problem(vec![], vec![], obj.clone());
        assert_eq!(p.check(), Err(DesignError::NoVariables));
        p.variables = vec![damping_var(5.0, 1.0)];
        assert!(matches!(p.check(), Err(DesignError::BadBounds(_))));
        let mut v = damping_var(1.0, 5.0);
        v.scale = Scale::Log;
        v.min = 0.0;
        p.variables = vec![v];
        assert!(matches!(p.check(), Err(DesignError::BadBounds(_))));
        p.variables = vec![damping_var(1.0, 5.0), damping_var(1.0, 5.0)];
        assert!(matches!(p.check(), Err(DesignError::DuplicateVariable(_))));
        p.variables = vec![damping_var(1.0, 5.0)];
        p.constraints = vec![Constraint {
            limit: f64::NAN,
            ..settle_at_most(1.0)
        }];
        assert!(matches!(p.check(), Err(DesignError::BadConstraint(_))));
        p.constraints = vec![];
        assert!(p.check().is_ok());
        assert!(matches!(
            p.sweep_grid(&sim, &[1]),
            Err(DesignError::GridTooSmall)
        ));
        assert!(matches!(
            p.sweep_grid(&sim, &[2, 2]),
            Err(DesignError::WrongVariableCount { .. })
        ));
        assert!(matches!(
            p.sweep_grid(&sim, &[10_001]),
            Err(DesignError::TooManyEvaluations(_))
        ));
    }

    #[test]
    fn evaluate_reports_margins_feasibility_and_errors() {
        let p = problem(
            vec![damping_var(0.0, 20.0)],
            vec![settle_at_most(2.0)],
            minimize("settling_time", Unit::Second),
        );
        let sim = BaselineSimulator;
        let good = p.evaluate(&sim, &[5.25]);
        assert!(good.feasible && good.error.is_none());
        let t = good.score.unwrap();
        assert!((t - 1.403).abs() < 0.01, "settling {t}");
        assert!((good.margins[0] - (2.0 - t)).abs() < 1e-12);
        let slow = p.evaluate(&sim, &[2.0]);
        assert!(!slow.feasible && slow.violation > 0.0 && slow.margins[0] < 0.0);
        assert!(better(&good, &slow) == Ordering::Less);
        // Out of bounds, wrong arity and non-finite are errors, not panics.
        for bad in [vec![25.0], vec![1.0, 2.0], vec![f64::NAN]] {
            let e = p.evaluate(&sim, &bad);
            assert!(!e.feasible && e.error.is_some() && e.violation.is_infinite());
        }
        // A response that does not settle within the run has no settling time.
        let e = p.evaluate(&sim, &[0.0]);
        assert!(e.error.as_deref().unwrap().contains("settling_time"));
    }

    #[test]
    fn evaluations_use_a_new_graph_version_and_leave_the_base_alone() {
        let p = problem(
            vec![damping_var(0.0, 20.0)],
            vec![],
            minimize("settling_time", Unit::Second),
        );
        let before = p.base.clone();
        let _ = p.evaluate(&BaselineSimulator, &[5.0]);
        assert_eq!(p.base, before);
    }

    #[test]
    fn sweep_covers_the_grid_in_order_and_two_variables_multiply() {
        let stiffness = DesignVariable {
            entity: "spring".into(),
            property: "stiffness".into(),
            unit: Unit::NewtonPerMetre,
            min: 50.0,
            max: 400.0,
            scale: Scale::Log,
        };
        let p = problem(
            vec![damping_var(2.0, 10.0), stiffness],
            vec![],
            minimize("max_abs_displacement", Unit::Metre),
        );
        let ev = p.sweep_grid(&BaselineSimulator, &[3, 4]).unwrap();
        assert_eq!(ev.len(), 12);
        assert_eq!(ev[0].values, vec![2.0, 50.0]);
        assert!((ev[1].values[1] - 50.0 * 8f64.powf(1.0 / 3.0)).abs() < 1e-9);
        assert_eq!(ev[11].values, vec![10.0, 400.0]);
        assert!(ev.iter().all(|e| e.error.is_none()));
    }

    #[test]
    fn comparison_orders_feasible_first_with_explicit_margins() {
        let p = problem(
            vec![damping_var(1.0, 12.0)],
            vec![settle_at_most(2.0)],
            minimize("settling_time", Unit::Second),
        );
        let ev = p.sweep_grid(&BaselineSimulator, &[12]).unwrap();
        let table = comparison(&p, &ev);
        assert_eq!(table.len(), 12);
        let first_infeasible = table.iter().position(|r| !r.feasible).unwrap();
        assert!(table[..first_infeasible].iter().all(|r| r.feasible));
        assert!(table[first_infeasible..].iter().all(|r| !r.feasible));
        for w in table[..first_infeasible].windows(2) {
            assert!(w[0].score <= w[1].score);
        }
        assert!(table[0].margins[0].1 > 0.0 && table.last().unwrap().margins[0].1 < 0.0);
        assert_eq!(table[0].rank, 1);
    }

    /// Reference problem 1: the smallest damping coefficient that settles within 2.0 s.
    /// The reference answer comes from a fine scan of the closed-form solution.
    #[test]
    fn reference_problem_smallest_damping_that_settles_in_time() {
        let limit = 2.0;
        let p = problem(
            vec![damping_var(0.0, 20.0)],
            vec![settle_at_most(limit)],
            Objective::MinimizeVariable {
                entity: "damper".into(),
                property: "damping".into(),
            },
        );
        let opt = p.optimize_1d(&BaselineSimulator, 41, 30).unwrap();
        assert!(opt.best.feasible, "{:?}", opt.best);
        // Brute force on the closed form: the smallest c whose settling time is within the limit.
        let reference_c = (0..=2000)
            .map(|i| i as f64 * 0.01)
            .find(|&c| analytic_settling(c).is_some_and(|t| t <= limit))
            .expect("a feasible c exists");
        let found_c = opt.best.values[0];
        assert!(
            (found_c - reference_c).abs() < 0.05,
            "optimizer c = {found_c}, closed-form reference c = {reference_c}"
        );
        // The optimizer's own best point is feasible and no worse than the grid it started from.
        let grid_best = opt.grid.iter().min_by(|a, b| better(a, b)).unwrap();
        assert_ne!(better(&opt.best, grid_best), Ordering::Greater);
        assert_eq!(opt.evaluations, opt.grid.len() + opt.refinement.len());
    }

    /// Reference problem 2: minimum settling time over the damping range.
    /// Reference value from a fine scan of the closed-form solution.
    #[test]
    fn reference_problem_fastest_settling_over_the_damping_range() {
        let p = problem(
            vec![damping_var(0.5, 40.0)],
            vec![],
            minimize("settling_time", Unit::Second),
        );
        let opt = p.optimize_1d(&BaselineSimulator, 80, 40).unwrap();
        assert!(opt.best.error.is_none());
        let reference = (5..=400)
            .filter_map(|i| analytic_settling(i as f64 * 0.1))
            .fold(f64::INFINITY, f64::min);
        let found = opt.best.score.unwrap();
        assert!(
            (found - reference).abs() <= 0.02 * reference,
            "optimizer {found} s, closed-form scan {reference} s"
        );
    }

    #[test]
    fn optimizer_reports_when_nothing_is_feasible() {
        let p = problem(
            vec![damping_var(1.0, 10.0)],
            vec![settle_at_most(0.1)],
            minimize("settling_time", Unit::Second),
        );
        let opt = p.optimize_1d(&BaselineSimulator, 10, 10).unwrap();
        assert!(!opt.best.feasible);
        assert!(opt.notes.iter().any(|n| n.contains("No feasible")));
        // The least violating candidate is the one with the shortest settling time.
        let min_t = opt
            .grid
            .iter()
            .chain(&opt.refinement)
            .filter_map(|e| e.score)
            .fold(f64::INFINITY, f64::min);
        assert!((opt.best.score.unwrap() - min_t).abs() < 1e-12);
    }

    #[test]
    fn optimizer_rejects_wrong_problem_shapes() {
        let two = problem(
            vec![
                damping_var(1.0, 5.0),
                DesignVariable {
                    entity: "spring".into(),
                    property: "stiffness".into(),
                    unit: Unit::NewtonPerMetre,
                    min: 50.0,
                    max: 100.0,
                    scale: Scale::Linear,
                },
            ],
            vec![],
            minimize("settling_time", Unit::Second),
        );
        assert!(matches!(
            two.optimize_1d(&BaselineSimulator, 5, 5),
            Err(DesignError::WrongVariableCount { .. })
        ));
        let one = problem(
            vec![damping_var(1.0, 5.0)],
            vec![],
            minimize("settling_time", Unit::Second),
        );
        assert!(matches!(
            one.optimize_1d(&BaselineSimulator, 2, 5),
            Err(DesignError::GridTooSmall)
        ));
    }

    /// Reference problem 3 (two variables): pick damping and stiffness so that the logarithmic
    /// decrement is 0.5. Any point on the curve zeta = delta / sqrt(4 pi^2 + delta^2) is right,
    /// and the closed form says which curve.
    #[test]
    fn reference_problem_two_variable_target_lies_on_the_closed_form_curve() {
        let delta: f64 = 0.5;
        let zeta_star = delta / (4.0 * std::f64::consts::PI.powi(2) + delta * delta).sqrt();
        let stiffness = DesignVariable {
            entity: "spring".into(),
            property: "stiffness".into(),
            unit: Unit::NewtonPerMetre,
            min: 50.0,
            max: 400.0,
            scale: Scale::Log,
        };
        let p = problem(
            vec![damping_var(0.5, 15.0), stiffness],
            vec![],
            Objective::Target {
                observation: "log_decrement".into(),
                unit: Unit::Dimensionless,
                value: delta,
            },
        );
        let opt = p
            .optimize_coordinate(&BaselineSimulator, 15, 25, 3)
            .unwrap();
        assert!(opt.best.error.is_none(), "{:?}", opt.best);
        let (c, k) = (opt.best.values[0], opt.best.values[1]);
        let zeta = c / (2.0 * (k * 1.0f64).sqrt());
        assert!(
            (zeta - zeta_star).abs() < 0.005 * zeta_star,
            "zeta {zeta} vs closed form {zeta_star} at c = {c}, k = {k}"
        );
        assert!(opt.best.score.unwrap() < 5e-3, "score {:?}", opt.best.score);
        assert_eq!(opt.evaluations, 1 + opt.grid.len() + opt.refinement.len());
        assert!(opt.notes[0].contains("Coordinate search"));
    }

    #[test]
    fn coordinate_search_handles_one_variable_and_limits() {
        let p = problem(
            vec![damping_var(3.0, 8.0)],
            vec![settle_at_most(2.0)],
            Objective::MinimizeVariable {
                entity: "damper".into(),
                property: "damping".into(),
            },
        );
        let opt = p
            .optimize_coordinate(&BaselineSimulator, 11, 15, 2)
            .unwrap();
        assert!(opt.best.feasible);
        let one_d = p.optimize_1d(&BaselineSimulator, 11, 15).unwrap();
        assert!((opt.best.values[0] - one_d.best.values[0]).abs() < 0.1);
        assert!(matches!(
            p.optimize_coordinate(&BaselineSimulator, 2, 5, 1),
            Err(DesignError::GridTooSmall)
        ));
        assert!(matches!(
            p.optimize_coordinate(&BaselineSimulator, 100, 100, 100),
            Err(DesignError::TooManyEvaluations(_))
        ));
    }

    #[test]
    fn optimization_results_serialize() {
        let p = problem(
            vec![damping_var(3.0, 8.0)],
            vec![settle_at_most(2.0)],
            minimize("settling_time", Unit::Second),
        );
        let opt = p.optimize_1d(&BaselineSimulator, 6, 4).unwrap();
        let back: Optimization =
            serde_json::from_str(&serde_json::to_string(&opt).unwrap()).unwrap();
        assert_eq!(back.evaluations, opt.evaluations);
        assert_eq!(back.best.values, opt.best.values);
    }
}

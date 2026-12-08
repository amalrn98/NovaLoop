//! Structured proposals from a language model, and the checks they must pass
//! before anything is simulated.
//!
//! The model never issues simulator commands. It returns one JSON object that
//! is parsed strictly into a [`Proposal`], checked against [`Limits`] and the
//! current [`WorldState`], and only then applied to produce a new world-state
//! version. The raw model text is kept by the caller exactly as received, so a
//! run can show what the model said, separately from what was accepted.
//!
//! This is the runtime-independent half of Phase 2. How the text is produced
//! (which model, which runtime) sits behind [`LlmAdapter`].
//!
//! Scope: the prototype problem only. A proposal changes numeric parameters of
//! existing entities. Adding or removing entities is not expressible.

use crate::units::{NamedQuantity, Quantity, Unit};
use crate::world::{EntityKind, WorldError, WorldState};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Version of the proposal layout. Increment on any incompatible change.
pub const PROPOSAL_SCHEMA_VERSION: u32 = 1;

/// A parameter of an entity that a proposal can change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Parameter {
    Mass,
    Stiffness,
    Damping,
    InitialDisplacement,
    InitialVelocity,
}

impl Parameter {
    /// The unit this parameter must be given in.
    pub fn unit(self) -> Unit {
        match self {
            Parameter::Mass => Unit::Kilogram,
            Parameter::Stiffness => Unit::NewtonPerMetre,
            Parameter::Damping => Unit::NewtonSecondPerMetre,
            Parameter::InitialDisplacement => Unit::Metre,
            Parameter::InitialVelocity => Unit::MetrePerSecond,
        }
    }
}

/// One requested change to one entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParameterChange {
    pub entity_id: String,
    pub parameter: Parameter,
    pub value: f64,
    pub unit: Unit,
}

/// A value the model expects to observe, stated before the simulation runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PredictedValue {
    pub name: String,
    pub value: f64,
    pub unit: Unit,
}

/// What the model returns. Every field is required.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub schema_version: u32,
    pub changes: Vec<ParameterChange>,
    pub rationale: String,
    pub assumptions: Vec<String>,
    pub predicted: Vec<PredictedValue>,
    /// Conditions under which the model says the proposal should be rejected.
    pub reject_if: Vec<String>,
}

/// Why the model's text is not a proposal at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "model output is not a valid proposal: {}", self.0)
    }
}

impl std::error::Error for ParseError {}

impl Proposal {
    /// Parse model output. The text must be exactly one JSON object with the
    /// fields of [`Proposal`] and no others. Surrounding whitespace is the
    /// only leniency: no code fences, no prose, no trailing text.
    pub fn from_model_output(text: &str) -> Result<Proposal, ParseError> {
        serde_json::from_str(text.trim()).map_err(|e| ParseError(e.to_string()))
    }

    /// The model's expectations as a record prediction, attributed to `made_by`.
    pub fn to_prediction(&self, made_by: &str) -> crate::record::Prediction {
        crate::record::Prediction {
            made_by: made_by.to_string(),
            statement: self.rationale.clone(),
            quantities: self
                .predicted
                .iter()
                .map(|p| NamedQuantity {
                    name: p.name.clone(),
                    quantity: Quantity {
                        value: p.value,
                        unit: p.unit,
                    },
                })
                .collect(),
        }
    }
}

/// A JSON Schema for [`Proposal`], for runtimes that constrain decoding to a
/// schema. It narrows what the model can emit but does not replace
/// [`validate`], which is always applied.
pub fn json_schema() -> serde_json::Value {
    let units = ["kg", "m", "s", "m/s", "N", "N/m", "N s/m", "J", "1"];
    let strings = serde_json::json!({"type": "array", "items": {"type": "string"}});
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["schema_version", "changes", "rationale", "assumptions", "predicted", "reject_if"],
        "properties": {
            "schema_version": {"type": "integer", "const": PROPOSAL_SCHEMA_VERSION},
            "changes": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["entity_id", "parameter", "value", "unit"],
                    "properties": {
                        "entity_id": {"type": "string"},
                        "parameter": {"enum": ["mass", "stiffness", "damping", "initial_displacement", "initial_velocity"]},
                        "value": {"type": "number"},
                        "unit": {"enum": units}
                    }
                }
            },
            "rationale": {"type": "string"},
            "assumptions": strings,
            "predicted": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["name", "value", "unit"],
                    "properties": {
                        "name": {"type": "string"},
                        "value": {"type": "number"},
                        "unit": {"enum": units}
                    }
                }
            },
            "reject_if": strings
        }
    })
}

/// Allowed range for one parameter. A parameter with no range is not allowed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ParameterRange {
    pub parameter: Parameter,
    pub min: f64,
    pub max: f64,
}

/// Limits enforced on every proposal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    pub allowed: Vec<ParameterRange>,
    pub max_changes: usize,
    pub max_predictions: usize,
    /// Longest allowed text field, in characters.
    pub max_text_chars: usize,
}

impl Limits {
    /// The Phase 2 bounded task: the model may change only the damping
    /// coefficient, within 0 to 200 N s/m.
    pub fn damping_only() -> Limits {
        Limits {
            allowed: vec![ParameterRange {
                parameter: Parameter::Damping,
                min: 0.0,
                max: 200.0,
            }],
            max_changes: 1,
            max_predictions: 8,
            max_text_chars: 2000,
        }
    }
}

/// One reason a proposal was not accepted. All reasons are reported together.
#[derive(Debug, Clone, PartialEq)]
pub enum Issue {
    UnsupportedSchemaVersion(u32),
    NoChanges,
    TooManyChanges {
        max: usize,
        got: usize,
    },
    TooManyPredictions {
        max: usize,
        got: usize,
    },
    UnknownEntity(String),
    /// The parameter does not exist on this kind of entity.
    ParameterNotOnEntity {
        entity_id: String,
        parameter: Parameter,
    },
    ParameterNotAllowed(Parameter),
    DuplicateChange {
        entity_id: String,
        parameter: Parameter,
    },
    WrongUnit {
        parameter: Parameter,
        expected: Unit,
        got: Unit,
    },
    NotFinite {
        what: String,
    },
    OutOfRange {
        parameter: Parameter,
        value: f64,
        min: f64,
        max: f64,
    },
    EmptyText(&'static str),
    TextTooLong(&'static str),
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Issue::UnsupportedSchemaVersion(v) => {
                write!(f, "unsupported proposal schema version {v}")
            }
            Issue::NoChanges => write!(f, "proposal contains no changes"),
            Issue::TooManyChanges { max, got } => write!(f, "{got} changes, at most {max} allowed"),
            Issue::TooManyPredictions { max, got } => {
                write!(f, "{got} predictions, at most {max} allowed")
            }
            Issue::UnknownEntity(id) => write!(f, "unknown entity {id:?}"),
            Issue::ParameterNotOnEntity {
                entity_id,
                parameter,
            } => {
                write!(f, "entity {entity_id:?} has no parameter {parameter:?}")
            }
            Issue::ParameterNotAllowed(p) => write!(f, "parameter {p:?} may not be changed"),
            Issue::DuplicateChange {
                entity_id,
                parameter,
            } => {
                write!(
                    f,
                    "parameter {parameter:?} of {entity_id:?} is changed more than once"
                )
            }
            Issue::WrongUnit {
                parameter,
                expected,
                got,
            } => {
                write!(
                    f,
                    "parameter {parameter:?} must be in {expected}, got {got}"
                )
            }
            Issue::NotFinite { what } => write!(f, "{what} is not a finite number"),
            Issue::OutOfRange {
                parameter,
                value,
                min,
                max,
            } => {
                write!(
                    f,
                    "parameter {parameter:?} = {value} is outside [{min}, {max}]"
                )
            }
            Issue::EmptyText(name) => write!(f, "{name} is empty"),
            Issue::TextTooLong(name) => write!(f, "{name} is too long"),
        }
    }
}

/// A proposal that passed every check against a particular world state.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedProposal {
    proposal: Proposal,
}

impl ValidatedProposal {
    pub fn proposal(&self) -> &Proposal {
        &self.proposal
    }
}

fn kind_has(kind: &EntityKind, parameter: Parameter) -> bool {
    matches!(
        (kind, parameter),
        (
            EntityKind::PointMass { .. },
            Parameter::Mass | Parameter::InitialDisplacement | Parameter::InitialVelocity
        ) | (EntityKind::LinearSpring { .. }, Parameter::Stiffness)
            | (EntityKind::LinearDamper { .. }, Parameter::Damping)
    )
}

/// Check a proposal against the limits and the world state it would change.
/// Returns every problem found, not only the first.
pub fn validate(
    proposal: Proposal,
    world: &WorldState,
    limits: &Limits,
) -> Result<ValidatedProposal, Vec<Issue>> {
    let mut issues = vec![];
    if proposal.schema_version != PROPOSAL_SCHEMA_VERSION {
        issues.push(Issue::UnsupportedSchemaVersion(proposal.schema_version));
    }
    if proposal.changes.is_empty() {
        issues.push(Issue::NoChanges);
    }
    if proposal.changes.len() > limits.max_changes {
        issues.push(Issue::TooManyChanges {
            max: limits.max_changes,
            got: proposal.changes.len(),
        });
    }
    if proposal.predicted.len() > limits.max_predictions {
        issues.push(Issue::TooManyPredictions {
            max: limits.max_predictions,
            got: proposal.predicted.len(),
        });
    }

    let mut seen: Vec<(&str, Parameter)> = vec![];
    for c in &proposal.changes {
        match world.entities.iter().find(|e| e.id == c.entity_id) {
            None => issues.push(Issue::UnknownEntity(c.entity_id.clone())),
            Some(e) if !kind_has(&e.kind, c.parameter) => {
                issues.push(Issue::ParameterNotOnEntity {
                    entity_id: c.entity_id.clone(),
                    parameter: c.parameter,
                })
            }
            Some(_) => {}
        }
        if seen.contains(&(c.entity_id.as_str(), c.parameter)) {
            issues.push(Issue::DuplicateChange {
                entity_id: c.entity_id.clone(),
                parameter: c.parameter,
            });
        }
        seen.push((c.entity_id.as_str(), c.parameter));

        let expected = c.parameter.unit();
        if c.unit != expected {
            issues.push(Issue::WrongUnit {
                parameter: c.parameter,
                expected,
                got: c.unit,
            });
        }
        if !c.value.is_finite() {
            issues.push(Issue::NotFinite {
                what: format!("value of {:?}", c.parameter),
            });
        }
        match limits.allowed.iter().find(|r| r.parameter == c.parameter) {
            None => issues.push(Issue::ParameterNotAllowed(c.parameter)),
            Some(r) if c.value.is_finite() && (c.value < r.min || c.value > r.max) => {
                issues.push(Issue::OutOfRange {
                    parameter: c.parameter,
                    value: c.value,
                    min: r.min,
                    max: r.max,
                })
            }
            Some(_) => {}
        }
    }

    for p in &proposal.predicted {
        if !p.value.is_finite() {
            issues.push(Issue::NotFinite {
                what: format!("prediction {:?}", p.name),
            });
        }
        if p.name.trim().is_empty() {
            issues.push(Issue::EmptyText("prediction name"));
        }
    }
    if proposal.rationale.trim().is_empty() {
        issues.push(Issue::EmptyText("rationale"));
    }
    let texts = std::iter::once(("rationale", &proposal.rationale))
        .chain(proposal.assumptions.iter().map(|s| ("assumption", s)))
        .chain(proposal.reject_if.iter().map(|s| ("reject_if", s)));
    for (name, text) in texts {
        if text.chars().count() > limits.max_text_chars {
            issues.push(Issue::TextTooLong(name));
        }
    }

    if issues.is_empty() {
        Ok(ValidatedProposal { proposal })
    } else {
        Err(issues)
    }
}

/// Apply a validated proposal. The input state is not changed. The result has
/// `state_version + 1`, records its parent, and is itself validated.
pub fn apply(proposal: &ValidatedProposal, world: &WorldState) -> Result<WorldState, WorldError> {
    let mut next = world.clone();
    next.parent_state_version = Some(world.state_version);
    next.state_version = world.state_version + 1;
    for c in &proposal.proposal.changes {
        let entity = next
            .entities
            .iter_mut()
            .find(|e| e.id == c.entity_id)
            .ok_or_else(|| WorldError::UnknownEntity(c.entity_id.clone()))?;
        let q = Quantity {
            value: c.value,
            unit: c.unit,
        };
        match (&mut entity.kind, c.parameter) {
            (EntityKind::PointMass { mass, .. }, Parameter::Mass) => *mass = q,
            (EntityKind::PointMass { displacement, .. }, Parameter::InitialDisplacement) => {
                *displacement = q
            }
            (EntityKind::PointMass { velocity, .. }, Parameter::InitialVelocity) => *velocity = q,
            (EntityKind::LinearSpring { stiffness, .. }, Parameter::Stiffness) => *stiffness = q,
            (EntityKind::LinearDamper { damping, .. }, Parameter::Damping) => *damping = q,
            _ => {
                return Err(WorldError::NotAMassSpringDamper(
                    "parameter does not belong to the entity",
                ))
            }
        }
    }
    next.validate()?;
    // Parameter values must also describe a physically valid system.
    next.to_mass_spring_damper()?;
    Ok(next)
}

/// Which model produced a text, recorded with every proposal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub name: String,
    /// Weights or build identifier, so that a run can be traced to them.
    pub version: String,
    /// Sampling settings and anything else needed to reproduce the call.
    pub settings: String,
}

/// What the model is given for one iteration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProposalRequest {
    pub objective: String,
    pub world_state: WorldState,
    pub limits: Limits,
    /// Results of earlier iterations, oldest first.
    pub feedback: Vec<Feedback>,
}

/// What happened to an earlier proposal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Feedback {
    pub iteration: u32,
    pub outcome: FeedbackOutcome,
}

/// Where an observation stands relative to the goal of the task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    /// Within the tolerance.
    Met,
    /// Above the target and outside the tolerance.
    AboveTarget,
    /// Below the target and outside the tolerance.
    BelowTarget,
}

/// The task's own comparison of one observation with its target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoalCheck {
    /// Name of the observation that is compared, for example `settling_time`.
    pub observation: String,
    pub observed: Quantity,
    pub target: Quantity,
    /// |observed - target| / |target|.
    pub relative_error: f64,
    pub tolerance_rel: f64,
    pub status: GoalStatus,
}

impl GoalCheck {
    /// Compare `observed` with `target`. Both must be in the same unit.
    pub fn new(
        observation: &str,
        observed: Quantity,
        target: Quantity,
        tolerance_rel: f64,
    ) -> GoalCheck {
        let relative_error = (observed.value - target.value).abs() / target.value.abs();
        let status = if relative_error <= tolerance_rel {
            GoalStatus::Met
        } else if observed.value > target.value {
            GoalStatus::AboveTarget
        } else {
            GoalStatus::BelowTarget
        };
        GoalCheck {
            observation: observation.to_string(),
            observed,
            target,
            relative_error,
            tolerance_rel,
            status,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum FeedbackOutcome {
    /// The proposal was simulated. `applied` is what was changed for this run,
    /// so each result can be traced to the values that produced it.
    /// Observations are the normalized values.
    Simulated {
        applied: Vec<ParameterChange>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        goal: Option<GoalCheck>,
        /// Set when the simulated system is identical to the one simulated in
        /// this earlier iteration.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repeat_of_iteration: Option<u32>,
        observations: Vec<NamedQuantity>,
        notes: Vec<String>,
    },
    /// The proposal was rejected before simulation. `proposed` holds the
    /// changes when the reply could be parsed.
    Rejected {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        proposed: Vec<ParameterChange>,
        reasons: Vec<String>,
    },
    /// The simulation ran and failed.
    SimulationFailed {
        applied: Vec<ParameterChange>,
        error: String,
    },
    /// No usable reply was received, for example because it was cut off.
    ModelError { error: String },
}

/// Failure to obtain text from the model (not a bad proposal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmError(pub String);

impl fmt::Display for LlmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "model call failed: {}", self.0)
    }
}

impl std::error::Error for LlmError {}

/// A replaceable language model. It returns raw text, which the caller keeps
/// verbatim before parsing it with [`Proposal::from_model_output`].
pub trait LlmAdapter {
    fn model_info(&self) -> ModelInfo;
    fn propose(&mut self, request: &ProposalRequest) -> Result<String, LlmError>;
}

/// A fixed sequence of replies, for tests and for runs that need no model.
/// It is not a model and must be recorded as such.
#[derive(Debug, Clone)]
pub struct ScriptedAdapter {
    replies: std::collections::VecDeque<String>,
}

impl ScriptedAdapter {
    pub fn new<I: IntoIterator<Item = String>>(replies: I) -> Self {
        ScriptedAdapter {
            replies: replies.into_iter().collect(),
        }
    }
}

impl LlmAdapter for ScriptedAdapter {
    fn model_info(&self) -> ModelInfo {
        ModelInfo {
            name: "scripted".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            settings: "fixed replies, no model".to_string(),
        }
    }

    fn propose(&mut self, _request: &ProposalRequest) -> Result<String, LlmError> {
        self.replies
            .pop_front()
            .ok_or_else(|| LlmError("scripted adapter has no more replies".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baseline::{run, SimConfig};
    use crate::reference::MassSpringDamper;

    fn world() -> WorldState {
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

    fn damper_id(w: &WorldState) -> String {
        w.entities
            .iter()
            .find(|e| matches!(e.kind, EntityKind::LinearDamper { .. }))
            .unwrap()
            .id
            .clone()
    }

    fn good(w: &WorldState, c: f64) -> Proposal {
        Proposal {
            schema_version: PROPOSAL_SCHEMA_VERSION,
            changes: vec![ParameterChange {
                entity_id: damper_id(w),
                parameter: Parameter::Damping,
                value: c,
                unit: Unit::NewtonSecondPerMetre,
            }],
            rationale: "Raise damping to shorten settling.".to_string(),
            assumptions: vec!["linear damper".to_string()],
            predicted: vec![PredictedValue {
                name: "settling_time".to_string(),
                value: 0.5,
                unit: Unit::Second,
            }],
            reject_if: vec![],
        }
    }

    fn issues(p: Proposal) -> Vec<Issue> {
        validate(p, &world(), &Limits::damping_only()).unwrap_err()
    }

    #[test]
    fn valid_proposal_applies_and_versions_the_state() {
        let w = world();
        let v = validate(good(&w, 8.0), &w, &Limits::damping_only()).unwrap();
        let next = apply(&v, &w).unwrap();
        assert_eq!(w.state_version, 1, "input state unchanged");
        assert_eq!(next.state_version, 2);
        assert_eq!(next.parent_state_version, Some(1));
        let sys = next.to_mass_spring_damper().unwrap();
        assert_eq!(sys.damping_n_s_per_m, 8.0);
        assert_eq!(sys.stiffness_n_per_m, 100.0);
        let t = run(
            &sys,
            &SimConfig {
                dt_s: 1e-3,
                t_end_s: 1.0,
            },
        );
        assert!(t.is_ok());
    }

    #[test]
    fn model_text_parses_strictly() {
        let w = world();
        let text = serde_json::to_string(&good(&w, 8.0)).unwrap();
        assert_eq!(
            Proposal::from_model_output(&format!("\n  {text}\n")).unwrap(),
            good(&w, 8.0)
        );
        for bad in [
            format!("```json\n{text}\n```"),
            format!("Here is my proposal: {text}"),
            format!("{text} thanks"),
            format!("{text}{text}"),
            "{}".to_string(),
            String::new(),
        ] {
            assert!(Proposal::from_model_output(&bad).is_err(), "{bad}");
        }
        // unknown field
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        v["run_shell"] = serde_json::json!("rm -rf /");
        assert!(Proposal::from_model_output(&v.to_string()).is_err());
        // unknown field inside a change
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        v["changes"][0]["extra"] = serde_json::json!(1);
        assert!(Proposal::from_model_output(&v.to_string()).is_err());
        // unknown unit and unknown parameter
        let bad_unit = text.replace("\"N s/m\"", "\"lbf\"");
        assert!(Proposal::from_model_output(&bad_unit).is_err());
        let bad_param = text.replace("\"damping\"", "\"gravity\"");
        assert!(Proposal::from_model_output(&bad_param).is_err());
    }

    #[test]
    fn json_numbers_that_are_not_finite_do_not_parse() {
        let w = world();
        let text = serde_json::to_string(&good(&w, 8.0))
            .unwrap()
            .replace("8.0", "NaN");
        assert!(Proposal::from_model_output(&text).is_err());
    }

    #[test]
    fn out_of_range_and_wrong_unit_are_reported_together() {
        let w = world();
        let mut p = good(&w, 500.0);
        p.changes[0].unit = Unit::NewtonPerMetre;
        let found = issues(p);
        assert!(found
            .iter()
            .any(|i| matches!(i, Issue::OutOfRange { value, .. } if *value == 500.0)));
        assert!(found.iter().any(|i| matches!(i, Issue::WrongUnit { .. })));
    }

    #[test]
    fn negative_and_non_finite_values_are_rejected() {
        let w = world();
        assert!(issues(good(&w, -1.0))
            .iter()
            .any(|i| matches!(i, Issue::OutOfRange { .. })));
        assert!(issues(good(&w, f64::NAN))
            .iter()
            .any(|i| matches!(i, Issue::NotFinite { .. })));
        assert!(issues(good(&w, f64::INFINITY))
            .iter()
            .any(|i| matches!(i, Issue::NotFinite { .. })));
    }

    #[test]
    fn entity_and_parameter_must_match() {
        let w = world();
        let mut p = good(&w, 8.0);
        p.changes[0].entity_id = "nonexistent".to_string();
        assert!(issues(p).contains(&Issue::UnknownEntity("nonexistent".to_string())));

        // damping on the mass entity
        let mass_id = w
            .entities
            .iter()
            .find(|e| matches!(e.kind, EntityKind::PointMass { .. }))
            .unwrap()
            .id
            .clone();
        let mut p = good(&w, 8.0);
        p.changes[0].entity_id = mass_id;
        assert!(issues(p)
            .iter()
            .any(|i| matches!(i, Issue::ParameterNotOnEntity { .. })));
    }

    #[test]
    fn parameters_outside_the_task_are_not_allowed() {
        let w = world();
        let spring = w
            .entities
            .iter()
            .find(|e| matches!(e.kind, EntityKind::LinearSpring { .. }))
            .unwrap()
            .id
            .clone();
        let p = Proposal {
            changes: vec![ParameterChange {
                entity_id: spring,
                parameter: Parameter::Stiffness,
                value: 50.0,
                unit: Unit::NewtonPerMetre,
            }],
            ..good(&w, 8.0)
        };
        assert!(issues(p).contains(&Issue::ParameterNotAllowed(Parameter::Stiffness)));
    }

    #[test]
    fn counts_duplicates_and_empty_fields_are_limited() {
        let w = world();
        let mut p = good(&w, 8.0);
        p.changes.push(p.changes[0].clone());
        let found = issues(p);
        assert!(found
            .iter()
            .any(|i| matches!(i, Issue::TooManyChanges { .. })));
        assert!(found
            .iter()
            .any(|i| matches!(i, Issue::DuplicateChange { .. })));

        let mut p = good(&w, 8.0);
        p.changes.clear();
        assert!(issues(p).contains(&Issue::NoChanges));

        let mut p = good(&w, 8.0);
        p.rationale = "  ".to_string();
        assert!(issues(p).contains(&Issue::EmptyText("rationale")));

        let mut p = good(&w, 8.0);
        p.rationale = "x".repeat(2001);
        assert!(issues(p).contains(&Issue::TextTooLong("rationale")));

        let mut p = good(&w, 8.0);
        p.schema_version = 99;
        assert!(issues(p).contains(&Issue::UnsupportedSchemaVersion(99)));

        let mut p = good(&w, 8.0);
        p.predicted[0].value = f64::NAN;
        assert!(issues(p)
            .iter()
            .any(|i| matches!(i, Issue::NotFinite { .. })));
    }

    #[test]
    fn prediction_is_stored_separately_with_its_author() {
        let w = world();
        let pred = good(&w, 8.0).to_prediction("scripted");
        assert_eq!(pred.made_by, "scripted");
        assert_eq!(pred.quantities[0].name, "settling_time");
        assert_eq!(pred.quantities[0].quantity.unit, Unit::Second);
    }

    #[test]
    fn json_schema_matches_the_proposal_layout() {
        let w = world();
        let schema = json_schema();
        let example = serde_json::to_value(good(&w, 8.0)).unwrap();
        let keys = |v: &serde_json::Value| {
            let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
            k.sort();
            k
        };
        assert_eq!(keys(&schema["properties"]), keys(&example));
        let mut required: Vec<String> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        required.sort();
        assert_eq!(required, keys(&example));
        assert_eq!(
            keys(&schema["properties"]["changes"]["items"]["properties"]),
            keys(&example["changes"][0])
        );
        assert_eq!(
            keys(&schema["properties"]["predicted"]["items"]["properties"]),
            keys(&example["predicted"][0])
        );
        // every unit the code can emit is in the schema's unit list
        let units: Vec<&str> = schema["properties"]["changes"]["items"]["properties"]["unit"]
            ["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        for u in [
            Unit::Kilogram,
            Unit::Metre,
            Unit::Second,
            Unit::MetrePerSecond,
            Unit::Newton,
            Unit::NewtonPerMetre,
            Unit::NewtonSecondPerMetre,
            Unit::Joule,
            Unit::Dimensionless,
        ] {
            assert!(units.contains(&u.symbol()), "{u}");
        }
    }

    #[test]
    fn scripted_adapter_drives_parse_validate_apply() {
        let w = world();
        let replies = vec![
            "not json".to_string(),
            serde_json::to_string(&good(&w, 500.0)).unwrap(),
            serde_json::to_string(&good(&w, 12.0)).unwrap(),
        ];
        let mut llm = ScriptedAdapter::new(replies);
        let req = ProposalRequest {
            objective: "settle within 0.5 s".to_string(),
            world_state: w.clone(),
            limits: Limits::damping_only(),
            feedback: vec![],
        };
        let mut accepted = None;
        for _ in 0..3 {
            let raw = llm.propose(&req).unwrap();
            let Ok(p) = Proposal::from_model_output(&raw) else {
                continue;
            };
            if let Ok(v) = validate(p, &req.world_state, &req.limits) {
                accepted = Some(apply(&v, &w).unwrap());
                break;
            }
        }
        let next = accepted.expect("third reply is acceptable");
        assert_eq!(
            next.to_mass_spring_damper().unwrap().damping_n_s_per_m,
            12.0
        );
        assert!(llm.propose(&req).is_err(), "script exhausted");
    }

    #[test]
    fn feedback_round_trips_through_json() {
        let f = Feedback {
            iteration: 1,
            outcome: FeedbackOutcome::Rejected {
                proposed: vec![],
                reasons: vec!["out of range".to_string()],
            },
        };
        let s = serde_json::to_string(&f).unwrap();
        assert_eq!(serde_json::from_str::<Feedback>(&s).unwrap(), f);
    }
}

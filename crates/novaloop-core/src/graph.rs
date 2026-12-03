//! Phase 3 world model: a small property graph with a declared schema.
//!
//! Decision 0005. Entities have a kind and named properties; relations connect
//! entities. A [`Schema`] declares the allowed entity kinds, their properties
//! (with unit, role and range) and relation types, and every graph and every
//! change is checked against it. Each property value carries its provenance,
//! so asserted facts, simulated values and observed values stay apart.
//!
//! State changes are [`Transition`]s. Applying them never mutates the input
//! graph: it returns a new graph with the next version, or all issues found.
//! A [`GraphHistory`] stores the base graph and the transitions, so any version
//! can be rebuilt and two versions can be compared.
//!
//! The graph does not run physics. Entities may carry a [`SimBinding`] naming
//! the simulator object they correspond to, and [`check_consistency`] compares
//! the graph with parameter values read back from a simulator.

use crate::reference::{MassSpringDamper, ParamError};
use crate::units::{NamedQuantity, Quantity, Unit};
use crate::world::WorldState;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Version of the graph layout. Increment on any incompatible change.
pub const GRAPH_SCHEMA_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Schema
// ---------------------------------------------------------------------------

/// What a property means for evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropertyRole {
    /// A physical parameter. Asserted by the design or proposal, or observed.
    Parameter,
    /// A state variable, such as an initial displacement.
    State,
    /// A result computed from a run or measured. Never asserted.
    Derived,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropertyDef {
    pub name: String,
    pub unit: Unit,
    pub role: PropertyRole,
    /// Inclusive lower bound, or exclusive when `min_exclusive` is set.
    pub min: Option<f64>,
    pub min_exclusive: bool,
    pub max: Option<f64>,
    /// Every entity of the kind must have this property.
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityKindDef {
    pub kind: String,
    pub properties: Vec<PropertyDef>,
    /// Whether the simulator needs an object for this kind.
    pub simulated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelationDef {
    pub kind: String,
    pub from_kinds: Vec<String>,
    pub to_kinds: Vec<String>,
}

/// A relation that every entity of `entity_kind` must have exactly `count` times
/// as the source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequiredRelation {
    pub entity_kind: String,
    pub relation: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Schema {
    pub id: String,
    pub schema_version: u32,
    pub kinds: Vec<EntityKindDef>,
    pub relations: Vec<RelationDef>,
    pub required_relations: Vec<RequiredRelation>,
}

fn prop(name: &str, unit: Unit, role: PropertyRole, required: bool) -> PropertyDef {
    PropertyDef {
        name: name.to_string(),
        unit,
        role,
        min: None,
        min_exclusive: false,
        max: None,
        required,
    }
}

impl Schema {
    /// Schema for the mass-spring-damper prototype.
    pub fn mass_spring_damper() -> Schema {
        let mut mass = prop("mass", Unit::Kilogram, PropertyRole::Parameter, true);
        mass.min = Some(0.0);
        mass.min_exclusive = true;
        let mut stiffness = prop(
            "stiffness",
            Unit::NewtonPerMetre,
            PropertyRole::Parameter,
            true,
        );
        stiffness.min = Some(0.0);
        stiffness.min_exclusive = true;
        let mut damping = prop(
            "damping",
            Unit::NewtonSecondPerMetre,
            PropertyRole::Parameter,
            true,
        );
        damping.min = Some(0.0);
        let mut settling = prop("settling_time", Unit::Second, PropertyRole::Derived, false);
        settling.min = Some(0.0);
        let mut dissipated = prop(
            "energy_dissipated",
            Unit::Joule,
            PropertyRole::Derived,
            false,
        );
        dissipated.min = None;
        let mut max_disp = prop(
            "max_abs_displacement",
            Unit::Metre,
            PropertyRole::Derived,
            false,
        );
        max_disp.min = Some(0.0);
        let log_dec = prop(
            "log_decrement",
            Unit::Dimensionless,
            PropertyRole::Derived,
            false,
        );
        let s = |x: &str| x.to_string();
        Schema {
            id: s("mass_spring_damper"),
            schema_version: GRAPH_SCHEMA_VERSION,
            kinds: vec![
                EntityKindDef {
                    kind: s("fixed_support"),
                    properties: vec![],
                    simulated: false,
                },
                EntityKindDef {
                    kind: s("point_mass"),
                    properties: vec![
                        mass,
                        prop("displacement", Unit::Metre, PropertyRole::State, true),
                        prop("velocity", Unit::MetrePerSecond, PropertyRole::State, true),
                        settling,
                        dissipated,
                        max_disp,
                        log_dec,
                    ],
                    simulated: true,
                },
                EntityKindDef {
                    kind: s("linear_spring"),
                    properties: vec![stiffness],
                    simulated: true,
                },
                EntityKindDef {
                    kind: s("linear_damper"),
                    properties: vec![damping],
                    simulated: true,
                },
            ],
            relations: vec![RelationDef {
                kind: s("attached_to"),
                from_kinds: vec![s("linear_spring"), s("linear_damper")],
                to_kinds: vec![s("fixed_support"), s("point_mass")],
            }],
            required_relations: vec![
                RequiredRelation {
                    entity_kind: s("linear_spring"),
                    relation: s("attached_to"),
                    count: 2,
                },
                RequiredRelation {
                    entity_kind: s("linear_damper"),
                    relation: s("attached_to"),
                    count: 2,
                },
            ],
        }
    }

    /// Schema for a chain of two masses and two springs, fixed at one end. It
    /// exists to show that the graph is not tied to one system: there is no
    /// simulator for it, so it has no derived properties and no bindings.
    pub fn two_mass_chain() -> Schema {
        let s = |x: &str| x.to_string();
        let mut mass = prop("mass", Unit::Kilogram, PropertyRole::Parameter, true);
        mass.min = Some(0.0);
        mass.min_exclusive = true;
        let mut stiffness = prop(
            "stiffness",
            Unit::NewtonPerMetre,
            PropertyRole::Parameter,
            true,
        );
        stiffness.min = Some(0.0);
        stiffness.min_exclusive = true;
        Schema {
            id: s("two_mass_chain"),
            schema_version: GRAPH_SCHEMA_VERSION,
            kinds: vec![
                EntityKindDef {
                    kind: s("fixed_support"),
                    properties: vec![],
                    simulated: false,
                },
                EntityKindDef {
                    kind: s("point_mass"),
                    properties: vec![
                        mass,
                        prop("displacement", Unit::Metre, PropertyRole::State, true),
                        prop("velocity", Unit::MetrePerSecond, PropertyRole::State, true),
                    ],
                    simulated: false,
                },
                EntityKindDef {
                    kind: s("linear_spring"),
                    properties: vec![stiffness],
                    simulated: false,
                },
            ],
            relations: vec![RelationDef {
                kind: s("attached_to"),
                from_kinds: vec![s("linear_spring")],
                to_kinds: vec![s("fixed_support"), s("point_mass")],
            }],
            required_relations: vec![RequiredRelation {
                entity_kind: s("linear_spring"),
                relation: s("attached_to"),
                count: 2,
            }],
        }
    }

    fn kind(&self, kind: &str) -> Option<&EntityKindDef> {
        self.kinds.iter().find(|k| k.kind == kind)
    }

    fn relation(&self, kind: &str) -> Option<&RelationDef> {
        self.relations.iter().find(|r| r.kind == kind)
    }
}

// ---------------------------------------------------------------------------
// Graph
// ---------------------------------------------------------------------------

/// Where a property value came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Provenance {
    /// Stated by the owner, a design, or an accepted proposal.
    Asserted { source: String },
    /// Computed by a simulator run.
    Simulated { run_id: String },
    /// Measured in an experiment.
    Observed { observation_id: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropertyValue {
    pub quantity: Quantity,
    pub provenance: Provenance,
    /// Standard uncertainty in the unit of `quantity`, when known.
    pub sigma: Option<f64>,
}

/// The simulator object an entity corresponds to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimBinding {
    pub engine: String,
    pub object: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphEntity {
    pub kind: String,
    pub properties: BTreeMap<String, PropertyValue>,
    pub binding: Option<SimBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Relation {
    pub kind: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldGraph {
    pub schema_id: String,
    pub schema_version: u32,
    pub version: u64,
    pub parent_version: Option<u64>,
    pub entities: BTreeMap<String, GraphEntity>,
    pub relations: Vec<Relation>,
}

/// A problem found in a graph or a transition.
#[derive(Debug, Clone, PartialEq)]
pub enum GraphIssue {
    SchemaMismatch {
        expected: String,
        found: String,
    },
    EmptyId,
    DuplicateEntity(String),
    UnknownEntity(String),
    UnknownKind {
        entity: String,
        kind: String,
    },
    UnknownProperty {
        entity: String,
        property: String,
    },
    MissingProperty {
        entity: String,
        property: String,
    },
    WrongUnit {
        entity: String,
        property: String,
        expected: Unit,
        found: Unit,
    },
    NotFinite {
        entity: String,
        property: String,
    },
    OutOfRange {
        entity: String,
        property: String,
        value: f64,
    },
    BadSigma {
        entity: String,
        property: String,
    },
    ProvenanceNotAllowed {
        entity: String,
        property: String,
        reason: &'static str,
    },
    UnknownRelation(String),
    RelationEndpoint {
        relation: String,
        from: String,
        to: String,
    },
    RelationCount {
        entity: String,
        relation: String,
        expected: usize,
        found: usize,
    },
    DuplicateRelation(Relation),
    MissingRelation(Relation),
    EmptyBinding(String),
}

impl fmt::Display for GraphIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use GraphIssue::*;
        match self {
            SchemaMismatch { expected, found } => {
                write!(f, "graph uses schema {found:?}, expected {expected:?}")
            }
            EmptyId => write!(f, "entity id is empty"),
            DuplicateEntity(e) => write!(f, "entity {e:?} already exists"),
            UnknownEntity(e) => write!(f, "unknown entity {e:?}"),
            UnknownKind { entity, kind } => write!(f, "entity {entity:?} has unknown kind {kind:?}"),
            UnknownProperty { entity, property } => {
                write!(f, "entity {entity:?} has no property {property:?} in the schema")
            }
            MissingProperty { entity, property } => {
                write!(f, "entity {entity:?} is missing required property {property:?}")
            }
            WrongUnit { entity, property, expected, found } => write!(
                f,
                "{entity}.{property}: expected unit {expected}, found {found}"
            ),
            NotFinite { entity, property } => write!(f, "{entity}.{property} is not finite"),
            OutOfRange { entity, property, value } => {
                write!(f, "{entity}.{property} = {value} is outside the allowed range")
            }
            BadSigma { entity, property } => {
                write!(f, "{entity}.{property}: sigma must be finite and >= 0")
            }
            ProvenanceNotAllowed { entity, property, reason } => {
                write!(f, "{entity}.{property}: {reason}")
            }
            UnknownRelation(r) => write!(f, "unknown relation kind {r:?}"),
            RelationEndpoint { relation, from, to } => write!(
                f,
                "relation {relation:?} from {from:?} to {to:?} has an endpoint of a kind the schema does not allow"
            ),
            RelationCount { entity, relation, expected, found } => write!(
                f,
                "entity {entity:?} needs {expected} {relation:?} relations, found {found}"
            ),
            DuplicateRelation(r) => write!(f, "relation {} {} {} already exists", r.from, r.kind, r.to),
            MissingRelation(r) => write!(f, "relation {} {} {} does not exist", r.from, r.kind, r.to),
            EmptyBinding(e) => write!(f, "entity {e:?} has an empty simulator binding"),
        }
    }
}

impl std::error::Error for GraphIssue {}

fn check_value(
    schema: &Schema,
    entity: &str,
    kind: &str,
    property: &str,
    quantity: &Quantity,
    sigma: Option<f64>,
    issues: &mut Vec<GraphIssue>,
) {
    let Some(def) = schema
        .kind(kind)
        .and_then(|k| k.properties.iter().find(|p| p.name == property))
    else {
        issues.push(GraphIssue::UnknownProperty {
            entity: entity.to_string(),
            property: property.to_string(),
        });
        return;
    };
    let id = || (entity.to_string(), property.to_string());
    if quantity.unit != def.unit {
        let (entity, property) = id();
        issues.push(GraphIssue::WrongUnit {
            entity,
            property,
            expected: def.unit,
            found: quantity.unit,
        });
    }
    if !quantity.value.is_finite() {
        let (entity, property) = id();
        issues.push(GraphIssue::NotFinite { entity, property });
        return;
    }
    let below = def.min.is_some_and(|m| {
        if def.min_exclusive {
            quantity.value <= m
        } else {
            quantity.value < m
        }
    });
    let above = def.max.is_some_and(|m| quantity.value > m);
    if below || above {
        let (entity, property) = id();
        issues.push(GraphIssue::OutOfRange {
            entity,
            property,
            value: quantity.value,
        });
    }
    if let Some(s) = sigma {
        if !s.is_finite() || s < 0.0 {
            let (entity, property) = id();
            issues.push(GraphIssue::BadSigma { entity, property });
        }
    }
}

fn check_provenance(
    schema: &Schema,
    entity: &str,
    kind: &str,
    property: &str,
    provenance: &Provenance,
    issues: &mut Vec<GraphIssue>,
) {
    let Some(def) = schema
        .kind(kind)
        .and_then(|k| k.properties.iter().find(|p| p.name == property))
    else {
        return;
    };
    let reason = match (def.role, provenance) {
        (PropertyRole::Parameter, Provenance::Simulated { .. }) => {
            Some("a simulation cannot assert a physical parameter")
        }
        (PropertyRole::Derived, Provenance::Asserted { .. }) => {
            Some("a derived value must come from a run or a measurement, not an assertion")
        }
        _ => None,
    };
    if let Some(reason) = reason {
        issues.push(GraphIssue::ProvenanceNotAllowed {
            entity: entity.to_string(),
            property: property.to_string(),
            reason,
        });
    }
}

impl WorldGraph {
    /// All structural, unit, range, provenance and relation issues against `schema`.
    pub fn validate(&self, schema: &Schema) -> Vec<GraphIssue> {
        let mut issues = Vec::new();
        if self.schema_id != schema.id || self.schema_version != schema.schema_version {
            issues.push(GraphIssue::SchemaMismatch {
                expected: format!("{} v{}", schema.id, schema.schema_version),
                found: format!("{} v{}", self.schema_id, self.schema_version),
            });
        }
        for (id, e) in &self.entities {
            if id.is_empty() {
                issues.push(GraphIssue::EmptyId);
            }
            let Some(def) = schema.kind(&e.kind) else {
                issues.push(GraphIssue::UnknownKind {
                    entity: id.clone(),
                    kind: e.kind.clone(),
                });
                continue;
            };
            for (name, v) in &e.properties {
                check_value(schema, id, &e.kind, name, &v.quantity, v.sigma, &mut issues);
                check_provenance(schema, id, &e.kind, name, &v.provenance, &mut issues);
            }
            for p in def.properties.iter().filter(|p| p.required) {
                if !e.properties.contains_key(&p.name) {
                    issues.push(GraphIssue::MissingProperty {
                        entity: id.clone(),
                        property: p.name.clone(),
                    });
                }
            }
            if let Some(b) = &e.binding {
                if b.engine.trim().is_empty() || b.object.trim().is_empty() {
                    issues.push(GraphIssue::EmptyBinding(id.clone()));
                }
            }
        }
        let mut seen = BTreeSet::new();
        for r in &self.relations {
            if !seen.insert(r) {
                issues.push(GraphIssue::DuplicateRelation(r.clone()));
            }
            let Some(rdef) = schema.relation(&r.kind) else {
                issues.push(GraphIssue::UnknownRelation(r.kind.clone()));
                continue;
            };
            let (from, to) = (self.entities.get(&r.from), self.entities.get(&r.to));
            match (from, to) {
                (Some(f), Some(t)) => {
                    if !rdef.from_kinds.contains(&f.kind) || !rdef.to_kinds.contains(&t.kind) {
                        issues.push(GraphIssue::RelationEndpoint {
                            relation: r.kind.clone(),
                            from: r.from.clone(),
                            to: r.to.clone(),
                        });
                    }
                }
                _ => {
                    for (id, e) in [(&r.from, from), (&r.to, to)] {
                        if e.is_none() {
                            issues.push(GraphIssue::UnknownEntity(id.clone()));
                        }
                    }
                }
            }
        }
        for req in &schema.required_relations {
            for id in self
                .entities
                .iter()
                .filter(|(_, e)| e.kind == req.entity_kind)
                .map(|(id, _)| id)
            {
                let found = self
                    .relations
                    .iter()
                    .filter(|r| r.kind == req.relation && &r.from == id)
                    .count();
                if found != req.count {
                    issues.push(GraphIssue::RelationCount {
                        entity: id.clone(),
                        relation: req.relation.clone(),
                        expected: req.count,
                        found,
                    });
                }
            }
        }
        issues
    }

    /// Graph for a mass-spring-damper system. Values are asserted by `source`.
    /// Entities that the simulator needs are bound to `engine` objects.
    pub fn from_mass_spring_damper(
        system: &MassSpringDamper,
        version: u64,
        source: &str,
        engine: &str,
    ) -> WorldGraph {
        let value = |v: f64, unit| PropertyValue {
            quantity: Quantity { value: v, unit },
            provenance: Provenance::Asserted {
                source: source.to_string(),
            },
            sigma: None,
        };
        let entity =
            |kind: &str, props: Vec<(&str, PropertyValue)>, object: Option<&str>| GraphEntity {
                kind: kind.to_string(),
                properties: props.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
                binding: object.map(|o| SimBinding {
                    engine: engine.to_string(),
                    object: o.to_string(),
                }),
            };
        let mut entities = BTreeMap::new();
        entities.insert("support".to_string(), entity("fixed_support", vec![], None));
        entities.insert(
            "mass".to_string(),
            entity(
                "point_mass",
                vec![
                    ("mass", value(system.mass_kg, Unit::Kilogram)),
                    ("displacement", value(system.x0_m, Unit::Metre)),
                    ("velocity", value(system.v0_m_per_s, Unit::MetrePerSecond)),
                ],
                Some("mass"),
            ),
        );
        entities.insert(
            "spring".to_string(),
            entity(
                "linear_spring",
                vec![(
                    "stiffness",
                    value(system.stiffness_n_per_m, Unit::NewtonPerMetre),
                )],
                Some("slide"),
            ),
        );
        entities.insert(
            "damper".to_string(),
            entity(
                "linear_damper",
                vec![(
                    "damping",
                    value(system.damping_n_s_per_m, Unit::NewtonSecondPerMetre),
                )],
                Some("slide"),
            ),
        );
        let rel = |from: &str, to: &str| Relation {
            kind: "attached_to".to_string(),
            from: from.to_string(),
            to: to.to_string(),
        };
        let mut relations = vec![
            rel("spring", "support"),
            rel("spring", "mass"),
            rel("damper", "support"),
            rel("damper", "mass"),
        ];
        relations.sort();
        WorldGraph {
            schema_id: "mass_spring_damper".to_string(),
            schema_version: GRAPH_SCHEMA_VERSION,
            version,
            parent_version: None,
            entities,
            relations,
        }
    }

    /// Graph for the two-mass chain: support, spring_a, mass_a, spring_b, mass_b.
    /// `masses_kg`, `stiffnesses` and `displacements_m` are in chain order.
    pub fn two_mass_chain(
        masses_kg: [f64; 2],
        stiffnesses: [f64; 2],
        displacements_m: [f64; 2],
        version: u64,
        source: &str,
    ) -> WorldGraph {
        let value = |v: f64, unit| PropertyValue {
            quantity: Quantity { value: v, unit },
            provenance: Provenance::Asserted {
                source: source.to_string(),
            },
            sigma: None,
        };
        let entity = |kind: &str, props: Vec<(&str, PropertyValue)>| GraphEntity {
            kind: kind.to_string(),
            properties: props.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            binding: None,
        };
        let mut entities = BTreeMap::new();
        entities.insert("support".to_string(), entity("fixed_support", vec![]));
        for (i, name) in ["a", "b"].into_iter().enumerate() {
            entities.insert(
                format!("mass_{name}"),
                entity(
                    "point_mass",
                    vec![
                        ("mass", value(masses_kg[i], Unit::Kilogram)),
                        ("displacement", value(displacements_m[i], Unit::Metre)),
                        ("velocity", value(0.0, Unit::MetrePerSecond)),
                    ],
                ),
            );
            entities.insert(
                format!("spring_{name}"),
                entity(
                    "linear_spring",
                    vec![("stiffness", value(stiffnesses[i], Unit::NewtonPerMetre))],
                ),
            );
        }
        let rel = |from: &str, to: &str| Relation {
            kind: "attached_to".to_string(),
            from: from.to_string(),
            to: to.to_string(),
        };
        let mut relations = vec![
            rel("spring_a", "support"),
            rel("spring_a", "mass_a"),
            rel("spring_b", "mass_a"),
            rel("spring_b", "mass_b"),
        ];
        relations.sort();
        WorldGraph {
            schema_id: "two_mass_chain".to_string(),
            schema_version: GRAPH_SCHEMA_VERSION,
            version,
            parent_version: None,
            entities,
            relations,
        }
    }

    /// The numeric value of a property, if present and in `unit`.
    pub fn value(&self, entity: &str, property: &str, unit: Unit) -> Option<f64> {
        self.entities
            .get(entity)?
            .properties
            .get(property)?
            .quantity
            .in_unit(unit)
            .ok()
    }

    /// Read the parameters of the mass-spring-damper from the graph. The graph
    /// must validate against the prototype schema and have the expected
    /// entities (`mass`, `spring`, `damper`).
    pub fn to_mass_spring_damper(&self) -> Result<MassSpringDamper, GraphConversionError> {
        let issues = self.validate(&Schema::mass_spring_damper());
        if !issues.is_empty() {
            return Err(GraphConversionError::Invalid(issues));
        }
        let get = |entity: &str, property: &str, unit| {
            self.value(entity, property, unit)
                .ok_or_else(|| GraphConversionError::Missing(format!("{entity}.{property}")))
        };
        let system = MassSpringDamper {
            mass_kg: get("mass", "mass", Unit::Kilogram)?,
            stiffness_n_per_m: get("spring", "stiffness", Unit::NewtonPerMetre)?,
            damping_n_s_per_m: get("damper", "damping", Unit::NewtonSecondPerMetre)?,
            x0_m: get("mass", "displacement", Unit::Metre)?,
            v0_m_per_s: get("mass", "velocity", Unit::MetrePerSecond)?,
        };
        system.validate().map_err(GraphConversionError::Param)?;
        Ok(system)
    }

    /// The Phase 1 world state for the same system, for the existing simulators.
    pub fn to_world_state(&self) -> Result<WorldState, GraphConversionError> {
        let system = self.to_mass_spring_damper()?;
        Ok(WorldState::from_mass_spring_damper(&system, self.version))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum GraphConversionError {
    Invalid(Vec<GraphIssue>),
    Missing(String),
    Param(ParamError),
}

impl fmt::Display for GraphConversionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GraphConversionError::Invalid(issues) => {
                write!(f, "graph is invalid: ")?;
                for (i, issue) in issues.iter().enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{issue}")?;
                }
                Ok(())
            }
            GraphConversionError::Missing(what) => write!(f, "graph is missing {what}"),
            GraphConversionError::Param(e) => write!(f, "invalid parameters: {e}"),
        }
    }
}

impl std::error::Error for GraphConversionError {}

// ---------------------------------------------------------------------------
// Transitions and history
// ---------------------------------------------------------------------------

/// One change to a graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Transition {
    SetProperty {
        entity: String,
        property: String,
        value: Quantity,
        provenance: Provenance,
        sigma: Option<f64>,
    },
    AddEntity {
        id: String,
        kind: String,
    },
    AddRelation(Relation),
    RemoveRelation(Relation),
    Bind {
        entity: String,
        binding: SimBinding,
    },
}

/// Apply transitions in order and return the next version of the graph.
/// All-or-nothing: the input is never changed, and if any transition or the
/// resulting graph has an issue, all issues are returned and no graph.
pub fn apply(
    graph: &WorldGraph,
    schema: &Schema,
    transitions: &[Transition],
) -> Result<WorldGraph, Vec<GraphIssue>> {
    let mut next = graph.clone();
    let mut issues = Vec::new();
    for t in transitions {
        match t {
            Transition::SetProperty {
                entity,
                property,
                value,
                provenance,
                sigma,
            } => match next.entities.get_mut(entity) {
                None => issues.push(GraphIssue::UnknownEntity(entity.clone())),
                Some(e) => {
                    let kind = e.kind.clone();
                    let before = issues.len();
                    check_value(schema, entity, &kind, property, value, *sigma, &mut issues);
                    check_provenance(schema, entity, &kind, property, provenance, &mut issues);
                    if issues.len() == before {
                        e.properties.insert(
                            property.clone(),
                            PropertyValue {
                                quantity: *value,
                                provenance: provenance.clone(),
                                sigma: *sigma,
                            },
                        );
                    }
                }
            },
            Transition::AddEntity { id, kind } => {
                if id.is_empty() {
                    issues.push(GraphIssue::EmptyId);
                } else if next.entities.contains_key(id) {
                    issues.push(GraphIssue::DuplicateEntity(id.clone()));
                } else if schema.kind(kind).is_none() {
                    issues.push(GraphIssue::UnknownKind {
                        entity: id.clone(),
                        kind: kind.clone(),
                    });
                } else {
                    next.entities.insert(
                        id.clone(),
                        GraphEntity {
                            kind: kind.clone(),
                            properties: BTreeMap::new(),
                            binding: None,
                        },
                    );
                }
            }
            Transition::AddRelation(r) => {
                if next.relations.contains(r) {
                    issues.push(GraphIssue::DuplicateRelation(r.clone()));
                } else {
                    next.relations.push(r.clone());
                    next.relations.sort();
                }
            }
            Transition::RemoveRelation(r) => match next.relations.iter().position(|x| x == r) {
                Some(i) => {
                    next.relations.remove(i);
                }
                None => issues.push(GraphIssue::MissingRelation(r.clone())),
            },
            Transition::Bind { entity, binding } => match next.entities.get_mut(entity) {
                Some(e) => e.binding = Some(binding.clone()),
                None => issues.push(GraphIssue::UnknownEntity(entity.clone())),
            },
        }
    }
    next.parent_version = Some(graph.version);
    next.version = graph.version + 1;
    issues.extend(next.validate(schema));
    if issues.is_empty() {
        Ok(next)
    } else {
        Err(issues)
    }
}

/// One committed step: the version it produced and the transitions that did it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryStep {
    pub version: u64,
    pub transitions: Vec<Transition>,
}

/// The base graph and every committed step. Any version can be rebuilt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphHistory {
    base: WorldGraph,
    steps: Vec<HistoryStep>,
    current: WorldGraph,
}

impl GraphHistory {
    /// Start a history. The base graph must validate.
    pub fn new(base: WorldGraph, schema: &Schema) -> Result<GraphHistory, Vec<GraphIssue>> {
        let issues = base.validate(schema);
        if !issues.is_empty() {
            return Err(issues);
        }
        Ok(GraphHistory {
            current: base.clone(),
            base,
            steps: vec![],
        })
    }

    pub fn current(&self) -> &WorldGraph {
        &self.current
    }

    pub fn steps(&self) -> &[HistoryStep] {
        &self.steps
    }

    /// Apply and record transitions. On error the history is unchanged.
    pub fn commit(
        &mut self,
        schema: &Schema,
        transitions: Vec<Transition>,
    ) -> Result<&WorldGraph, Vec<GraphIssue>> {
        let next = apply(&self.current, schema, &transitions)?;
        self.steps.push(HistoryStep {
            version: next.version,
            transitions,
        });
        self.current = next;
        Ok(&self.current)
    }

    /// Rebuild the graph at `version` by replaying the recorded steps.
    pub fn at(&self, version: u64, schema: &Schema) -> Option<WorldGraph> {
        if version == self.base.version {
            return Some(self.base.clone());
        }
        let mut g = self.base.clone();
        for step in &self.steps {
            g = apply(&g, schema, &step.transitions).ok()?;
            if g.version == version {
                return Some(g);
            }
        }
        None
    }
}

/// A property whose value or provenance differs between two graphs.
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyChange {
    pub entity: String,
    pub property: String,
    pub before: Option<PropertyValue>,
    pub after: Option<PropertyValue>,
}

/// Property-level differences from `a` to `b`, in entity and property order.
/// Structure (entities and relations) is not compared here.
pub fn diff_properties(a: &WorldGraph, b: &WorldGraph) -> Vec<PropertyChange> {
    let mut out = Vec::new();
    let ids: BTreeSet<&String> = a.entities.keys().chain(b.entities.keys()).collect();
    for id in ids {
        let (ea, eb) = (a.entities.get(id), b.entities.get(id));
        let names: BTreeSet<&String> = ea
            .iter()
            .flat_map(|e| e.properties.keys())
            .chain(eb.iter().flat_map(|e| e.properties.keys()))
            .collect();
        for name in names {
            let before = ea.and_then(|e| e.properties.get(name)).cloned();
            let after = eb.and_then(|e| e.properties.get(name)).cloned();
            if before != after {
                out.push(PropertyChange {
                    entity: id.clone(),
                    property: name.clone(),
                    before,
                    after,
                });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Observations update the world
// ---------------------------------------------------------------------------

/// Maps a normalized observation name to the entity property that records it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObservationMap {
    pub entries: Vec<(String, String, String)>,
}

impl ObservationMap {
    /// Observations of the normalizer that the prototype schema can hold.
    pub fn mass_spring_damper() -> ObservationMap {
        let e = |o: &str| (o.to_string(), "mass".to_string(), o.to_string());
        ObservationMap {
            entries: vec![
                e("settling_time"),
                e("energy_dissipated"),
                e("max_abs_displacement"),
                e("log_decrement"),
            ],
        }
    }
}

/// Transitions that record `observations` in the graph. Observation names not
/// in the map are skipped and returned in the second element, so nothing is
/// dropped silently. `provenance` says whether they are simulated or observed.
pub fn observation_transitions(
    map: &ObservationMap,
    observations: &[NamedQuantity],
    provenance: &Provenance,
    sigma: Option<f64>,
) -> (Vec<Transition>, Vec<String>) {
    let mut transitions = Vec::new();
    let mut skipped = Vec::new();
    for o in observations {
        match map.entries.iter().find(|(name, _, _)| name == &o.name) {
            Some((_, entity, property)) => transitions.push(Transition::SetProperty {
                entity: entity.clone(),
                property: property.clone(),
                value: o.quantity,
                provenance: provenance.clone(),
                sigma,
            }),
            None => skipped.push(o.name.clone()),
        }
    }
    (transitions, skipped)
}

// ---------------------------------------------------------------------------
// Consistency with a simulator
// ---------------------------------------------------------------------------

/// A parameter value read back from the simulator's own model.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportedProperty {
    pub entity: String,
    pub property: String,
    pub value: Quantity,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mismatch {
    pub entity: String,
    pub property: String,
    pub graph_value: f64,
    pub simulator_value: f64,
    pub rel_error: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ConsistencyReport {
    /// Properties whose graph and simulator values differ by more than the tolerance.
    pub mismatches: Vec<Mismatch>,
    /// Entities that the schema says the simulator needs but that have no binding.
    pub missing_bindings: Vec<String>,
    /// Reported properties that the graph does not have, or that have another unit.
    pub unmatched_reports: Vec<String>,
    /// Graph parameters that the simulator did not report, so were not checked.
    pub unchecked: Vec<String>,
}

impl ConsistencyReport {
    pub fn is_consistent(&self) -> bool {
        self.mismatches.is_empty()
            && self.missing_bindings.is_empty()
            && self.unmatched_reports.is_empty()
    }
}

/// Compare the graph's parameters and state with values read back from the
/// simulator model. `rel_tol` is the largest accepted relative difference
/// (absolute when the graph value is zero). Graph parameters that the
/// simulator did not report are listed in `unchecked`, not treated as matches.
pub fn check_consistency(
    graph: &WorldGraph,
    schema: &Schema,
    reported: &[ReportedProperty],
    rel_tol: f64,
) -> ConsistencyReport {
    let mut report = ConsistencyReport::default();
    for (id, e) in &graph.entities {
        if schema.kind(&e.kind).is_some_and(|k| k.simulated) && e.binding.is_none() {
            report.missing_bindings.push(id.clone());
        }
    }
    let mut checked = BTreeSet::new();
    for r in reported {
        let label = format!("{}.{}", r.entity, r.property);
        let Some(gv) = graph
            .value(&r.entity, &r.property, r.value.unit)
            .filter(|_| r.value.value.is_finite())
        else {
            report.unmatched_reports.push(label);
            continue;
        };
        checked.insert((r.entity.clone(), r.property.clone()));
        let denom = if gv == 0.0 { 1.0 } else { gv.abs() };
        let rel_error = (r.value.value - gv).abs() / denom;
        if rel_error > rel_tol {
            report.mismatches.push(Mismatch {
                entity: r.entity.clone(),
                property: r.property.clone(),
                graph_value: gv,
                simulator_value: r.value.value,
                rel_error,
            });
        }
    }
    for (id, e) in &graph.entities {
        let Some(def) = schema.kind(&e.kind) else {
            continue;
        };
        for p in def
            .properties
            .iter()
            .filter(|p| p.role != PropertyRole::Derived && e.properties.contains_key(&p.name))
        {
            if !checked.contains(&(id.clone(), p.name.clone())) {
                report.unchecked.push(format!("{id}.{}", p.name));
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys() -> MassSpringDamper {
        MassSpringDamper {
            mass_kg: 1.0,
            stiffness_n_per_m: 100.0,
            damping_n_s_per_m: 2.0,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        }
    }

    fn graph() -> WorldGraph {
        WorldGraph::from_mass_spring_damper(&sys(), 1, "test", "mujoco")
    }

    fn set_damping(c: f64) -> Transition {
        Transition::SetProperty {
            entity: "damper".into(),
            property: "damping".into(),
            value: Quantity {
                value: c,
                unit: Unit::NewtonSecondPerMetre,
            },
            provenance: Provenance::Asserted {
                source: "test".into(),
            },
            sigma: None,
        }
    }

    #[test]
    fn built_graph_validates_and_round_trips_to_the_system() {
        let g = graph();
        assert!(g.validate(&Schema::mass_spring_damper()).is_empty());
        assert_eq!(g.to_mass_spring_damper().unwrap(), sys());
        let ws = g.to_world_state().unwrap();
        assert_eq!(ws.to_mass_spring_damper().unwrap(), sys());
        let json = serde_json::to_string(&g).unwrap();
        let back: WorldGraph = serde_json::from_str(&json).unwrap();
        assert_eq!(back, g);
    }

    #[test]
    fn apply_creates_a_new_version_and_leaves_the_input_alone() {
        let g = graph();
        let before = g.clone();
        let n = apply(&g, &Schema::mass_spring_damper(), &[set_damping(5.0)]).unwrap();
        assert_eq!(g, before);
        assert_eq!((n.version, n.parent_version), (2, Some(1)));
        assert_eq!(
            n.value("damper", "damping", Unit::NewtonSecondPerMetre),
            Some(5.0)
        );
    }

    #[test]
    fn bad_transitions_report_every_issue_and_change_nothing() {
        let g = graph();
        let s = Schema::mass_spring_damper();
        let bad = [
            set_damping(-1.0),
            Transition::SetProperty {
                entity: "damper".into(),
                property: "damping".into(),
                value: Quantity {
                    value: 3.0,
                    unit: Unit::Newton,
                },
                provenance: Provenance::Asserted { source: "t".into() },
                sigma: None,
            },
            Transition::SetProperty {
                entity: "ghost".into(),
                property: "damping".into(),
                value: Quantity {
                    value: 3.0,
                    unit: Unit::NewtonSecondPerMetre,
                },
                provenance: Provenance::Asserted { source: "t".into() },
                sigma: None,
            },
            Transition::SetProperty {
                entity: "mass".into(),
                property: "colour".into(),
                value: Quantity {
                    value: 1.0,
                    unit: Unit::Metre,
                },
                provenance: Provenance::Asserted { source: "t".into() },
                sigma: None,
            },
        ];
        let issues = apply(&g, &s, &bad).unwrap_err();
        assert!(issues
            .iter()
            .any(|i| matches!(i, GraphIssue::OutOfRange { .. })));
        assert!(issues
            .iter()
            .any(|i| matches!(i, GraphIssue::WrongUnit { .. })));
        assert!(issues
            .iter()
            .any(|i| matches!(i, GraphIssue::UnknownEntity(_))));
        assert!(issues
            .iter()
            .any(|i| matches!(i, GraphIssue::UnknownProperty { .. })));
        assert_eq!(g, graph());
    }

    #[test]
    fn provenance_keeps_evidence_apart() {
        let g = graph();
        let s = Schema::mass_spring_damper();
        // A simulation may not assert a parameter.
        let t = Transition::SetProperty {
            entity: "damper".into(),
            property: "damping".into(),
            value: Quantity {
                value: 5.0,
                unit: Unit::NewtonSecondPerMetre,
            },
            provenance: Provenance::Simulated {
                run_id: "r1".into(),
            },
            sigma: None,
        };
        let issues = apply(&g, &s, &[t]).unwrap_err();
        assert!(matches!(issues[0], GraphIssue::ProvenanceNotAllowed { .. }));
        // A derived value may not be asserted.
        let t = Transition::SetProperty {
            entity: "mass".into(),
            property: "settling_time".into(),
            value: Quantity {
                value: 1.0,
                unit: Unit::Second,
            },
            provenance: Provenance::Asserted {
                source: "me".into(),
            },
            sigma: None,
        };
        assert!(apply(&g, &s, &[t]).is_err());
    }

    #[test]
    fn relations_are_checked_against_the_schema() {
        let g = graph();
        let s = Schema::mass_spring_damper();
        let r = Relation {
            kind: "attached_to".into(),
            from: "mass".into(),
            to: "support".into(),
        };
        let issues = apply(&g, &s, &[Transition::AddRelation(r)]).unwrap_err();
        assert!(issues
            .iter()
            .any(|i| matches!(i, GraphIssue::RelationEndpoint { .. })));
        let r = Relation {
            kind: "attached_to".into(),
            from: "spring".into(),
            to: "support".into(),
        };
        let issues = apply(&g, &s, &[Transition::RemoveRelation(r)]).unwrap_err();
        assert!(issues
            .iter()
            .any(|i| matches!(i, GraphIssue::RelationCount { .. })));
        let r = Relation {
            kind: "welded_to".into(),
            from: "spring".into(),
            to: "mass".into(),
        };
        let issues = apply(&g, &s, &[Transition::AddRelation(r)]).unwrap_err();
        assert!(issues
            .iter()
            .any(|i| matches!(i, GraphIssue::UnknownRelation(_))));
    }

    #[test]
    fn history_rebuilds_any_version_and_diffs_them() {
        let s = Schema::mass_spring_damper();
        let mut h = GraphHistory::new(graph(), &s).unwrap();
        h.commit(&s, vec![set_damping(4.0)]).unwrap();
        h.commit(&s, vec![set_damping(5.25)]).unwrap();
        assert!(h.commit(&s, vec![set_damping(-3.0)]).is_err());
        assert_eq!(h.current().version, 3);
        assert_eq!(h.steps().len(), 2);
        let v2 = h.at(2, &s).unwrap();
        assert_eq!(
            v2.value("damper", "damping", Unit::NewtonSecondPerMetre),
            Some(4.0)
        );
        assert_eq!(h.at(1, &s).unwrap(), graph());
        assert_eq!(h.at(3, &s).unwrap(), *h.current());
        assert!(h.at(9, &s).is_none());
        let d = diff_properties(&h.at(1, &s).unwrap(), h.current());
        assert_eq!(d.len(), 1);
        assert_eq!(
            (d[0].entity.as_str(), d[0].property.as_str()),
            ("damper", "damping")
        );
        // The whole history survives a JSON round trip.
        let back: GraphHistory = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        assert_eq!(back, h);
    }

    #[test]
    fn observations_update_derived_properties_with_provenance() {
        let s = Schema::mass_spring_damper();
        let obs = vec![
            NamedQuantity::new("settling_time", 1.41, Unit::Second).unwrap(),
            NamedQuantity::new("final_velocity", 0.0, Unit::MetrePerSecond).unwrap(),
        ];
        let prov = Provenance::Simulated {
            run_id: "run-1".into(),
        };
        let (ts, skipped) =
            observation_transitions(&ObservationMap::mass_spring_damper(), &obs, &prov, None);
        assert_eq!(skipped, vec!["final_velocity".to_string()]);
        let g = apply(&graph(), &s, &ts).unwrap();
        let v = &g.entities["mass"].properties["settling_time"];
        assert_eq!(v.provenance, prov);
        assert_eq!(v.quantity.value, 1.41);
        // The same value as a measurement keeps its own provenance.
        let meas = Provenance::Observed {
            observation_id: "bench-7".into(),
        };
        let (ts, _) = observation_transitions(
            &ObservationMap::mass_spring_damper(),
            &obs[..1],
            &meas,
            Some(0.02),
        );
        let g2 = apply(&g, &s, &ts).unwrap();
        assert_eq!(
            g2.entities["mass"].properties["settling_time"].provenance,
            meas
        );
        assert_eq!(
            g2.entities["mass"].properties["settling_time"].sigma,
            Some(0.02)
        );
    }

    #[test]
    fn consistency_detects_mismatch_missing_bindings_and_unchecked() {
        let s = Schema::mass_spring_damper();
        let q = |v, u| Quantity { value: v, unit: u };
        let rep = |e: &str, p: &str, v, u| ReportedProperty {
            entity: e.into(),
            property: p.into(),
            value: q(v, u),
        };
        let reported = vec![
            rep("mass", "mass", 1.0, Unit::Kilogram),
            rep("spring", "stiffness", 100.0, Unit::NewtonPerMetre),
            rep("damper", "damping", 2.5, Unit::NewtonSecondPerMetre),
            rep("damper", "colour", 1.0, Unit::Metre),
        ];
        let r = check_consistency(&graph(), &s, &reported, 1e-9);
        assert_eq!(r.mismatches.len(), 1);
        assert_eq!(r.mismatches[0].property, "damping");
        assert!((r.mismatches[0].rel_error - 0.25).abs() < 1e-12);
        assert_eq!(r.unmatched_reports, vec!["damper.colour".to_string()]);
        assert!(r.unchecked.contains(&"mass.displacement".to_string()));
        assert!(!r.is_consistent());

        let mut g = graph();
        g.entities.get_mut("spring").unwrap().binding = None;
        let r = check_consistency(&g, &s, &reported[..2], 1e-9);
        assert_eq!(r.missing_bindings, vec!["spring".to_string()]);
        let ok = graph();
        let r = check_consistency(&ok, &s, &[reported[0].clone(), reported[1].clone()], 1e-9);
        assert!(r.is_consistent());
        assert!(r.unchecked.contains(&"damper.damping".to_string()));
    }

    #[test]
    fn invalid_graphs_are_rejected_on_conversion() {
        let mut g = graph();
        g.entities
            .get_mut("mass")
            .unwrap()
            .properties
            .remove("mass");
        match g.to_mass_spring_damper() {
            Err(GraphConversionError::Invalid(i)) => {
                assert!(i
                    .iter()
                    .any(|x| matches!(x, GraphIssue::MissingProperty { .. })))
            }
            other => panic!("unexpected {other:?}"),
        }
        let mut h = graph();
        h.schema_id = "other".into();
        assert!(h.to_world_state().is_err());
    }

    #[test]
    fn the_graph_is_not_tied_to_one_system() {
        let chain = Schema::two_mass_chain();
        let g = WorldGraph::two_mass_chain([1.0, 2.0], [100.0, 50.0], [0.1, 0.0], 1, "test");
        assert!(g.validate(&chain).is_empty(), "{:?}", g.validate(&chain));
        // The same graph is not a mass-spring-damper, and is refused by that schema and conversion.
        assert!(!g.validate(&Schema::mass_spring_damper()).is_empty());
        assert!(g.to_mass_spring_damper().is_err());
        // Transitions, history and provenance work unchanged on the new schema.
        let mut h = GraphHistory::new(g, &chain).unwrap();
        let set = |entity: &str, property: &str, v: f64, unit| Transition::SetProperty {
            entity: entity.into(),
            property: property.into(),
            value: Quantity { value: v, unit },
            provenance: Provenance::Asserted {
                source: "test".into(),
            },
            sigma: None,
        };
        h.commit(
            &chain,
            vec![set("spring_b", "stiffness", 75.0, Unit::NewtonPerMetre)],
        )
        .unwrap();
        // A spring has no damping in this schema, and stiffness must stay positive.
        assert!(h
            .commit(
                &chain,
                vec![set("spring_a", "damping", 1.0, Unit::NewtonSecondPerMetre)]
            )
            .is_err());
        assert!(h
            .commit(
                &chain,
                vec![set("spring_a", "stiffness", 0.0, Unit::NewtonPerMetre)]
            )
            .is_err());
        // A spring must stay attached at both ends.
        let cut = Relation {
            kind: "attached_to".into(),
            from: "spring_b".into(),
            to: "mass_b".into(),
        };
        assert!(h
            .commit(&chain, vec![Transition::RemoveRelation(cut)])
            .is_err());
        assert_eq!(h.current().version, 2);
        assert_eq!(
            h.at(1, &chain)
                .unwrap()
                .value("spring_b", "stiffness", Unit::NewtonPerMetre),
            Some(50.0)
        );
        // Consistency reports every simulated kind without a binding; this schema has none.
        let r = check_consistency(h.current(), &chain, &[], 1e-9);
        assert!(r.missing_bindings.is_empty());
        assert!(r.unchecked.contains(&"mass_a.mass".to_string()));
    }

    #[test]
    fn graph_stays_coherent_across_simulation_iterations() {
        use crate::baseline::SimConfig;
        use crate::orchestrator::{BaselineSimulator, Simulator};
        use crate::record::RunOutcome;
        let s = Schema::mass_spring_damper();
        let map = ObservationMap::mass_spring_damper();
        let cfg = SimConfig {
            dt_s: 1e-3,
            t_end_s: 10.0,
        };
        let mut h = GraphHistory::new(graph(), &s).unwrap();
        let mut settling = Vec::new();
        for (i, c) in [3.0, 4.5, 5.25].into_iter().enumerate() {
            // Iteration step 1: the proposed parameter, asserted.
            h.commit(&s, vec![set_damping(c)]).unwrap();
            // Iteration step 2: simulate the current graph, record the results as simulated.
            let ws = h.current().to_world_state().unwrap();
            let run = BaselineSimulator.simulate(&ws, &cfg);
            let RunOutcome::Completed { observations, .. } = run.outcome else {
                panic!("run failed");
            };
            let prov = Provenance::Simulated {
                run_id: format!("iter-{i}"),
            };
            let (ts, _) = observation_transitions(&map, &observations, &prov, None);
            h.commit(&s, ts).unwrap();
            settling.push(
                h.current()
                    .value("mass", "settling_time", Unit::Second)
                    .unwrap(),
            );
        }
        assert_eq!(h.current().version, 7);
        assert!(h.current().validate(&s).is_empty());
        // More damping settles faster over this range.
        assert!(settling[0] > settling[1] && settling[1] > settling[2]);
        // Every past version can be rebuilt and still validates.
        for v in 1..=7 {
            let g = h.at(v, &s).unwrap();
            assert_eq!(g.version, v);
            assert!(g.validate(&s).is_empty());
        }
        // Parameters stay asserted and results stay simulated, in the latest version.
        let latest = h.current();
        assert!(matches!(
            latest.entities["damper"].properties["damping"].provenance,
            Provenance::Asserted { .. }
        ));
        assert_eq!(
            latest.entities["mass"].properties["settling_time"].provenance,
            Provenance::Simulated {
                run_id: "iter-2".into()
            }
        );
    }
}

//! Minimal explicit world-state schema.
//!
//! This is the Phase 1 schema: just enough to describe the one-dimensional
//! mass-spring-damper system, with units, identities, relationships, and a
//! version. It is not the Phase 3 world model. It does not update itself from
//! observations and holds no learned components.
//!
//! Frame convention (from `docs/prototype-spec.md`): one axis, equilibrium at
//! the origin, positive displacement is spring extension.

use crate::reference::{MassSpringDamper, ParamError};
use crate::units::{Quantity, Unit, UnitError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

/// Version of this schema's layout. Increment on any incompatible change.
pub const WORLD_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoordinateFrame {
    pub axis: String,
    pub origin: String,
    pub positive_direction: String,
}

impl CoordinateFrame {
    /// The frame used by the mass-spring-damper specification.
    pub fn mass_spring_damper() -> Self {
        CoordinateFrame {
            axis: "single translational axis through the support and the mass".to_string(),
            origin: "mass position at spring equilibrium".to_string(),
            positive_direction: "direction of spring extension".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum EntityKind {
    /// Immovable anchor for the spring and the damper.
    FixedSupport,
    PointMass {
        mass: Quantity,
        displacement: Quantity,
        velocity: Quantity,
    },
    LinearSpring {
        stiffness: Quantity,
        /// Ids of the two connected entities.
        ends: [String; 2],
    },
    LinearDamper {
        damping: Quantity,
        ends: [String; 2],
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    #[serde(flatten)]
    pub kind: EntityKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldState {
    pub schema_version: u32,
    /// Version of this particular state.
    pub state_version: u64,
    /// Version this state was derived from, if any.
    pub parent_state_version: Option<u64>,
    pub frame: CoordinateFrame,
    pub entities: Vec<Entity>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorldError {
    UnsupportedSchemaVersion(u32),
    EmptyFrameField(&'static str),
    DuplicateId(String),
    EmptyId,
    UnknownEntity(String),
    Unit { entity: String, error: UnitError },
    NotAMassSpringDamper(&'static str),
    Param(ParamError),
}

impl fmt::Display for WorldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorldError::UnsupportedSchemaVersion(v) => {
                write!(f, "unsupported world schema version {v}")
            }
            WorldError::EmptyFrameField(name) => write!(f, "frame field {name} is empty"),
            WorldError::DuplicateId(id) => write!(f, "duplicate entity id {id:?}"),
            WorldError::EmptyId => write!(f, "entity id is empty"),
            WorldError::UnknownEntity(id) => write!(f, "reference to unknown entity {id:?}"),
            WorldError::Unit { entity, error } => write!(f, "entity {entity:?}: {error}"),
            WorldError::NotAMassSpringDamper(why) => {
                write!(f, "not a mass-spring-damper system: {why}")
            }
            WorldError::Param(e) => write!(f, "invalid parameters: {e}"),
        }
    }
}

impl std::error::Error for WorldError {}

impl From<ParamError> for WorldError {
    fn from(e: ParamError) -> Self {
        WorldError::Param(e)
    }
}

fn check_unit(entity: &str, q: &Quantity, unit: Unit) -> Result<f64, WorldError> {
    q.in_unit(unit).map_err(|error| WorldError::Unit {
        entity: entity.to_string(),
        error,
    })
}

impl WorldState {
    /// Build the world state for a mass-spring-damper system.
    pub fn from_mass_spring_damper(system: &MassSpringDamper, state_version: u64) -> WorldState {
        let q = |value, unit| Quantity { value, unit };
        let (support, mass) = ("support".to_string(), "mass".to_string());
        WorldState {
            schema_version: WORLD_SCHEMA_VERSION,
            state_version,
            parent_state_version: None,
            frame: CoordinateFrame::mass_spring_damper(),
            entities: vec![
                Entity {
                    id: support.clone(),
                    kind: EntityKind::FixedSupport,
                },
                Entity {
                    id: mass.clone(),
                    kind: EntityKind::PointMass {
                        mass: q(system.mass_kg, Unit::Kilogram),
                        displacement: q(system.x0_m, Unit::Metre),
                        velocity: q(system.v0_m_per_s, Unit::MetrePerSecond),
                    },
                },
                Entity {
                    id: "spring".to_string(),
                    kind: EntityKind::LinearSpring {
                        stiffness: q(system.stiffness_n_per_m, Unit::NewtonPerMetre),
                        ends: [support.clone(), mass.clone()],
                    },
                },
                Entity {
                    id: "damper".to_string(),
                    kind: EntityKind::LinearDamper {
                        damping: q(system.damping_n_s_per_m, Unit::NewtonSecondPerMetre),
                        ends: [support, mass],
                    },
                },
            ],
        }
    }

    /// Structural and unit checks that hold for any state of this schema.
    pub fn validate(&self) -> Result<(), WorldError> {
        if self.schema_version != WORLD_SCHEMA_VERSION {
            return Err(WorldError::UnsupportedSchemaVersion(self.schema_version));
        }
        for (name, value) in [
            ("axis", &self.frame.axis),
            ("origin", &self.frame.origin),
            ("positive_direction", &self.frame.positive_direction),
        ] {
            if value.trim().is_empty() {
                return Err(WorldError::EmptyFrameField(name));
            }
        }
        let mut ids = BTreeSet::new();
        for e in &self.entities {
            if e.id.is_empty() {
                return Err(WorldError::EmptyId);
            }
            if !ids.insert(e.id.as_str()) {
                return Err(WorldError::DuplicateId(e.id.clone()));
            }
        }
        for e in &self.entities {
            match &e.kind {
                EntityKind::FixedSupport => {}
                EntityKind::PointMass {
                    mass,
                    displacement,
                    velocity,
                } => {
                    check_unit(&e.id, mass, Unit::Kilogram)?;
                    check_unit(&e.id, displacement, Unit::Metre)?;
                    check_unit(&e.id, velocity, Unit::MetrePerSecond)?;
                }
                EntityKind::LinearSpring { stiffness, ends } => {
                    check_unit(&e.id, stiffness, Unit::NewtonPerMetre)?;
                    self.check_ends(&ids, ends)?;
                }
                EntityKind::LinearDamper { damping, ends } => {
                    check_unit(&e.id, damping, Unit::NewtonSecondPerMetre)?;
                    self.check_ends(&ids, ends)?;
                }
            }
        }
        Ok(())
    }

    fn check_ends(&self, ids: &BTreeSet<&str>, ends: &[String; 2]) -> Result<(), WorldError> {
        for end in ends {
            if !ids.contains(end.as_str()) {
                return Err(WorldError::UnknownEntity(end.clone()));
            }
        }
        Ok(())
    }

    /// Interpret this state as a mass-spring-damper system. Requires exactly
    /// one support, one mass, one spring, and one damper, with the spring and
    /// the damper each connecting the mass to the support.
    pub fn to_mass_spring_damper(&self) -> Result<MassSpringDamper, WorldError> {
        self.validate()?;
        let (mut supports, mut masses, mut springs, mut dampers) = (vec![], vec![], vec![], vec![]);
        for e in &self.entities {
            match &e.kind {
                EntityKind::FixedSupport => supports.push(e),
                EntityKind::PointMass { .. } => masses.push(e),
                EntityKind::LinearSpring { .. } => springs.push(e),
                EntityKind::LinearDamper { .. } => dampers.push(e),
            }
        }
        if supports.len() != 1 || masses.len() != 1 || springs.len() != 1 || dampers.len() != 1 {
            return Err(WorldError::NotAMassSpringDamper(
                "expected exactly one support, mass, spring, and damper",
            ));
        }
        let (support, mass) = (supports[0], masses[0]);
        let connects = |ends: &[String; 2]| {
            (ends[0] == support.id && ends[1] == mass.id)
                || (ends[0] == mass.id && ends[1] == support.id)
        };
        let (
            EntityKind::PointMass {
                mass: m,
                displacement,
                velocity,
            },
            EntityKind::LinearSpring {
                stiffness,
                ends: spring_ends,
            },
            EntityKind::LinearDamper {
                damping,
                ends: damper_ends,
            },
        ) = (&mass.kind, &springs[0].kind, &dampers[0].kind)
        else {
            unreachable!("kinds were sorted above");
        };
        if !connects(spring_ends) || !connects(damper_ends) {
            return Err(WorldError::NotAMassSpringDamper(
                "spring and damper must each connect the mass and the support",
            ));
        }
        let system = MassSpringDamper {
            mass_kg: check_unit(&mass.id, m, Unit::Kilogram)?,
            stiffness_n_per_m: check_unit(&springs[0].id, stiffness, Unit::NewtonPerMetre)?,
            damping_n_s_per_m: check_unit(&dampers[0].id, damping, Unit::NewtonSecondPerMetre)?,
            x0_m: check_unit(&mass.id, displacement, Unit::Metre)?,
            v0_m_per_s: check_unit(&mass.id, velocity, Unit::MetrePerSecond)?,
        };
        system.validate()?;
        Ok(system)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baseline() -> MassSpringDamper {
        MassSpringDamper {
            mass_kg: 1.0,
            stiffness_n_per_m: 100.0,
            damping_n_s_per_m: 2.0,
            x0_m: 0.1,
            v0_m_per_s: 0.0,
        }
    }

    fn state() -> WorldState {
        WorldState::from_mass_spring_damper(&baseline(), 0)
    }

    #[test]
    fn round_trips_through_the_system_type() {
        let s = state();
        s.validate().unwrap();
        assert_eq!(s.to_mass_spring_damper(), Ok(baseline()));
    }

    #[test]
    fn round_trips_through_json() {
        let s = state();
        let json = serde_json::to_string_pretty(&s).unwrap();
        let back: WorldState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);
        assert!(json.contains("\"type\": \"PointMass\""));
        assert!(json.contains("\"unit\": \"N s/m\""));
    }

    #[test]
    fn rejects_unknown_schema_version() {
        let mut s = state();
        s.schema_version = 99;
        assert_eq!(s.validate(), Err(WorldError::UnsupportedSchemaVersion(99)));
    }

    #[test]
    fn rejects_duplicate_and_empty_ids() {
        let mut s = state();
        s.entities[1].id = "support".to_string();
        assert_eq!(s.validate(), Err(WorldError::DuplicateId("support".into())));
        let mut s = state();
        s.entities[0].id = String::new();
        assert_eq!(s.validate(), Err(WorldError::EmptyId));
    }

    #[test]
    fn rejects_dangling_references() {
        let mut s = state();
        if let EntityKind::LinearSpring { ends, .. } = &mut s.entities[2].kind {
            ends[1] = "ghost".to_string();
        }
        assert_eq!(s.validate(), Err(WorldError::UnknownEntity("ghost".into())));
    }

    #[test]
    fn rejects_wrong_units_and_non_finite_values() {
        let mut s = state();
        if let EntityKind::PointMass { mass, .. } = &mut s.entities[1].kind {
            mass.unit = Unit::Newton;
        }
        assert!(matches!(s.validate(), Err(WorldError::Unit { .. })));
        let mut s = state();
        if let EntityKind::PointMass { velocity, .. } = &mut s.entities[1].kind {
            velocity.value = f64::NAN;
        }
        assert!(matches!(
            s.validate(),
            Err(WorldError::Unit {
                error: UnitError::NotFinite,
                ..
            })
        ));
    }

    #[test]
    fn rejects_empty_frame_fields() {
        let mut s = state();
        s.frame.origin = "  ".to_string();
        assert_eq!(s.validate(), Err(WorldError::EmptyFrameField("origin")));
    }

    #[test]
    fn conversion_requires_exactly_the_expected_entities() {
        let mut s = state();
        s.entities.pop(); // remove damper
        assert!(matches!(
            s.to_mass_spring_damper(),
            Err(WorldError::NotAMassSpringDamper(_))
        ));
        let mut s = state();
        let extra = s.entities[1].clone();
        s.entities.push(Entity {
            id: "mass2".into(),
            ..extra
        });
        assert!(matches!(
            s.to_mass_spring_damper(),
            Err(WorldError::NotAMassSpringDamper(_))
        ));
    }

    #[test]
    fn conversion_requires_spring_and_damper_to_connect_mass_and_support() {
        let mut s = state();
        if let EntityKind::LinearDamper { ends, .. } = &mut s.entities[3].kind {
            *ends = ["mass".to_string(), "mass".to_string()];
        }
        assert!(matches!(
            s.to_mass_spring_damper(),
            Err(WorldError::NotAMassSpringDamper(_))
        ));
    }

    #[test]
    fn conversion_accepts_either_end_order_and_rejects_invalid_physics() {
        let mut s = state();
        if let EntityKind::LinearSpring { ends, .. } = &mut s.entities[2].kind {
            ends.swap(0, 1);
        }
        assert_eq!(s.to_mass_spring_damper(), Ok(baseline()));
        let mut s = state();
        if let EntityKind::PointMass { mass, .. } = &mut s.entities[1].kind {
            mass.value = 0.0;
        }
        assert_eq!(
            s.to_mass_spring_damper(),
            Err(WorldError::Param(ParamError::MassNotPositive))
        );
    }

    #[test]
    fn unknown_entity_type_fails_to_deserialize() {
        let json = r#"{"id":"x","type":"Teapot"}"#;
        assert!(serde_json::from_str::<Entity>(json).is_err());
    }
}

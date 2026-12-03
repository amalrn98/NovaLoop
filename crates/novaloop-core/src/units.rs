//! Quantities with explicit SI units.
//!
//! Only the units this project uses are defined. There are no prefixes and no
//! conversions: a value is stored in the exact unit named beside it, and a
//! consumer must ask for the unit it expects. A mismatch is an error and is
//! never silently converted. New units are added to `Unit` when needed.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Exponents of the SI base dimensions `[mass (kg), length (m), time (s)]`.
pub type Dimension = [i8; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[serde(rename = "kg")]
    Kilogram,
    #[serde(rename = "m")]
    Metre,
    #[serde(rename = "s")]
    Second,
    #[serde(rename = "m/s")]
    MetrePerSecond,
    #[serde(rename = "N")]
    Newton,
    #[serde(rename = "N/m")]
    NewtonPerMetre,
    #[serde(rename = "N s/m")]
    NewtonSecondPerMetre,
    #[serde(rename = "J")]
    Joule,
    /// Pure number, for example a damping ratio or a logarithmic decrement.
    #[serde(rename = "1")]
    Dimensionless,
}

impl Unit {
    pub fn symbol(self) -> &'static str {
        match self {
            Unit::Kilogram => "kg",
            Unit::Metre => "m",
            Unit::Second => "s",
            Unit::MetrePerSecond => "m/s",
            Unit::Newton => "N",
            Unit::NewtonPerMetre => "N/m",
            Unit::NewtonSecondPerMetre => "N s/m",
            Unit::Joule => "J",
            Unit::Dimensionless => "1",
        }
    }

    /// Dimension as exponents of `[kg, m, s]`.
    pub fn dimension(self) -> Dimension {
        match self {
            Unit::Kilogram => [1, 0, 0],
            Unit::Metre => [0, 1, 0],
            Unit::Second => [0, 0, 1],
            Unit::MetrePerSecond => [0, 1, -1],
            Unit::Newton => [1, 1, -2],
            Unit::NewtonPerMetre => [1, 0, -2],
            Unit::NewtonSecondPerMetre => [1, 0, -1],
            Unit::Joule => [1, 2, -2],
            Unit::Dimensionless => [0, 0, 0],
        }
    }
}

impl fmt::Display for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.symbol())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitError {
    NotFinite,
    Mismatch { expected: Unit, found: Unit },
}

impl fmt::Display for UnitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnitError::NotFinite => write!(f, "quantity value must be finite"),
            UnitError::Mismatch { expected, found } => {
                write!(f, "expected unit {expected}, found {found}")
            }
        }
    }
}

impl std::error::Error for UnitError {}

/// A finite value with its unit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Quantity {
    pub value: f64,
    pub unit: Unit,
}

impl Quantity {
    /// Create a quantity. Rejects NaN and infinities.
    pub fn new(value: f64, unit: Unit) -> Result<Self, UnitError> {
        if value.is_finite() {
            Ok(Quantity { value, unit })
        } else {
            Err(UnitError::NotFinite)
        }
    }

    /// The value, if and only if the quantity is stored in exactly `unit`.
    pub fn in_unit(&self, unit: Unit) -> Result<f64, UnitError> {
        if !self.value.is_finite() {
            return Err(UnitError::NotFinite);
        }
        if self.unit != unit {
            return Err(UnitError::Mismatch {
                expected: unit,
                found: self.unit,
            });
        }
        Ok(self.value)
    }
}

/// A quantity with a name, for lists of observations and parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedQuantity {
    pub name: String,
    pub quantity: Quantity,
}

impl NamedQuantity {
    pub fn new(name: &str, value: f64, unit: Unit) -> Result<Self, UnitError> {
        Ok(NamedQuantity {
            name: name.to_string(),
            quantity: Quantity::new(value, unit)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_are_consistent_with_definitions() {
        // N = kg m s^-2, N/m = kg s^-2, N s/m = kg s^-1, J = N m.
        let n = Unit::Newton.dimension();
        let add = |a: Dimension, b: Dimension| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
        let neg = |a: Dimension| [-a[0], -a[1], -a[2]];
        assert_eq!(n, [1, 1, -2]);
        assert_eq!(
            Unit::NewtonPerMetre.dimension(),
            add(n, neg(Unit::Metre.dimension()))
        );
        assert_eq!(
            Unit::NewtonSecondPerMetre.dimension(),
            add(Unit::NewtonPerMetre.dimension(), Unit::Second.dimension())
        );
        assert_eq!(Unit::Joule.dimension(), add(n, Unit::Metre.dimension()));
        assert_eq!(
            Unit::MetrePerSecond.dimension(),
            add(Unit::Metre.dimension(), neg(Unit::Second.dimension()))
        );
    }

    #[test]
    fn rejects_non_finite_values() {
        assert_eq!(
            Quantity::new(f64::NAN, Unit::Metre),
            Err(UnitError::NotFinite)
        );
        assert_eq!(
            Quantity::new(f64::INFINITY, Unit::Metre),
            Err(UnitError::NotFinite)
        );
        assert!(Quantity::new(0.0, Unit::Metre).is_ok());
    }

    #[test]
    fn unit_mismatch_is_an_error_not_a_conversion() {
        let q = Quantity::new(2.0, Unit::Metre).unwrap();
        assert_eq!(q.in_unit(Unit::Metre), Ok(2.0));
        assert_eq!(
            q.in_unit(Unit::Second),
            Err(UnitError::Mismatch {
                expected: Unit::Second,
                found: Unit::Metre
            })
        );
    }

    #[test]
    fn serializes_with_symbol() {
        let q = Quantity::new(100.0, Unit::NewtonPerMetre).unwrap();
        let json = serde_json::to_string(&q).unwrap();
        assert_eq!(json, r#"{"value":100.0,"unit":"N/m"}"#);
        let back: Quantity = serde_json::from_str(&json).unwrap();
        assert_eq!(back, q);
        assert!(serde_json::from_str::<Quantity>(r#"{"value":1.0,"unit":"furlong"}"#).is_err());
    }

    #[test]
    fn symbols_match_serialized_names() {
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
            let json = serde_json::to_string(&u).unwrap();
            assert_eq!(json, format!("\"{}\"", u.symbol()));
        }
    }
}

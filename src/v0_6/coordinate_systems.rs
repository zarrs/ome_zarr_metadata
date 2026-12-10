//! "coordinateSystems" and "axes" metadata.
//!
//! <https://ngff.openmicroscopy.org/specifications/0.6/#coordinate-systems-md>.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use validatrix::{Accumulator, DiagnosticError, Level, Validate};

use crate::NDim;
pub use crate::v0_5::{AxisUnit, AxisUnitSpace, AxisUnitTime};

/// [`Axis`] `type` metadata. Represents the type of an axis.
#[non_exhaustive]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum AxisType {
    /// The `array` axis type. Always discrete.
    Array,
    /// The `space` axis type.
    Space,
    /// The `time` axis type.
    Time,
    /// The `channel` axis type.
    Channel,
    /// The `coordinate` axis type, for the vector dimension of a coordinate field.
    Coordinate,
    /// The `displacement` axis type, for the vector dimension of a displacement field.
    Displacement,
    /// A custom axis type.
    #[serde(untagged)]
    Custom(String),
}

impl AxisType {
    /// Whether this axis type is inherently discrete.
    pub fn must_be_discrete(&self) -> bool {
        matches!(self, Self::Array)
    }
}

impl From<crate::v0_5::AxisType> for AxisType {
    fn from(value: crate::v0_5::AxisType) -> Self {
        match value {
            crate::v0_5::AxisType::Space => Self::Space,
            crate::v0_5::AxisType::Time => Self::Time,
            crate::v0_5::AxisType::Channel => Self::Channel,
            crate::v0_5::AxisType::Custom(s) => Self::Custom(s),
        }
    }
}

/// `axis` element metadata. Represents a dimension (axis) of a coordinate system.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Axis {
    /// The name for this dimension. Must be non-empty and unique within the coordinate system.
    pub name: String,
    /// The optional type of this dimension.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<AxisType>,
    /// Whether this axis is discrete (i.e. should not be interpolated).
    ///
    /// Prefer [`Axis::is_discrete`], which accounts for `array` axes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discrete: Option<bool>,
    /// The optional physical unit of this dimension.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<AxisUnit>,
    /// A longer name or description of the axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_name: Option<String>,
}

impl Axis {
    /// Whether this axis is discrete: either explicitly, or because it is an `array` axis.
    pub fn is_discrete(&self) -> bool {
        self.r#type.as_ref().is_some_and(AxisType::must_be_discrete)
            || self.discrete.unwrap_or(false)
    }
}

impl Validate for Axis {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        if self.name.is_empty() {
            accum.diagnose_at("name", Level::Error, "empty axis name")?;
        }
        if self.discrete == Some(false) {
            match self.r#type {
                Some(AxisType::Array) => {
                    accum.diagnose_at("discrete", Level::Error, "array axes are discrete")?;
                }
                Some(AxisType::Channel) => {
                    accum.diagnose_at(
                        "discrete",
                        Level::Warning,
                        "channel axes are usually discrete",
                    )?;
                }
                Some(AxisType::Coordinate) => {
                    accum.diagnose_at(
                        "discrete",
                        Level::Warning,
                        "coordinate axes are usually discrete",
                    )?;
                }
                Some(AxisType::Displacement) => {
                    accum.diagnose_at(
                        "discrete",
                        Level::Warning,
                        "displacement axes are usually discrete",
                    )?;
                }
                _ => (),
            }
        }
        let (Some(t), Some(u)) = (&self.r#type, &self.unit) else {
            return Ok(());
        };
        match u {
            AxisUnit::Space(u) if t != &AxisType::Space => {
                accum.diagnose_at(
                    "unit",
                    Level::Warning,
                    format_args!("got space unit {u:?} for {t:?} axis"),
                )?;
            }
            AxisUnit::Time(u) if t != &AxisType::Time => {
                accum.diagnose_at(
                    "unit",
                    Level::Warning,
                    format_args!("got time unit {u:?} for {t:?} axis"),
                )?;
            }
            _ => (),
        }
        Ok(())
    }
}

impl From<crate::v0_5::Axis> for Axis {
    fn from(value: crate::v0_5::Axis) -> Self {
        Self {
            name: value.name,
            r#type: value.r#type.map(Into::into),
            discrete: None,
            unit: value.unit,
            long_name: None,
        }
    }
}

/// A named coordinate system, described by its axes.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CoordinateSystem {
    /// Name of the coordinate system. Must be non-empty and unique among coordinate systems in a document.
    pub name: String,
    /// Ordered axes of the coordinate system.
    pub axes: Vec<Axis>,
}

impl NDim for CoordinateSystem {
    fn ndim(&self) -> usize {
        self.axes.len()
    }
}

impl Validate for CoordinateSystem {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        if self.name.is_empty() {
            accum.diagnose_at("name", Level::Error, "empty coordinate system name")?;
        }
        accum.with_key("axes", |a| valid_axes(a, &self.axes))?;
        Ok(())
    }
}

fn valid_axes(accum: &mut Accumulator, axes: &[Axis]) -> Result<(), DiagnosticError> {
    let mut names = BTreeSet::new();
    for (idx, axis) in axes.iter().enumerate() {
        accum.with_key(idx, |a| {
            axis.validate_inner(a)?;
            if !names.insert(axis.name.as_str()) {
                a.diagnose(
                    Level::Error,
                    format_args!("duplicate axis name '{}'", axis.name),
                )?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Validate the rank and axis ordering required for multiscale images.
pub(crate) fn validate_multiscale_axes(
    accum: &mut Accumulator,
    axes: &[Axis],
) -> Result<(), DiagnosticError> {
    if axes.len() < 2 || axes.len() > 5 {
        accum.diagnose(
            Level::Error,
            format_args!("got {} axes, expected 2-5", axes.len()),
        )?;
    }

    let mut done_time = false;
    let mut done_channel_custom = false;
    let mut n_space = 0;
    let mut n_array = 0;

    for (idx, ax) in axes.iter().enumerate() {
        match ax.r#type {
            Some(AxisType::Space) => {
                if n_array > 0 {
                    accum.diagnose_at(idx, Level::Error, "cannot mix space and array axes")?;
                }
                n_space += 1;
                if n_space > 3 {
                    accum.diagnose_at(
                        idx,
                        Level::Error,
                        format_args!("at least {n_space} space axes, should be max 3"),
                    )?;
                }
                done_time = true;
                done_channel_custom = true;
            }
            Some(AxisType::Array) => {
                if n_space > 0 {
                    accum.diagnose_at(idx, Level::Error, "cannot mix array and space axes")?;
                }
                n_array += 1;
                done_time = true;
                done_channel_custom = true;
            }
            Some(AxisType::Time) => {
                if done_time || done_channel_custom || n_space > 0 || n_array > 0 {
                    accum.diagnose_at(idx, Level::Error, "unexpected time axis")?;
                }
                done_time = true;
            }
            None
            | Some(AxisType::Channel)
            | Some(AxisType::Coordinate)
            | Some(AxisType::Displacement)
            | Some(AxisType::Custom(_)) => {
                if done_channel_custom || n_space > 0 || n_array > 0 {
                    accum.diagnose_at(
                        idx,
                        Level::Error,
                        "unexpected channel/custom/unknown axis",
                    )?;
                }
                done_channel_custom = true;
                done_time = true;
            }
        }
    }
    if n_array > 0 {
        if n_array < 2 {
            accum.diagnose(
                Level::Error,
                format_args!("got {n_array} array axes, expected at least 2"),
            )?;
        }
    } else if n_space < 2 {
        accum.diagnose(
            Level::Error,
            format_args!("got {n_space} space axes, expected 2-3"),
        )?;
    }
    Ok(())
}

/// Validate a list of coordinate systems, including uniqueness of names.
pub(crate) fn validate_coordinate_systems(
    accum: &mut Accumulator,
    systems: &[CoordinateSystem],
) -> Result<(), DiagnosticError> {
    accum.validate_iter(systems)?;
    let mut names = BTreeSet::default();
    for (idx, cs) in systems.iter().enumerate() {
        if !names.insert(cs.name.as_str()) {
            accum.with_keys(&[idx.into(), "name".into()], |a| {
                a.diagnose(
                    Level::Error,
                    format_args!("duplicate coordinate system name '{}'", cs.name),
                )
            })?;
        }
    }
    Ok(())
}

/// Find a coordinate system by name.
pub(crate) fn find_system<'a>(
    systems: &'a [CoordinateSystem],
    name: &str,
) -> Option<&'a CoordinateSystem> {
    systems.iter().find(|cs| cs.name == name)
}

#[cfg(test)]
mod tests {
    use validatrix::{Policy, Validator};

    use super::*;

    #[test]
    fn no_duplicate_axis_diagnostics() {
        let cs: CoordinateSystem = serde_json::from_str(
            r#"{"name":"a","axes":[{"name":"","type":"space"},{"name":"x","type":"space"}]}"#,
        )
        .unwrap();
        let err = Validator::new(Policy::DEFAULT).validate(cs).unwrap_err();
        assert_eq!(err.len(), 1, "{err}");
    }

    #[test]
    fn array_axis_discrete_false_errors() {
        let ax = Axis {
            name: "i".into(),
            r#type: Some(AxisType::Array),
            discrete: Some(false),
            unit: None,
            long_name: None,
        };
        assert!(ax.is_discrete());
        assert!(ax.validate().is_err());
    }

    #[test]
    fn channel_axis_discrete_false_warns() {
        let strict = Validator::new(Policy::new(Level::Warning, Level::Warning, Level::MAX));
        let ax = Axis {
            name: "c".into(),
            r#type: Some(AxisType::Channel),
            discrete: Some(false),
            unit: None,
            long_name: None,
        };
        assert!(!ax.is_discrete());
        ax.validate().unwrap();
        let err = strict.validate(ax).unwrap_err();
        assert_eq!(err.len(), 1, "{err}");
        assert!(
            err.to_string()
                .contains("channel axes are usually discrete"),
            "{err}"
        );
    }

    #[test]
    fn axis_unit_mismatch_warns() {
        let strict = Validator::new(Policy::new(Level::Warning, Level::Warning, Level::MAX));
        let ax = Axis {
            name: "t".into(),
            r#type: Some(AxisType::Time),
            discrete: None,
            unit: Some(AxisUnit::Space(AxisUnitSpace::Meter)),
            long_name: None,
        };
        ax.validate().unwrap();
        let err = strict.validate(ax).unwrap_err();
        assert_eq!(err.len(), 1, "{err}");
        assert!(err.to_string().contains("space unit"), "{err}");
    }

    #[test]
    fn array_coordinate_systems() {
        let validate_image = |system: &CoordinateSystem| {
            let image: crate::v0_6::MultiscaleImage = serde_json::from_value(serde_json::json!({
                "coordinateSystems": [system],
                "datasets": [{
                    "path": "s0",
                    "coordinateTransformations": [{
                        "type": "identity",
                        "input": {"path": "s0"},
                        "output": {"name": system.name}
                    }]
                }]
            }))
            .unwrap();
            image.validate()
        };
        let cs2: CoordinateSystem = serde_json::from_str(
            r#"{"name":"arr2","axes":[{"name":"j","type":"array"},{"name":"i","type":"array"}]}"#,
        )
        .unwrap();
        validate_image(&cs2).unwrap();

        let cs5: CoordinateSystem = serde_json::from_str(
            r#"{"name":"arr5","axes":[
                {"name":"d0","type":"array"},
                {"name":"d1","type":"array"},
                {"name":"d2","type":"array"},
                {"name":"d3","type":"array"},
                {"name":"d4","type":"array"}
            ]}"#,
        )
        .unwrap();
        validate_image(&cs5).unwrap();

        let cs1: CoordinateSystem =
            serde_json::from_str(r#"{"name":"arr1","axes":[{"name":"i","type":"array"}]}"#)
                .unwrap();
        cs1.validate().unwrap();
        assert!(validate_image(&cs1).is_err());

        let mixed: CoordinateSystem = serde_json::from_str(
            r#"{"name":"mixed","axes":[
                {"name":"j","type":"array"},
                {"name":"i","type":"array"},
                {"name":"y","type":"space"},
                {"name":"x","type":"space"}
            ]}"#,
        )
        .unwrap();
        mixed.validate().unwrap();
        assert!(validate_image(&mixed).is_err());
    }
}

//! Wrapper transformations, which contain other transformations: sequence, byDimension, and bijection.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use validatrix::{Accumulator, DiagnosticError, Level, Validate};

use super::dimension::unique_indices;
use super::{Transform, TransformType};

/// `sequence` transformation.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Sequence {
    /// Transformations to apply in order.
    pub transformations: Vec<Transform>,
}

impl Validate for Sequence {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        accum.with_key("transformations", |a| {
            if self.transformations.is_empty() {
                a.diagnose(Level::Error, "empty")?;
            }
            a.validate_iter(&self.transformations)?;
            for (idx, pair) in self.transformations.windows(2).enumerate() {
                if let (Some(o), Some(i)) = (pair[0].output_ndim(), pair[1].input_ndim())
                    && o != i
                {
                    a.diagnose_at(
                        idx + 1,
                        Level::Error,
                        format_args!("input dimensionality {i} does not match previous output {o}"),
                    )?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}

impl TransformType for Sequence {
    fn input_ndim(&self) -> Option<usize> {
        self.transformations.first().and_then(|t| t.input_ndim())
    }

    fn output_ndim(&self) -> Option<usize> {
        self.transformations.last().and_then(|t| t.output_ndim())
    }
}

/// `bijection` transformation.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Bijection {
    /// Forward transformation.
    pub forward: Box<Transform>,
    /// Inverse transformation.
    pub inverse: Box<Transform>,
}

fn opts_compatible(a: Option<usize>, b: Option<usize>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => x == y,
        _ => true,
    }
}

impl Validate for Bijection {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        accum.validate_member_at("forward", self.forward.as_ref())?;
        accum.validate_member_at("inverse", self.inverse.as_ref())?;
        if !opts_compatible(self.forward.output_ndim(), self.inverse.input_ndim()) {
            accum.diagnose_at(
                "forward",
                Level::Error,
                format_args!(
                    "output dimensionality {} does not match inverse input dimensionality {}",
                    self.forward.output_ndim().unwrap_or_default(),
                    self.inverse.input_ndim().unwrap_or_default()
                ),
            )?;
        }
        if !opts_compatible(self.inverse.output_ndim(), self.forward.input_ndim()) {
            accum.diagnose_at(
                "inverse",
                Level::Error,
                format_args!(
                    "output dimensionality {} does not match forward input dimensionality {}",
                    self.inverse.output_ndim().unwrap_or_default(),
                    self.forward.input_ndim().unwrap_or_default()
                ),
            )?;
        }
        Ok(())
    }
}

impl TransformType for Bijection {
    fn input_ndim(&self) -> Option<usize> {
        self.forward.input_ndim().or(self.inverse.output_ndim())
    }

    fn output_ndim(&self) -> Option<usize> {
        self.forward.output_ndim().or(self.inverse.input_ndim())
    }
}

/// `byDimension` transformation.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ByDimension {
    /// Transformations applied to subsets of axes.
    pub transformations: Vec<ByDimensionItem>,
}

impl Validate for ByDimension {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        accum.with_key("transformations", |a| {
            if self.transformations.is_empty() {
                a.diagnose(Level::Error, "empty")?;
            }
            a.validate_iter(&self.transformations)?;
            let mut outputs = BTreeSet::default();
            for (idx, t) in self.transformations.iter().enumerate() {
                for o in t.output_axes.iter() {
                    if !outputs.insert(*o) {
                        a.with_keys(&[idx.into(), "outputAxes".into()], |a2| {
                            a2.diagnose(
                                Level::Error,
                                format_args!("output axis {o} already produced"),
                            )
                        })?;
                    }
                }
            }
            if let Some(max) = outputs.last()
                && *max + 1 != outputs.len()
            {
                a.diagnose(Level::Error, "output axes are not contiguous from 0")?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

impl TransformType for ByDimension {
    fn input_ndim(&self) -> Option<usize> {
        // Unused trailing input axes may be dropped, so input_axes only establishes a lower bound.
        None
    }

    fn output_ndim(&self) -> Option<usize> {
        self.transformations
            .iter()
            .flat_map(|s| s.output_axes.iter())
            .max()
            .map(|m| m + 1)
    }

    fn check_ndim(&self, input: usize, output: usize) -> Option<bool> {
        if self
            .transformations
            .iter()
            .flat_map(|s| s.input_axes.iter())
            .any(|&i| i >= input)
        {
            return Some(false);
        }
        Some(self.output_ndim()? == output)
    }
}

/// Item of a [`ByDimension`] transformation.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ByDimensionItem {
    /// Indices of the input axes this transformation consumes.
    pub input_axes: Vec<usize>,
    /// Indices of the output axes this transformation produces.
    pub output_axes: Vec<usize>,
    /// Transformation to apply.
    pub transformation: Transform,
}

impl Validate for ByDimensionItem {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        accum.validate_member_at("transformation", &self.transformation)?;
        unique_indices(accum, "inputAxes", &self.input_axes)?;
        unique_indices(accum, "outputAxes", &self.output_axes)?;
        if let Some(n) = self.transformation.input_ndim()
            && n != self.input_axes.len()
        {
            accum.diagnose_at(
                "inputAxes",
                Level::Error,
                format_args!("length does not match transformation input dimensionality {n}"),
            )?;
        }
        if let Some(n) = self.transformation.output_ndim()
            && n != self.output_axes.len()
        {
            accum.diagnose_at(
                "outputAxes",
                Level::Error,
                format_args!("length does not match transformation output dimensionality {n}"),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::v0_6::Scene;

    use super::*;

    #[test]
    fn by_dimension_allows_dropping_trailing_input_axis() {
        let scene: Scene = serde_json::from_str(
            r#"{
                "coordinateSystems": [
                    {
                        "name": "a",
                        "axes": [
                            {"name": "z", "type": "space"},
                            {"name": "y", "type": "space"},
                            {"name": "x", "type": "space"}
                        ]
                    },
                    {
                        "name": "b",
                        "axes": [
                            {"name": "y", "type": "space"},
                            {"name": "x", "type": "space"}
                        ]
                    }
                ],
                "coordinateTransformations": [
                    {
                        "type": "byDimension",
                        "input": {"name": "a"},
                        "output": {"name": "b"},
                        "transformations": [
                            {
                                "transformation": {"type": "scale", "scale": [1, 1]},
                                "inputAxes": [0, 1],
                                "outputAxes": [0, 1]
                            }
                        ]
                    }
                ]
            }"#,
        )
        .unwrap();
        scene.validate().unwrap();
    }

    #[test]
    fn by_dimension_rejects_out_of_bounds_input_axis() {
        let scene: Scene = serde_json::from_str(
            r#"{
                "coordinateSystems": [
                    {
                        "name": "a",
                        "axes": [
                            {"name": "y", "type": "space"},
                            {"name": "x", "type": "space"}
                        ]
                    },
                    {
                        "name": "b",
                        "axes": [
                            {"name": "y", "type": "space"},
                            {"name": "x", "type": "space"}
                        ]
                    }
                ],
                "coordinateTransformations": [
                    {
                        "type": "byDimension",
                        "input": {"name": "a"},
                        "output": {"name": "b"},
                        "transformations": [
                            {
                                "transformation": {"type": "scale", "scale": [1, 1]},
                                "inputAxes": [0, 2],
                                "outputAxes": [0, 1]
                            }
                        ]
                    }
                ]
            }"#,
        )
        .unwrap();
        assert!(scene.validate().is_err());
    }
}

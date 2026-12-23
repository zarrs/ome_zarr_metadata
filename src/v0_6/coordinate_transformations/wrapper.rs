//! Wrapper transformations, which contain other transformations: sequence, byDimension, and bijection.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use validatrix::{Accumulator, DiagnosticError, Level, Validate};

use super::dimension::{required_rank, unique_indices};
use super::{SubTransform, Transform, TransformDimensions, TransformType};

/// `sequence` transformation.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Sequence {
    /// Transformations to apply in order.
    pub transformations: Vec<SubTransform>,
}

impl Sequence {
    pub(super) fn compose(
        children: impl IntoIterator<Item = TransformDimensions>,
    ) -> (TransformDimensions, Option<usize>) {
        let mut children = children.into_iter();
        let Some(mut current) = children.next() else {
            return (TransformDimensions::IMPOSSIBLE, None);
        };
        for (index, next) in children.enumerate() {
            let both_possible = current.is_possible() && next.is_possible();
            current = current.then(next);
            if !current.is_possible() {
                return (current, both_possible.then_some(index + 1));
            }
        }
        (current, None)
    }
}

impl Validate for Sequence {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        accum.with_key("transformations", |a| {
            if self.transformations.is_empty() {
                a.diagnose(Level::Error, "empty")?;
            }
            a.validate_iter(&self.transformations)?;
            let mut cur: Option<usize> = None;
            for (idx, t) in self.transformations.iter().enumerate() {
                if let Some(d) = cur {
                    if let Some(i) = t.input_ndim()
                        && i != d
                    {
                        a.diagnose_at(
                            idx,
                            Level::Error,
                            format_args!(
                                "input dimensionality {i} does not match previous output {d}"
                            ),
                        )?;
                    } else if let Some(o) = t.infer_output_ndim(d) {
                        if t.check_ndim(d, o) == Some(false) {
                            a.diagnose_at(
                                idx,
                                Level::Error,
                                format_args!(
                                    "transformation is not compatible with previous output dimensionality {d}"
                                ),
                            )?;
                        }
                    } else if matches!(t.transform, Transform::ProjectAxis(_)) {
                        a.diagnose_at(
                            idx,
                            Level::Error,
                            format_args!(
                                "projectAxis drops more dimensions than previous output dimensionality {d}"
                            ),
                        )?;
                    }
                    cur = t.infer_output_ndim(d);
                } else {
                    cur = t.output_ndim();
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}

impl TransformType for Sequence {
    fn dimensions(&self) -> TransformDimensions {
        Self::compose(self.transformations.iter().map(|t| t.dimensions())).0
    }

    fn input_ndim(&self) -> Option<usize> {
        let mut cur = None;
        for t in self.transformations.iter().rev() {
            cur = match cur {
                Some(d) => t.infer_input_ndim(d),
                None => t.input_ndim(),
            };
        }
        cur
    }

    fn output_ndim(&self) -> Option<usize> {
        let mut cur = None;
        for t in &self.transformations {
            cur = match cur {
                Some(d) => t.infer_output_ndim(d),
                None => t.output_ndim(),
            };
        }
        cur
    }

    fn check_ndim(&self, input: usize, output: usize) -> Option<bool> {
        let mut cur = Some(input);
        for t in &self.transformations {
            if let Some(d) = cur {
                if let Some(i) = t.input_ndim()
                    && i != d
                {
                    return Some(false);
                }
                let next = t.infer_output_ndim(d);
                if let Some(o) = next {
                    if t.check_ndim(d, o) == Some(false) {
                        return Some(false);
                    }
                } else if matches!(t.transform, Transform::ProjectAxis(_)) {
                    return Some(false);
                }
                cur = next;
            } else {
                cur = t.output_ndim();
            }
        }
        if let Some(final_out) = cur {
            return Some(final_out == output);
        }

        let mut cur_back = Some(output);
        for t in self.transformations.iter().rev() {
            if let Some(d) = cur_back {
                if let Some(o) = t.output_ndim()
                    && o != d
                {
                    return Some(false);
                }
                let prev = t.infer_input_ndim(d);
                if let Some(i) = prev {
                    if t.check_ndim(i, d) == Some(false) {
                        return Some(false);
                    }
                } else if matches!(t.transform, Transform::ProjectAxis(_)) {
                    return Some(false);
                }
                cur_back = prev;
            } else {
                cur_back = t.input_ndim();
            }
        }
        if let Some(first_in) = cur_back
            && first_in != input
        {
            return Some(false);
        }
        None
    }
}

/// `bijection` transformation.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Bijection {
    /// Forward transformation.
    pub forward: Box<SubTransform>,
    /// Inverse transformation.
    pub inverse: Box<SubTransform>,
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
        if let (Some(fi), Some(io)) = (self.forward.input.as_ref(), self.inverse.output.as_ref())
            && fi != io
        {
            accum.with_keys(&["inverse".into(), "output".into()], |a| {
                a.diagnose(Level::Error, "inverse output does not match forward input")
            })?;
        }
        if let (Some(fo), Some(ii)) = (self.forward.output.as_ref(), self.inverse.input.as_ref())
            && fo != ii
        {
            accum.with_keys(&["inverse".into(), "input".into()], |a| {
                a.diagnose(Level::Error, "inverse input does not match forward output")
            })?;
        }
        if let (Some(i), Some(o)) = (self.input_ndim(), self.output_ndim())
            && i != o
        {
            accum.diagnose(
                Level::Error,
                format_args!(
                    "bijection input dimensionality {i} must equal output dimensionality {o}"
                ),
            )?;
        }
        Ok(())
    }
}

impl TransformType for Bijection {
    fn dimensions(&self) -> TransformDimensions {
        self.forward
            .dimensions()
            .intersect_preserved_ranks(self.inverse.dimensions())
    }

    fn input_ndim(&self) -> Option<usize> {
        self.forward.input_ndim().or(self.inverse.output_ndim())
    }

    fn output_ndim(&self) -> Option<usize> {
        self.forward.output_ndim().or(self.inverse.input_ndim())
    }

    fn check_ndim(&self, input: usize, output: usize) -> Option<bool> {
        if input != output {
            return Some(false);
        }
        if self.forward.check_ndim(input, output) == Some(false)
            || self.inverse.check_ndim(output, input) == Some(false)
        {
            return Some(false);
        }
        Some(true)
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

impl ByDimension {
    fn min_input_rank(&self) -> Option<usize> {
        required_rank(
            self.transformations
                .iter()
                .flat_map(|item| item.input_axes.iter().copied()),
        )
    }

    pub(super) fn axis_dimensions(&self) -> TransformDimensions {
        let Some(min_input) = self.min_input_rank() else {
            return TransformDimensions::IMPOSSIBLE;
        };
        if self.transformations.is_empty() {
            return TransformDimensions::IMPOSSIBLE;
        }
        let mut outputs = BTreeSet::new();
        for axis in self
            .transformations
            .iter()
            .flat_map(|item| &item.output_axes)
        {
            if !outputs.insert(*axis) {
                return TransformDimensions::IMPOSSIBLE;
            }
        }
        if !output_axes_are_contiguous(&outputs) {
            return TransformDimensions::IMPOSSIBLE;
        }
        let output = outputs.len();
        TransformDimensions::independent(min_input..=usize::MAX, output..=output)
    }
}

fn output_axes_are_contiguous(axes: &BTreeSet<usize>) -> bool {
    axes.last()
        .is_none_or(|max| max.checked_add(1) == Some(axes.len()))
}

impl TransformType for ByDimension {
    fn dimensions(&self) -> TransformDimensions {
        if self
            .transformations
            .iter()
            .any(|item| !item.fits(&item.transformation.dimensions()))
        {
            return TransformDimensions::IMPOSSIBLE;
        }
        self.axis_dimensions()
    }

    fn input_ndim(&self) -> Option<usize> {
        self.transformations
            .iter()
            .flat_map(|s| s.input_axes.iter())
            .max()
            .map(|m| m + 1)
    }

    fn output_ndim(&self) -> Option<usize> {
        self.transformations
            .iter()
            .flat_map(|s| s.output_axes.iter())
            .max()
            .map(|m| m + 1)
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
    pub transformation: SubTransform,
}

impl ByDimensionItem {
    pub(super) fn fits(&self, dimensions: &TransformDimensions) -> bool {
        dimensions.is_compatible(Some(self.input_axes.len()), Some(self.output_axes.len()))
    }
}

impl Validate for ByDimensionItem {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        accum.validate_member_at("transformation", &self.transformation)?;
        unique_indices(accum, "inputAxes", &self.input_axes)?;
        unique_indices(accum, "outputAxes", &self.output_axes)?;
        let mut matched = true;
        if let Some(n) = self.transformation.input_ndim()
            && n != self.input_axes.len()
        {
            matched = false;
            accum.diagnose_at(
                "inputAxes",
                Level::Error,
                format_args!("length does not match transformation input dimensionality {n}"),
            )?;
        }
        if let Some(n) = self.transformation.output_ndim()
            && n != self.output_axes.len()
        {
            matched = false;
            accum.diagnose_at(
                "outputAxes",
                Level::Error,
                format_args!("length does not match transformation output dimensionality {n}"),
            )?;
        }
        if matched
            && self
                .transformation
                .check_ndim(self.input_axes.len(), self.output_axes.len())
                == Some(false)
        {
            accum.diagnose(
                Level::Error,
                format_args!(
                    "transformation is not compatible with {} input axes and {} output axes",
                    self.input_axes.len(),
                    self.output_axes.len()
                ),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::v0_6::{Scene, Transform};

    use super::*;

    #[test]
    fn sequence_propagates_ndim_across_identity_and_project_axis() {
        // [Identity, Scale(3D)] on 2D -> 2D must fail
        let scene: Scene = serde_json::from_str(
            r#"{
                "coordinateSystems": [
                    {"name": "a", "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}]},
                    {"name": "b", "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}]}
                ],
                "coordinateTransformations": [
                    {
                        "type": "sequence",
                        "input": {"name": "a"},
                        "output": {"name": "b"},
                        "transformations": [
                            {"type": "identity"},
                            {"type": "scale", "scale": [1, 2, 3]}
                        ]
                    }
                ]
            }"#,
        )
        .unwrap();
        assert!(scene.validate().is_err());

        // [Scale(2D), Identity, Translation(3D)] must fail
        let seq: Sequence = serde_json::from_str(
            r#"{
                "transformations": [
                    {"type": "scale", "scale": [1, 2]},
                    {"type": "identity"},
                    {"type": "translation", "translation": [1, 2, 3]}
                ]
            }"#,
        )
        .unwrap();
        assert!(seq.validate().is_err());

        // [Scale(2D), ProjectAxis(+1), Translation(3D)] is valid; Translation(2D) fails
        let valid_proj: Sequence = serde_json::from_str(
            r#"{
                "transformations": [
                    {"type": "scale", "scale": [1, 2]},
                    {"type": "projectAxis", "createdOutputs": [0]},
                    {"type": "translation", "translation": [1, 2, 3]}
                ]
            }"#,
        )
        .unwrap();
        valid_proj.validate().unwrap();
        assert_eq!(valid_proj.input_ndim(), Some(2));
        assert_eq!(valid_proj.output_ndim(), Some(3));

        let invalid_proj: Sequence = serde_json::from_str(
            r#"{
                "transformations": [
                    {"type": "scale", "scale": [1, 2]},
                    {"type": "projectAxis", "createdOutputs": [0]},
                    {"type": "translation", "translation": [1, 2]}
                ]
            }"#,
        )
        .unwrap();
        assert!(invalid_proj.validate().is_err());
    }

    #[test]
    fn bijection_and_displacements_require_equal_ndim() {
        let bij_scene: Scene = serde_json::from_str(
            r#"{
                "coordinateSystems": [
                    {"name": "a", "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}]},
                    {"name": "b", "axes": [{"name": "z", "type": "space"}, {"name": "y", "type": "space"}, {"name": "x", "type": "space"}]}
                ],
                "coordinateTransformations": [
                    {
                        "type": "bijection",
                        "input": {"name": "a"},
                        "output": {"name": "b"},
                        "forward": {"type": "coordinates", "path": "fwd"},
                        "inverse": {"type": "coordinates", "path": "inv"}
                    }
                ]
            }"#,
        )
        .unwrap();
        assert!(bij_scene.validate().is_err());

        let disp_scene: Scene = serde_json::from_str(
            r#"{
                "coordinateSystems": [
                    {"name": "a", "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}]},
                    {"name": "b", "axes": [{"name": "z", "type": "space"}, {"name": "y", "type": "space"}, {"name": "x", "type": "space"}]}
                ],
                "coordinateTransformations": [
                    {
                        "type": "displacements",
                        "path": "dfield",
                        "input": {"name": "a"},
                        "output": {"name": "b"}
                    }
                ]
            }"#,
        )
        .unwrap();
        assert!(disp_scene.validate().is_err());
    }

    #[test]
    fn by_dimension_item_checks_identity_ndim() {
        let item: ByDimensionItem = serde_json::from_str(
            r#"{
                "inputAxes": [0, 1],
                "outputAxes": [0],
                "transformation": {"type": "identity"}
            }"#,
        )
        .unwrap();
        assert!(item.validate().is_err());
    }

    #[test]
    fn sequence_respects_intermediate_rank_even_when_offsets_cancel() {
        let transform: Transform = serde_json::from_value(serde_json::json!({
            "type": "sequence",
            "transformations": [
                {"type": "projectAxis", "createdOutputs": [0]},
                {"type": "projectAxis", "droppedInputs": [0]}
            ]
        }))
        .unwrap();
        let dimensions = transform.dimensions();
        assert_eq!(dimensions.input_range(), Some(0..=usize::MAX - 1));
        assert_eq!(dimensions.output_range(), Some(0..=usize::MAX - 1));
        assert!(!dimensions.is_compatible(Some(usize::MAX), Some(usize::MAX)));
        assert!(dimensions.is_compatible(Some(usize::MAX - 1), Some(usize::MAX - 1)));
    }
}

//! "coordinateTransformations" metadata.
//!
//! <https://ngff.openmicroscopy.org/specifications/0.6/#trafo-md>.

use serde::{Deserialize, Serialize};
use validatrix::{Accumulator, DiagnosticError, Level, Validate};

use crate::Error;
use crate::v0_5 as prev;

mod core;
mod dimension;
mod dimensions;
mod matrix;
mod vector_field;
mod wrapper;

pub use self::core::{Identity, Scale, Translation};
pub use dimension::{MapAxis, ProjectAxis};
pub use dimensions::TransformDimensions;
pub use matrix::{Affine, Rotation};
pub use vector_field::{Coordinates, Displacements, Interpolation};
pub use wrapper::{Bijection, ByDimension, ByDimensionItem, Sequence};

/// Reference to a coordinate system, used for the `input` and `output` of a transformation.
///
/// If `path` is omitted, the coordinate system is in the same metadata document.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct CoordinateSystemRef {
    /// Name of the coordinate system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Path to the zarr node (array or group) where the coordinate system is defined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl CoordinateSystemRef {
    /// Reference a named coordinate system in the same document.
    pub fn from_name(name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
            path: None,
        }
    }

    /// Reference the coordinate system of a zarr array.
    pub fn from_path(path: impl Into<String>) -> Self {
        Self {
            name: None,
            path: Some(path.into()),
        }
    }

    /// Reference a named coordinate system defined in a descendant zarr group.
    pub fn from_name_path(name: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
            path: Some(path.into()),
        }
    }

    /// Classify this reference according to which fields are present.
    pub fn kind(&self) -> CoordinateSystemRefKind<'_> {
        match (self.name.as_deref(), self.path.as_deref()) {
            (Some(name), None) => CoordinateSystemRefKind::Local { name },
            (Some(name), Some(path)) => CoordinateSystemRefKind::Descendant { name, path },
            (None, Some(path)) => CoordinateSystemRefKind::Array { path },
            (None, None) => CoordinateSystemRefKind::Empty,
        }
    }

    /// Name of a coordinate system in the same document (`name` without `path`).
    pub fn as_local(&self) -> Option<&str> {
        match self.kind() {
            CoordinateSystemRefKind::Local { name } => Some(name),
            _ => None,
        }
    }

    /// `(name, path)` of a coordinate system in another zarr group.
    pub fn as_descendant(&self) -> Option<(&str, &str)> {
        match self.kind() {
            CoordinateSystemRefKind::Descendant { name, path } => Some((name, path)),
            _ => None,
        }
    }

    /// Path of an array whose coordinate system is referenced (`path` without `name`).
    pub fn as_array(&self) -> Option<&str> {
        match self.kind() {
            CoordinateSystemRefKind::Array { path } => Some(path),
            _ => None,
        }
    }
}

/// Borrowed view of a [`CoordinateSystemRef`], classified by which fields are present.
///
/// See <https://ngff.openmicroscopy.org/specifications/0.6/#coord-trafo-constraints>.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CoordinateSystemRefKind<'a> {
    /// Named coordinate system in the same metadata document.
    Local {
        /// Coordinate system name.
        name: &'a str,
    },
    /// Named coordinate system defined in another zarr group.
    Descendant {
        /// Coordinate system name.
        name: &'a str,
        /// Path to the zarr group.
        path: &'a str,
    },
    /// Array coordinate system of the zarr array at `path`.
    Array {
        /// Path to the zarr array.
        path: &'a str,
    },
    /// Neither `name` nor `path` given (invalid).
    Empty,
}

impl Validate for CoordinateSystemRef {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        if self.name.is_none() && self.path.is_none() {
            accum.diagnose(Level::Error, "reference has neither name nor path")?;
        }
        if self.name.as_deref() == Some("") {
            accum.diagnose_at("name", Level::Error, "empty")?;
        }
        if self.path.as_deref() == Some("") {
            accum.diagnose_at("path", Level::Error, "empty")?;
        }
        Ok(())
    }
}

/// A coordinate transformation, mapping points from its `input` to its `output` coordinate system.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct CoordinateTransform {
    /// Optional name of the transformation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Input coordinate system.
    pub input: CoordinateSystemRef,
    /// Output coordinate system.
    pub output: CoordinateSystemRef,
    /// Type-specific parameters.
    #[serde(flatten)]
    pub transform: Transform,
}

impl CoordinateTransform {
    /// Input and output rank constraints derived from the transform parameters.
    pub fn dimensions(&self) -> TransformDimensions {
        self.transform.dimensions()
    }

    /// Input dimensionality, if it can be determined from the parameters.
    pub fn input_ndim(&self) -> Option<usize> {
        self.transform.input_ndim()
    }

    /// Output dimensionality, if it can be determined from the parameters.
    pub fn output_ndim(&self) -> Option<usize> {
        self.transform.output_ndim()
    }

    /// Create a new, unnamed transformation.
    pub fn new(
        input: CoordinateSystemRef,
        output: CoordinateSystemRef,
        transform: impl Into<Transform>,
    ) -> Self {
        Self {
            name: None,
            input,
            output,
            transform: transform.into(),
        }
    }
}

impl Validate for CoordinateTransform {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        accum.validate_member_at("input", &self.input)?;
        accum.validate_member_at("output", &self.output)?;
        self.transform.validate_inner(accum)?;
        if let Transform::Bijection(b) = &self.transform {
            validate_bijection_io(accum, Some(&self.input), Some(&self.output), b)?;
        }
        Ok(())
    }
}

/// A coordinate transformation nested inside a wrapper transformation.
///
/// Unlike top-level [`CoordinateTransform`], `input` and `output` are optional.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SubTransform {
    /// Optional name of the transformation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Optional input coordinate system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<CoordinateSystemRef>,
    /// Optional output coordinate system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<CoordinateSystemRef>,
    /// Type-specific parameters.
    #[serde(flatten)]
    pub transform: Transform,
}

impl SubTransform {
    /// Create a new, unnamed nested transformation without explicit `input` or `output`.
    pub fn new(transform: impl Into<Transform>) -> Self {
        Self {
            name: None,
            input: None,
            output: None,
            transform: transform.into(),
        }
    }
}

impl<T: Into<Transform>> From<T> for SubTransform {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl std::ops::Deref for SubTransform {
    type Target = Transform;

    fn deref(&self) -> &Self::Target {
        &self.transform
    }
}

impl std::ops::DerefMut for SubTransform {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.transform
    }
}

impl Validate for SubTransform {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        if let Some(input) = self.input.as_ref() {
            accum.validate_member_at("input", input)?;
        }
        if let Some(output) = self.output.as_ref() {
            accum.validate_member_at("output", output)?;
        }
        self.transform.validate_inner(accum)?;
        if let Transform::Bijection(b) = &self.transform {
            validate_bijection_io(accum, self.input.as_ref(), self.output.as_ref(), b)?;
        }
        Ok(())
    }
}

fn validate_bijection_io(
    accum: &mut Accumulator,
    parent_input: Option<&CoordinateSystemRef>,
    parent_output: Option<&CoordinateSystemRef>,
    bijection: &Bijection,
) -> Result<(), DiagnosticError> {
    if let (Some(expected), Some(actual)) = (parent_input, bijection.forward.input.as_ref())
        && actual != expected
    {
        accum.with_keys(&["forward".into(), "input".into()], |a| {
            a.diagnose(Level::Error, "forward input does not match bijection input")
        })?;
    }
    if let (Some(expected), Some(actual)) = (parent_output, bijection.forward.output.as_ref())
        && actual != expected
    {
        accum.with_keys(&["forward".into(), "output".into()], |a| {
            a.diagnose(
                Level::Error,
                "forward output does not match bijection output",
            )
        })?;
    }
    if let (Some(expected), Some(actual)) = (parent_output, bijection.inverse.input.as_ref())
        && actual != expected
    {
        accum.with_keys(&["inverse".into(), "input".into()], |a| {
            a.diagnose(
                Level::Error,
                "inverse input does not match bijection output",
            )
        })?;
    }
    if let (Some(expected), Some(actual)) = (parent_input, bijection.inverse.output.as_ref())
        && actual != expected
    {
        accum.with_keys(&["inverse".into(), "output".into()], |a| {
            a.diagnose(
                Level::Error,
                "inverse output does not match bijection input",
            )
        })?;
    }
    Ok(())
}

/// Validate that a transformation's `input` and `output` both have `name`s.
pub(crate) fn require_named_io(
    accum: &mut Accumulator,
    ct: &CoordinateTransform,
) -> Result<(), DiagnosticError> {
    for (key, r) in [("input", &ct.input), ("output", &ct.output)] {
        if r.name.is_none() {
            accum.with_keys(&[key.into(), "name".into()], |a| {
                a.diagnose(Level::Error, "missing")
            })?;
        }
    }
    Ok(())
}

/// Validate references from transformations to coordinate systems defined in the same document.
///
/// For each transformation whose `input` or `output` refers to a coordinate system
/// by `name` only (i.e. without `path`), check that the system exists in `systems`.
///
/// If both systems are resolved, check the transformation's dimensionality against them
/// with [`TransformType::check_ndim`].
/// If only one is resolved, compare it with the transformation's dimensionality on that side,
/// where that can be determined.
///
/// References with a `path` are not resolved, as they refer to other zarr nodes.
/// Keys are relative to the transformations array.
pub(crate) fn validate_local_transform_graph<'a, I>(
    accum: &mut Accumulator,
    systems: &[super::CoordinateSystem],
    transforms: impl Fn() -> I,
) -> Result<(), DiagnosticError>
where
    I: Iterator<Item = &'a CoordinateTransform>,
{
    use crate::NDim;

    validate_graph_connectedness(accum, systems, transforms())?;

    for (idx, ct) in transforms().enumerate() {
        let mut resolve = |terminal_key: &'static str, system_ref: &CoordinateSystemRef| {
            let Some(name) = system_ref.as_local() else {
                return Ok(None);
            };
            let cs = systems.iter().find(|cs| cs.name == name);
            if cs.is_none() {
                accum.with_keys(&[idx.into(), terminal_key.into(), "name".into()], |a| {
                    a.diagnose(
                        Level::Error,
                        format_args!("unknown coordinate system '{name}'"),
                    )
                })?;
            }
            Ok::<_, DiagnosticError>(cs)
        };
        let input_cs = resolve("input", &ct.input)?;
        let output_cs = resolve("output", &ct.output)?;

        match (input_cs, output_cs) {
            (Some(i), Some(o)) => {
                if ct.transform.check_ndim(i.ndim(), o.ndim()) == Some(false) {
                    accum.diagnose_at(
                        idx,
                        Level::Error,
                        format_args!(
                            "transformation is not compatible with input coordinate system \
                             '{}' ({}D) and output coordinate system '{}' ({}D)",
                            i.name,
                            i.ndim(),
                            o.name,
                            o.ndim()
                        ),
                    )?;
                }
            }
            (Some(cs), None) => {
                check_one_side(accum, idx, "input", ct.input_ndim(), cs)?;
            }
            (None, Some(cs)) => {
                check_one_side(accum, idx, "output", ct.output_ndim(), cs)?;
            }
            (None, None) => (),
        }
    }
    Ok(())
}

/// Check that all coordinate systems and transform endpoints form a single connected component.
///
/// Non-invertible transforms count as undirected edges.
/// External references sharing the same `path` are treated as connected, since each referenced
/// external group's own coordinate systems form a connected graph.
fn validate_graph_connectedness<'a>(
    accum: &mut Accumulator,
    systems: &[super::CoordinateSystem],
    transforms: impl Iterator<Item = &'a CoordinateTransform>,
) -> Result<(), DiagnosticError> {
    use std::collections::{HashMap, HashSet, VecDeque};

    let mut adj: HashMap<CoordinateSystemRefKind<'_>, Vec<CoordinateSystemRefKind<'_>>> =
        HashMap::new();
    let mut by_path: HashMap<&str, Vec<CoordinateSystemRefKind<'_>>> = HashMap::new();

    for cs in systems {
        adj.entry(CoordinateSystemRefKind::Local { name: &cs.name })
            .or_default();
    }

    for ct in transforms {
        for r in [&ct.input, &ct.output] {
            if let Some(p) = r.path.as_deref() {
                by_path.entry(p).or_default().push(r.kind());
            }
        }
        let input = ct.input.kind();
        let output = ct.output.kind();
        adj.entry(input).or_default().push(output);
        adj.entry(output).or_default().push(input);
    }

    for group_nodes in by_path.values() {
        for pair in group_nodes.windows(2) {
            adj.entry(pair[0]).or_default().push(pair[1]);
            adj.entry(pair[1]).or_default().push(pair[0]);
        }
    }

    let Some(start) = adj.keys().next().copied() else {
        return Ok(());
    };
    let mut visited = HashSet::with_capacity(adj.len());
    let mut queue = VecDeque::new();
    visited.insert(start);
    queue.push_back(start);

    while let Some(cur) = queue.pop_front() {
        for &next in &adj[&cur] {
            if visited.insert(next) {
                queue.push_back(next);
            }
        }
    }

    if visited.len() < adj.len() {
        accum.diagnose(Level::Error, "coordinate systems graph is not connected")?;
    }
    Ok(())
}

/// Compare a transformation's dimensionality on one side with that of a coordinate system.
fn check_one_side(
    accum: &mut Accumulator,
    idx: usize,
    terminal_key: &'static str,
    transform_ndim: Option<usize>,
    cs: &super::CoordinateSystem,
) -> Result<(), DiagnosticError> {
    use crate::NDim;

    let Some(n) = transform_ndim else {
        return Ok(());
    };
    let expected = cs.ndim();
    if n != expected {
        accum.with_keys(&[idx.into(), terminal_key.into()], |a| {
            a.diagnose(
                Level::Error,
                format_args!(
                    "transformation {terminal_key} dimensionality {n} does not match \
                 coordinate system '{}' dimensionality {expected}",
                    cs.name
                ),
            )
        })?;
    }
    Ok(())
}

/// Type-specific parameters of a coordinate transformation, discriminated by the `type` field.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "type", rename_all = "camelCase")]
#[non_exhaustive]
pub enum Transform {
    /// Do-nothing transformation.
    Identity(Identity),
    /// Axis permutation.
    MapAxis(MapAxis),
    /// Add or drop dimensions.
    ProjectAxis(ProjectAxis),
    /// Translation vector.
    Translation(Translation),
    /// Scale vector.
    Scale(Scale),
    /// Affine matrix.
    Affine(Affine),
    /// Rotation matrix.
    Rotation(Rotation),
    /// Sequence of transformations, applied in order.
    Sequence(Sequence),
    /// Coordinate field stored in a zarr array.
    Coordinates(Coordinates),
    /// Displacement field stored in a zarr array.
    Displacements(Displacements),
    /// Lower-dimensional transformations applied to subsets of axes.
    ByDimension(ByDimension),
    /// Explicit forward and inverse transformations.
    Bijection(Bijection),
}

macro_rules! dispatch_transform_type {
    ($value:expr, $t:ident => $body:expr) => {
        match $value {
            Transform::Identity($t) => $body,
            Transform::MapAxis($t) => $body,
            Transform::ProjectAxis($t) => $body,
            Transform::Translation($t) => $body,
            Transform::Scale($t) => $body,
            Transform::Affine($t) => $body,
            Transform::Rotation($t) => $body,
            Transform::Sequence($t) => $body,
            Transform::Coordinates($t) => $body,
            Transform::Displacements($t) => $body,
            Transform::ByDimension($t) => $body,
            Transform::Bijection($t) => $body,
        }
    };
}

macro_rules! impl_from_variant {
    ($($variant:ident($ty:ty)),* $(,)?) => {
        $(
            impl From<$ty> for Transform {
                fn from(value: $ty) -> Self {
                    Self::$variant(value)
                }
            }
        )*
    };
}

/// Common behaviour of the types wrapped by [`Transform`].
pub trait TransformType: Into<Transform> + Validate {
    /// Input and output rank constraints derived from the transform parameters.
    fn dimensions(&self) -> TransformDimensions;

    /// Input dimensionality, if it can be determined from the parameters.
    fn input_ndim(&self) -> Option<usize>;

    /// Output dimensionality, if it can be determined from the parameters.
    ///
    /// Defaults to [`TransformType::input_ndim`].
    fn output_ndim(&self) -> Option<usize> {
        self.input_ndim()
    }

    /// Check whether the transformation is valid for the given input and output dimensionalities.
    fn check_ndim(&self, input: usize, output: usize) -> Option<bool> {
        if let Some(i) = self.input_ndim()
            && i != input
        {
            return Some(false);
        }
        if let Some(o) = self.output_ndim()
            && o != output
        {
            return Some(false);
        }
        match (self.input_ndim(), self.output_ndim()) {
            (Some(_), Some(_)) => Some(true),
            _ => None,
        }
    }
}

impl Transform {
    /// Infer the output dimensionality given a known input dimensionality, if determinable.
    pub(super) fn infer_output_ndim(&self, input: usize) -> Option<usize> {
        if let Some(o) = self.output_ndim() {
            return Some(o);
        }
        match self {
            Self::Identity(_) | Self::Displacements(_) | Self::Bijection(_) => Some(input),
            Self::ProjectAxis(p) => {
                if p.dropped_inputs.len() > input {
                    return None;
                }
                (input + p.created_outputs.len()).checked_sub(p.dropped_inputs.len())
            }
            Self::Sequence(s) => {
                let mut cur = Some(input);
                for t in &s.transformations {
                    cur = match cur {
                        Some(d) => t.infer_output_ndim(d),
                        None => t.output_ndim(),
                    };
                }
                cur
            }
            _ => None,
        }
    }

    /// Infer the input dimensionality given a known output dimensionality, if determinable.
    pub(super) fn infer_input_ndim(&self, output: usize) -> Option<usize> {
        if let Some(i) = self.input_ndim() {
            return Some(i);
        }
        match self {
            Self::Identity(_) | Self::Displacements(_) | Self::Bijection(_) => Some(output),
            Self::ProjectAxis(p) => {
                if p.created_outputs.len() > output {
                    return None;
                }
                (output + p.dropped_inputs.len()).checked_sub(p.created_outputs.len())
            }
            Self::Sequence(s) => {
                let mut cur = Some(output);
                for t in s.transformations.iter().rev() {
                    cur = match cur {
                        Some(d) => t.infer_input_ndim(d),
                        None => t.input_ndim(),
                    };
                }
                cur
            }
            _ => None,
        }
    }
}

impl_from_variant!(
    Identity(Identity),
    Coordinates(Coordinates),
    Displacements(Displacements),
    MapAxis(MapAxis),
    ProjectAxis(ProjectAxis),
    Translation(Translation),
    Scale(Scale),
    Affine(Affine),
    Rotation(Rotation),
    Sequence(Sequence),
    ByDimension(ByDimension),
    Bijection(Bijection),
);

impl TransformType for Transform {
    fn dimensions(&self) -> TransformDimensions {
        dispatch_transform_type!(self, t => TransformType::dimensions(t))
    }

    fn input_ndim(&self) -> Option<usize> {
        dispatch_transform_type!(self, t => TransformType::input_ndim(t))
    }

    fn output_ndim(&self) -> Option<usize> {
        dispatch_transform_type!(self, t => TransformType::output_ndim(t))
    }

    fn check_ndim(&self, input: usize, output: usize) -> Option<bool> {
        dispatch_transform_type!(self, t => TransformType::check_ndim(t, input, output))
    }
}

impl Validate for Transform {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        dispatch_transform_type!(self, t => Validate::validate_inner(t, accum))
    }
}

impl TryFrom<prev::CoordinateTransform> for Transform {
    type Error = crate::Error;

    fn try_from(value: prev::CoordinateTransform) -> Result<Self, Self::Error> {
        match value {
            prev::CoordinateTransform::Identity => Ok(Self::Identity(Identity {})),
            prev::CoordinateTransform::Translation(t) => Ok(Self::Translation(t.try_into()?)),
            prev::CoordinateTransform::Scale(s) => Ok(Self::Scale(s.try_into()?)),
        }
    }
}

impl FromIterator<Transform> for Transform {
    fn from_iter<T: IntoIterator<Item = Transform>>(iter: T) -> Self {
        let mut out = Vec::new();
        for t in iter {
            match t {
                Transform::Identity(_) => continue,
                _ => out.push(t),
            }
        }
        match out.len() {
            0 => Identity {}.into(),
            1 => out.pop().unwrap(),
            _ => Transform::Sequence(Sequence {
                transformations: out.into_iter().map(SubTransform::from).collect(),
            }),
        }
    }
}

/// Convert a list of v0.4/v0.5 transformations into a single v0.6 transformation.
pub(crate) fn convert_prev_transforms(
    cts: Vec<crate::v0_5::CoordinateTransform>,
) -> Result<Transform, Error> {
    let mut out = Vec::with_capacity(cts.len());
    for ct in cts {
        out.push(ct.try_into()?);
    }
    Ok(match out.len() {
        0 => Identity {}.into(),
        1 => out.pop().unwrap(),
        _ => Transform::Sequence(Sequence {
            transformations: out.into_iter().map(SubTransform::from).collect(),
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_affine_path() {
        let s = r#"{"type":"affine","path":"a","input":{"name":"x"},"output":{"name":"y"}}"#;
        let ct: CoordinateTransform = serde_json::from_str(s).unwrap();
        assert!(matches!(
            ct.transform,
            Transform::Affine(Affine::Path { .. })
        ));
        let s2 = serde_json::to_string(&ct).unwrap();
        let _: CoordinateTransform = serde_json::from_str(&s2).unwrap();
    }

    #[test]
    fn nested_sequence() {
        let s = r#"{"type":"sequence","transformations":[{"type":"scale","scale":[1,2]},{"type":"translation","translation":[3,4]}]}"#;
        let ct: Transform = serde_json::from_str(s).unwrap();
        ct.validate().unwrap();
        assert_eq!(ct.input_ndim(), Some(2));
    }

    #[test]
    fn bad_map_axis() {
        let s = r#"{"type":"mapAxis","mapAxis":[0,0]}"#;
        let ct: Transform = serde_json::from_str(s).unwrap();
        assert!(ct.validate().is_err());
    }

    #[test]
    fn interpolation() {
        let i: Interpolation = serde_json::from_str("\"bspline-cubic\"").unwrap();
        assert_eq!(i, Interpolation::BsplineCubic);
        let i: Interpolation = serde_json::from_str("\"cubic\"").unwrap();
        assert_eq!(i, Interpolation::Custom("cubic".into()));
    }

    #[test]
    fn ref_rejects_empty_strings() {
        let empty_name = CoordinateSystemRef::from_name("");
        assert!(empty_name.validate().is_err());
        let empty_path = CoordinateSystemRef::from_path("");
        assert!(empty_path.validate().is_err());
    }

    #[test]
    fn scene_graph_connectedness() {
        use crate::v0_6::Scene;

        let disconnected: Scene = serde_json::from_str(
            r#"{
                "coordinateTransformations": [
                    {"type": "identity", "input": {"path": "a", "name": "p"}, "output": {"path": "b", "name": "p"}},
                    {"type": "identity", "input": {"path": "c", "name": "p"}, "output": {"path": "d", "name": "p"}}
                ]
            }"#,
        )
        .unwrap();
        let err = disconnected.validate().unwrap_err().to_string();
        assert!(err.contains("not connected"), "{err}");

        // Two transforms referencing distinct CS in the same external group ("a") remain connected.
        let connected_via_external: Scene = serde_json::from_str(
            r#"{
                "coordinateTransformations": [
                    {"type": "identity", "input": {"path": "a", "name": "cs1"}, "output": {"path": "b", "name": "p"}},
                    {"type": "identity", "input": {"path": "a", "name": "cs2"}, "output": {"path": "c", "name": "p"}}
                ]
            }"#,
        )
        .unwrap();
        connected_via_external.validate().unwrap();
    }

    #[test]
    fn nested_identity_with_name_roundtrips() {
        let s = r#"{"type":"sequence","transformations":[{"type":"identity","name":"step0"}]}"#;
        let t: Transform = serde_json::from_str(s).unwrap();
        t.validate().unwrap();
        let Transform::Sequence(seq) = &t else {
            panic!("expected sequence");
        };
        assert_eq!(seq.transformations[0].name.as_deref(), Some("step0"));
        let roundtripped: Transform =
            serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        let Transform::Sequence(seq2) = roundtripped else {
            panic!("expected sequence");
        };
        assert_eq!(seq2.transformations[0].name.as_deref(), Some("step0"));
    }

    #[test]
    fn scene_registration_preserves_nested_names() {
        use crate::v0_6::OmeZarrGroupMetadata;

        let json = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/ome-zarr/specifications/0.6/examples/scene/scene_registration.json"
        ));
        let meta: OmeZarrGroupMetadata = serde_json::from_str(json).unwrap();
        meta.validate().unwrap();
        let serialized = serde_json::to_string(&meta).unwrap();
        assert!(serialized.contains("JRC2018F to FCWB"));
        assert!(serialized.contains("FCWB to JRC2018F"));
    }

    #[test]
    fn bijection_verbose_and_mismatched_io() {
        let json = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/ome-zarr/specifications/0.6/examples/transformations/bijection_verbose.json"
        ));
        let ct: CoordinateTransform = serde_json::from_str(json).unwrap();
        ct.validate().unwrap();
        let Transform::Bijection(b) = &ct.transform else {
            panic!("expected bijection");
        };
        assert_eq!(
            b.forward.input.as_ref(),
            Some(&CoordinateSystemRef::from_name("src"))
        );
        assert_eq!(
            b.inverse.input.as_ref(),
            Some(&CoordinateSystemRef::from_name("tgt"))
        );

        let bad: CoordinateTransform = serde_json::from_str(
            r#"{
                "type": "bijection",
                "input": {"name": "src"},
                "output": {"name": "tgt"},
                "forward": {"type": "identity", "input": {"name": "wrong"}, "output": {"name": "tgt"}},
                "inverse": {"type": "identity", "input": {"name": "tgt"}, "output": {"name": "src"}}
            }"#,
        )
        .unwrap();
        assert!(bad.validate().is_err());
    }
}

//! "coordinateTransformations" metadata.
//!
//! <https://ngff.openmicroscopy.org/specifications/0.6/#trafo-md>.

use serde::{Deserialize, Serialize};
use validatrix::{Accumulator, DiagnosticError, Level, Validate};

use crate::Error;
use crate::v0_5 as prev;

mod context;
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
        context::validate_nested_references(
            accum,
            &self.transform,
            Some(&self.input),
            Some(&self.output),
        )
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
        // Consistency of nested references is checked from the top-level `CoordinateTransform`.
        self.transform.validate_inner(accum)
    }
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

/// Validate references and ranks for coordinate systems defined in the same document.
/// Keys are relative to the transformations array.
pub(crate) fn validate_local_transform_graph<'a, I>(
    accum: &mut Accumulator,
    systems: &[super::CoordinateSystem],
    transforms: impl Fn() -> I,
) -> Result<(), DiagnosticError>
where
    I: Iterator<Item = &'a CoordinateTransform>,
{
    validate_graph_connectedness(accum, systems, transforms())?;

    let local = context::LocalDimensions::new(systems);
    for (idx, ct) in transforms().enumerate() {
        accum.with_key(idx, |a| {
            let dimensions = local.transform(a, &ct.transform)?;
            local.bind(a, dimensions, Some(&ct.input), Some(&ct.output))?;
            Ok(())
        })?;
    }
    Ok(())
}

/// Rank constraints on a transform after resolving its nested local references.
pub(super) fn dimensions_with_local_refs(
    accum: &mut Accumulator,
    systems: &[super::CoordinateSystem],
    transform: &Transform,
) -> Result<TransformDimensions, DiagnosticError> {
    context::LocalDimensions::new(systems).transform(accum, transform)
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

    let mut new_neighbors = |kind| {
        if let CoordinateSystemRefKind::Descendant { path, .. }
        | CoordinateSystemRefKind::Array { path } = kind
        {
            by_path.entry(path).or_default().push(kind);
        }
        Vec::new()
    };

    let mut connect = |reference: &'a CoordinateSystemRef, linked: &'a CoordinateSystemRef| {
        // `linked` is `reference` itself, or has already been visited.
        let (kind, linked) = (reference.kind(), linked.kind());
        adj.entry(kind)
            .or_insert_with(|| new_neighbors(kind))
            .push(linked);
        adj.entry(linked).or_default().push(kind);
    };

    for ct in transforms {
        connect(&ct.input, &ct.input);
        connect(&ct.output, &ct.input);
        context::visit_nested_references(&ct.transform, &mut Some(&ct.input), &mut connect);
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
        assert_eq!(ct.dimensions().exact_input(), Some(2));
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

    fn sequence_error(transformations: serde_json::Value) -> Option<String> {
        let ct: CoordinateTransform = serde_json::from_value(serde_json::json!({
            "type": "sequence",
            "input": {"name": "a"},
            "output": {"name": "b"},
            "transformations": transformations
        }))
        .unwrap();
        ct.validate().err().map(|e| {
            assert_eq!(e.len(), 1, "{e}");
            e.to_string()
        })
    }

    #[test]
    fn sequence_references_must_agree() {
        use serde_json::json;

        for valid in [
            json!([{"type": "identity", "input": {"name": "a"}, "output": {"name": "b"}}]),
            json!([
                {"type": "identity", "output": {"name": "m"}},
                {"type": "identity", "input": {"name": "m"}}
            ]),
            json!([{"type": "bijection",
                "forward": {"type": "identity", "input": {"name": "a"}},
                "inverse": {"type": "identity", "output": {"name": "a"}}}]),
        ] {
            assert_eq!(sequence_error(valid), None);
        }

        let sequence = |children| json!({"type": "sequence", "transformations": children});
        let from_c = json!([{"type": "identity", "input": {"name": "c"}}]);
        let to_c = json!([{"type": "identity", "output": {"name": "c"}}]);
        let to_m = json!([{"type": "identity", "output": {"name": "m"}}]);
        for (invalid, message) in [
            (from_c.clone(), "does not match sequence input"),
            (to_c.clone(), "does not match sequence output"),
            (
                json!([sequence(from_c.clone())]),
                "does not match sequence input",
            ),
            (
                json!([to_m[0], from_c[0]]),
                "does not match the output of the previous",
            ),
            // The join is declared only inside the nested sequences.
            (
                json!([sequence(to_m), sequence(from_c)]),
                "does not match sequence input",
            ),
            (
                json!([{"type": "bijection",
                    "forward": {"type": "identity"},
                    "inverse": {"type": "identity", "output": {"name": "c"}}}]),
                "inverse output does not match bijection input",
            ),
        ] {
            let error = sequence_error(invalid).unwrap();
            assert!(error.contains(message), "{error}");
        }
    }

    #[test]
    fn by_dimension_children_do_not_connect_the_graph() {
        use crate::v0_6::Scene;

        let mut scene: Scene = serde_json::from_value(serde_json::json!({
            "coordinateSystems": [
                {"name": "a", "axes": [{"name": "y"}, {"name": "x"}]},
                {"name": "b", "axes": [{"name": "y"}, {"name": "x"}]},
                {"name": "line", "axes": [{"name": "x"}]}
            ],
            "coordinateTransformations": [{
                "type": "byDimension",
                "input": {"name": "a"},
                "output": {"name": "b"},
                "transformations": [
                    {"inputAxes": [0], "outputAxes": [0],
                     "transformation": {"type": "scale", "scale": [2], "input": {"name": "line"}}},
                    {"inputAxes": [1], "outputAxes": [1],
                     "transformation": {"type": "identity"}}
                ]
            }]
        }))
        .unwrap();
        let error = scene.validate().unwrap_err().to_string();
        assert!(error.contains("not connected"), "{error}");

        // A named input gives the rank of the child, so it cannot be the full parent system.
        scene.coordinate_systems.pop();
        let Transform::ByDimension(by_dimension) =
            &mut scene.coordinate_transformations[0].transform
        else {
            panic!("expected byDimension");
        };
        by_dimension.transformations[0].transformation.input =
            Some(CoordinateSystemRef::from_name("a"));
        let error = scene.validate().unwrap_err().to_string();
        assert!(error.contains("rank is incompatible"), "{error}");
        assert!(!error.contains("not connected"), "{error}");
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

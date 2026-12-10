//! "multiscales" metadata.
//!
//! <https://ngff.openmicroscopy.org/specifications/0.6/#multiscale-md>.

use std::collections::BTreeSet;

use nonempty::NonEmpty;
use serde::{Deserialize, Serialize};
use validatrix::{Accumulator, DiagnosticError, Level, Validate};

use crate::{Error, MaybeNDim, NDim};

pub use crate::v0_5::MultiscaleImageMetadata;

use super::coordinate_systems::{
    find_system, validate_coordinate_systems, validate_multiscale_axes,
};
use super::coordinate_transformations::{
    convert_prev_transforms, dimensions_with_local_refs, require_named_io,
};
use super::{CoordinateSystem, CoordinateSystemRef, CoordinateTransform, SubTransform, Transform};

/// `multiscales` element metadata. Describes a multiscale image.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MultiscaleImage {
    /// The name of the multiscale image (optional).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Coordinate systems for this multiscale image.
    ///
    /// One of these is the "intrinsic" coordinate system: the output of every dataset's transformation.
    pub coordinate_systems: Vec<CoordinateSystem>,
    /// The arrays storing the individual resolution levels.
    pub datasets: Vec<MultiscaleImageDataset>,
    /// Optional list of one or more transformations between the intrinsic coordinate system and others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinate_transformations: Option<NonEmpty<CoordinateTransform>>,
    /// The type of downscaling method used to generate the multiscale image pyramid (optional).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// Additional information about the downscaling method (optional).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<MultiscaleImageMetadata>,
}

impl MultiscaleImage {
    /// Get a coordinate system by name.
    pub fn get_coordinate_system(&self, name: &str) -> Option<&CoordinateSystem> {
        find_system(&self.coordinate_systems, name)
    }

    /// The intrinsic coordinate system, i.e. the output of the first dataset's transformation.
    pub fn intrinsic_coordinate_system(&self) -> Option<&CoordinateSystem> {
        let name = self.datasets.first()?.output_name()?;
        self.get_coordinate_system(name)
    }
}

impl MaybeNDim for MultiscaleImage {
    fn maybe_ndim(&self) -> Option<usize> {
        self.intrinsic_coordinate_system().map(|cs| cs.ndim())
    }
}

impl Validate for MultiscaleImage {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        accum.with_key("coordinateSystems", |a| {
            if self.coordinate_systems.is_empty() {
                a.diagnose(Level::Error, "empty")?;
            }
            validate_coordinate_systems(a, &self.coordinate_systems)?;
            for (i, system) in self.coordinate_systems.iter().enumerate() {
                a.with_keys(&[i.into(), "axes".into()], |a| {
                    validate_multiscale_axes(a, &system.axes)
                })?;
            }
            Ok(())
        })?;

        let intrinsic = self.datasets.first().and_then(|ds| ds.output_name());
        let intrinsic_ndim = self.maybe_ndim();

        accum.with_key("datasets", |a| {
            if self.datasets.is_empty() {
                a.diagnose(Level::Error, "empty")?;
            }
            a.validate_iter(&self.datasets)?;
            let mut paths = BTreeSet::default();
            for (idx, ds) in self.datasets.iter().enumerate() {
                if !paths.insert(ds.path.as_str()) {
                    a.diagnose_at(
                        idx,
                        Level::Error,
                        format_args!("duplicate path '{}'", ds.path),
                    )?;
                }
                a.with_keys(&[idx.into(), "coordinateTransformations".into()], |a2| {
                    let Some(ct) = ds.transform() else {
                        return Ok(());
                    };
                    let Some(out) = ds.output_name() else {
                        return Ok(());
                    };
                    if Some(out) != intrinsic {
                        a2.diagnose_at(
                            0,
                            Level::Error,
                            "output coordinate system differs from other datasets",
                        )?;
                    } else if self.get_coordinate_system(out).is_none() {
                        a2.diagnose_at(
                            0,
                            Level::Error,
                            format_args!("unknown coordinate system '{out}'"),
                        )?;
                    }
                    a2.with_key(0, |a3| {
                        let dimensions = dimensions_with_local_refs(a3, &self.coordinate_systems, &ct.transform)?;
                        if let Some(rank) = intrinsic_ndim
                            && Some(out) == intrinsic
                            && dimensions.is_compatible(None, None)
                            && !dimensions.is_compatible(Some(rank), Some(rank))
                        {
                            a3.diagnose(
                                Level::Error,
                                format_args!("transformation is incompatible with the intrinsic dimensionality {rank}"),
                            )?;
                        }
                        Ok(())
                    })?;
                    Ok(())
                })?;
            }
            Ok(())
        })?;

        let transforms = || self.coordinate_transformations.iter().flatten();
        accum.with_key("coordinateTransformations", |a| {
            a.validate_iter(transforms())?;
            for (idx, ct) in transforms().enumerate() {
                a.with_key(idx, |a2| {
                    self.validate_additional_transform(a2, ct, intrinsic)
                })?;
            }
            super::validate_local_transform_graph(a, &self.coordinate_systems, transforms)?;
            Ok(())
        })?;
        Ok(())
    }
}

impl MultiscaleImage {
    fn validate_additional_transform(
        &self,
        accum: &mut Accumulator,
        ct: &CoordinateTransform,
        intrinsic: Option<&str>,
    ) -> Result<(), DiagnosticError> {
        require_named_io(accum, ct)?;
        let (input, output) = (&ct.input, &ct.output);
        let is_intrinsic =
            |r: &CoordinateSystemRef| r.path.is_none() && r.name.as_deref() == intrinsic;

        let other = if is_intrinsic(input) {
            output
        } else if is_intrinsic(output) {
            input
        } else {
            accum.diagnose(
                Level::Error,
                "neither input nor output is the intrinsic coordinate system",
            )?;
            return Ok(());
        };

        // Name lookup and dimensionality of same-document references
        // are checked by `validate_local_transform_graph`.
        if other.path.is_some()
            && !matches!(
                ct.transform,
                Transform::Identity(_) | Transform::Scale(_) | Transform::Translation(_)
            )
        {
            // coordinate system in a child labels group
            accum.diagnose_at(
                "type",
                Level::Error,
                "transformations to labels must be identity, scale, or translation",
            )?;
        }
        Ok(())
    }
}

/// [`MultiscaleImage`] `datasets` element metadata. Describes an individual resolution level.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MultiscaleImageDataset {
    /// The path to the array for this resolution relative to the current zarr group.
    pub path: String,
    /// A single transformation from this array's coordinates to the intrinsic coordinate system.
    pub coordinate_transformations: Vec<CoordinateTransform>,
}

impl MultiscaleImageDataset {
    /// The transformation from array coordinates to the intrinsic coordinate system.
    pub fn transform(&self) -> Option<&CoordinateTransform> {
        self.coordinate_transformations.first()
    }

    /// Name of the output (intrinsic) coordinate system.
    pub fn output_name(&self) -> Option<&str> {
        self.transform().and_then(|t| t.output.name.as_deref())
    }
}

impl MaybeNDim for MultiscaleImageDataset {
    fn maybe_ndim(&self) -> Option<usize> {
        self.transform().and_then(|t| t.dimensions().exact_input())
    }
}

impl Validate for MultiscaleImageDataset {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        if self.path.is_empty() {
            accum.diagnose_at("path", Level::Error, "empty")?;
        }
        accum.with_key("coordinateTransformations", |a| {
            if self.coordinate_transformations.len() != 1 {
                a.diagnose(
                    Level::Error,
                    format_args!(
                        "expected exactly 1 transformation, got {}",
                        self.coordinate_transformations.len()
                    ),
                )?;
            }
            a.validate_iter(&self.coordinate_transformations)?;
            let Some(ct) = self.transform() else {
                return Ok(());
            };
            a.with_key(0, |a2| {
                match ct.input.path.as_deref() {
                    None => a2.with_keys(&["input".into(), "path".into()], |a3| {
                        a3.diagnose(Level::Error, "missing")
                    })?,
                    Some(p) if p != self.path => a2
                        .with_keys(&["input".into(), "path".into()], |a3| {
                            a3.diagnose(Level::Error, "does not match dataset path")
                        })?,
                    _ => (),
                }
                if ct.input.name.is_some() {
                    a2.with_keys(&["input".into(), "name".into()], |a3| {
                        a3.diagnose(Level::Error, "must be omitted")
                    })?;
                }
                if ct.output.name.is_none() {
                    a2.with_keys(&["output".into(), "name".into()], |a3| {
                        a3.diagnose(Level::Error, "missing")
                    })?;
                }
                if ct.output.path.is_some() {
                    a2.with_keys(&["output".into(), "path".into()], |a3| {
                        a3.diagnose(Level::Error, "must be omitted")
                    })?;
                }
                validate_dataset_transform(a2, &ct.transform)?;
                Ok(())
            })?;
            Ok(())
        })?;
        Ok(())
    }
}

// Negative scales are permitted in general (the prose is normative over the
// 0.6 JSON schema's `"exclusiveMinimum": 0`), but discouraged in multiscale
// dataset transforms; see https://github.com/ome/ngff/issues/637.
fn warn_negative_scale(accum: &mut Accumulator, scale: &[f64]) -> Result<(), DiagnosticError> {
    for (i, &v) in scale.iter().enumerate() {
        if v.is_finite() && v < 0.0 {
            accum.diagnose_at(i, Level::Warning, "dataset scale factor should be positive")?;
        }
    }
    Ok(())
}

fn validate_dataset_transform(
    accum: &mut Accumulator,
    t: &Transform,
) -> Result<(), DiagnosticError> {
    match t {
        Transform::Identity(_) => Ok(()),
        Transform::Scale(s) => accum.with_key("scale", |a| warn_negative_scale(a, &s.scale)),
        Transform::Sequence(seq) => match seq.transformations.as_slice() {
            [
                SubTransform {
                    transform: Transform::Scale(s),
                    ..
                },
                SubTransform {
                    transform: Transform::Translation(_),
                    ..
                },
            ] => accum.with_keys(&["transformations".into(), 0.into(), "scale".into()], |a| {
                warn_negative_scale(a, &s.scale)
            }),
            _ => accum.diagnose(
                Level::Error,
                "must be identity, scale, or a sequence of a scale then a translation",
            ),
        },
        _ => accum.diagnose(
            Level::Error,
            "must be identity, scale, or a sequence of a scale then a translation",
        ),
    }
}

/// Name given to the intrinsic coordinate system when upgrading from v0.5.
pub const UPGRADE_INTRINSIC_NAME: &str = "intrinsic";
/// Name given to the additional coordinate system when upgrading from v0.5
/// metadata with multiscale-level coordinate transformations.
pub const UPGRADE_TRANSFORMED_NAME: &str = "physical";

impl TryFrom<crate::v0_5::MultiscaleImage> for MultiscaleImage {
    type Error = Error;

    fn try_from(value: crate::v0_5::MultiscaleImage) -> Result<Self, Self::Error> {
        let axes: Vec<_> = value.axes.into_iter().map(Into::into).collect();
        let mut coordinate_systems = vec![CoordinateSystem {
            name: UPGRADE_INTRINSIC_NAME.into(),
            axes: axes.clone(),
        }];

        let datasets = value
            .datasets
            .into_iter()
            .map(|ds| {
                let ct = CoordinateTransform::new(
                    CoordinateSystemRef::from_path(ds.path.clone()),
                    CoordinateSystemRef::from_name(UPGRADE_INTRINSIC_NAME),
                    convert_prev_transforms(ds.coordinate_transformations)?,
                );
                Ok(MultiscaleImageDataset {
                    path: ds.path,
                    coordinate_transformations: vec![ct],
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;

        let coordinate_transformations = match value.coordinate_transformations {
            Some(cts) if !cts.is_empty() => {
                coordinate_systems.push(CoordinateSystem {
                    name: UPGRADE_TRANSFORMED_NAME.into(),
                    axes,
                });
                let ct = CoordinateTransform::new(
                    CoordinateSystemRef::from_name(UPGRADE_INTRINSIC_NAME),
                    CoordinateSystemRef::from_name(UPGRADE_TRANSFORMED_NAME),
                    convert_prev_transforms(cts)?,
                );
                Some(NonEmpty::new(ct))
            }
            _ => None,
        };

        Ok(Self {
            name: value.name,
            coordinate_systems,
            datasets,
            coordinate_transformations,
            r#type: value.r#type,
            metadata: value.metadata,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::v0_6::OmeZarrGroupMetadata;

    use super::*;

    #[test]
    fn intrinsic_not_first_coordinate_system() {
        let json = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/ome-zarr/specifications/0.6/examples/multiscales_strict/multiscales_transformations.json"
        ));
        let meta: OmeZarrGroupMetadata = serde_json::from_str(json).unwrap();
        meta.validate().unwrap();
        let ms = &meta.attributes.ome.multiscales.as_ref().unwrap()[0];
        assert_eq!(
            ms.intrinsic_coordinate_system().map(|cs| cs.name.as_str()),
            Some("intrinsic")
        );
        let serialized = serde_json::to_value(ms).unwrap();
        assert!(serialized["coordinateTransformations"].is_array());
    }

    #[test]
    fn subspace_permute_example() {
        let json = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/ome-zarr/specifications/0.6/examples/subspace/subspacePermute.json"
        ));
        let meta: OmeZarrGroupMetadata = serde_json::from_str(json).unwrap();
        meta.validate().unwrap();
        let ms = &meta.attributes.ome.multiscales.as_ref().unwrap()[0];
        assert_eq!(
            ms.intrinsic_coordinate_system().map(|cs| cs.name.as_str()),
            Some("array_coordinates")
        );
    }

    #[test]
    fn unknown_intrinsic_coordinate_system() {
        let json = r#"{
            "coordinateSystems": [
                {
                    "name": "physical",
                    "axes": [
                        {"name": "y", "type": "space"},
                        {"name": "x", "type": "space"}
                    ]
                }
            ],
            "datasets": [
                {
                    "path": "s0",
                    "coordinateTransformations": [
                        {
                            "type": "scale",
                            "scale": [1, 1],
                            "input": {"path": "s0"},
                            "output": {"name": "missing"}
                        }
                    ]
                }
            ]
        }"#;
        let ms: MultiscaleImage = serde_json::from_str(json).unwrap();
        let err = ms.validate().unwrap_err().to_string();
        assert!(err.contains("unknown coordinate system 'missing'"), "{err}");
    }

    #[test]
    fn mismatched_dataset_outputs() {
        let json = r#"{
            "coordinateSystems": [
                {
                    "name": "physical",
                    "axes": [
                        {"name": "y", "type": "space"},
                        {"name": "x", "type": "space"}
                    ]
                },
                {
                    "name": "intrinsic",
                    "axes": [
                        {"name": "y", "type": "space"},
                        {"name": "x", "type": "space"}
                    ]
                }
            ],
            "datasets": [
                {
                    "path": "s0",
                    "coordinateTransformations": [
                        {
                            "type": "scale",
                            "scale": [1, 1],
                            "input": {"path": "s0"},
                            "output": {"name": "intrinsic"}
                        }
                    ]
                },
                {
                    "path": "s1",
                    "coordinateTransformations": [
                        {
                            "type": "scale",
                            "scale": [2, 2],
                            "input": {"path": "s1"},
                            "output": {"name": "physical"}
                        }
                    ]
                }
            ]
        }"#;
        let ms: MultiscaleImage = serde_json::from_str(json).unwrap();
        let err = ms.validate().unwrap_err().to_string();
        assert!(
            err.contains("output coordinate system differs from other datasets"),
            "{err}"
        );
    }

    #[test]
    fn dataset_negative_scale_warns() {
        use validatrix::{Policy, Validator};

        let strict = Validator::new(Policy::new(Level::Warning, Level::Warning, Level::MAX));

        let scale_ds: MultiscaleImageDataset = serde_json::from_str(
            r#"{
                "path": "s0",
                "coordinateTransformations": [
                    {
                        "type": "scale",
                        "scale": [-1.0, 2.0],
                        "input": {"path": "s0"},
                        "output": {"name": "intrinsic"}
                    }
                ]
            }"#,
        )
        .unwrap();
        scale_ds.validate().unwrap();
        let err = strict.validate(scale_ds).unwrap_err();
        assert_eq!(err.len(), 1, "{err}");
        assert!(err.to_string().contains("positive"), "{err}");

        let seq_ds: MultiscaleImageDataset = serde_json::from_str(
            r#"{
                "path": "s1",
                "coordinateTransformations": [
                    {
                        "type": "sequence",
                        "input": {"path": "s1"},
                        "output": {"name": "intrinsic"},
                        "transformations": [
                            {"type": "scale", "scale": [1.0, -2.0]},
                            {"type": "translation", "translation": [0.0, 0.5]}
                        ]
                    }
                ]
            }"#,
        )
        .unwrap();
        seq_ds.validate().unwrap();
        let err = strict.validate(seq_ds).unwrap_err();
        assert_eq!(err.len(), 1, "{err}");
        assert!(err.to_string().contains("positive"), "{err}");
    }

    #[test]
    fn dataset_rejects_input_name_and_output_path() {
        let ds: MultiscaleImageDataset = serde_json::from_str(
            r#"{
                "path": "s0",
                "coordinateTransformations": [
                    {
                        "type": "scale",
                        "scale": [1, 1],
                        "input": {"path": "s0", "name": "bogus"},
                        "output": {"name": "intrinsic", "path": "other"}
                    }
                ]
            }"#,
        )
        .unwrap();
        assert!(ds.validate().is_err());
    }

    #[test]
    fn multiscales_rejects_empty_coordinate_transformations() {
        let err = serde_json::from_str::<MultiscaleImage>(
            r#"{
                "coordinateSystems": [
                    {"name": "intrinsic", "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}]}
                ],
                "datasets": [
                    {
                        "path": "s0",
                        "coordinateTransformations": [
                            {"type": "scale", "scale": [1, 1], "input": {"path": "s0"}, "output": {"name": "intrinsic"}}
                        ]
                    }
                ],
                "coordinateTransformations": []
            }"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("empty"), "{err}");
    }

    #[test]
    fn multiscales_rejects_disconnected_coordinate_systems() {
        let ms: MultiscaleImage = serde_json::from_str(
            r#"{
                "coordinateSystems": [
                    {"name": "intrinsic", "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}]},
                    {"name": "orphan", "axes": [{"name": "y", "type": "space"}, {"name": "x", "type": "space"}]}
                ],
                "datasets": [
                    {
                        "path": "s0",
                        "coordinateTransformations": [
                            {"type": "scale", "scale": [1, 1], "input": {"path": "s0"}, "output": {"name": "intrinsic"}}
                        ]
                    }
                ]
            }"#,
        )
        .unwrap();
        let err = ms.validate().unwrap_err().to_string();
        assert!(err.contains("not connected"), "{err}");
    }
}

pub use crate::v0_6 as prev;
pub use prev::*;
use serde::{Deserialize, Serialize};
use validatrix::{Accumulator, DiagnosticError, Level, Validate};

crate::constrained_version!(ConstrainedVersion, ">0.9.dev0", "0.9.dev2");

/// OME-Zarr fields found in the `"ome"` object of OME-Zarr attributes.
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct OmeFields {
    /// OME-Zarr version.
    pub version: ConstrainedVersion,
    /// Transitional `bioformats2raw` metadata.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub bioformats2raw: Option<Bioformats2Raw>,
    /// Multiscales image metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multiscales: Option<Vec<MultiscaleImage>>,
    /// Labels metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<Labels>,
    /// Image label metadata.
    #[serde(skip_serializing_if = "Option::is_none", rename = "image-label")]
    pub image_label: Option<ImageLabel>,
    /// Plate metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plate: Option<Plate>,
    /// Well metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub well: Option<Well>,
    /// Scene metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<Scene>,
    /// Transitional OMERO metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omero: Option<Omero>,
}

impl Validate for OmeFields {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        if let Some(m) = self.multiscales.as_ref() {
            accum.with_key("multiscales", |a| {
                if m.is_empty() {
                    a.diagnose(Level::Error, "empty multiscales")?;
                }
                a.validate_iter(m)?;
                Ok(())
            })?;
        }

        if let Some(i) = self.image_label.as_ref() {
            accum.validate_member_at("image-label", i)?;
            if self.multiscales.is_none() {
                accum.diagnose_at(
                    "multiscales",
                    Level::Error,
                    "image-label is present but multiscales is missing",
                )?;
            }
        }

        if let Some(p) = self.plate.as_ref() {
            accum.validate_member_at("plate", p)?;
        }

        if let Some(w) = self.well.as_ref() {
            accum.validate_member_at("well", w)?;
        }

        if let Some(s) = self.scene.as_ref() {
            accum.validate_member_at("scene", s)?;
        }

        if let Some(o) = self.omero.as_ref() {
            accum.validate_member_at("omero", o)?;
        }
        Ok(())
    }
}

impl From<prev::OmeFields> for OmeFields {
    fn from(value: prev::OmeFields) -> Self {
        Self {
            version: Default::default(),
            bioformats2raw: value.bioformats2raw,
            multiscales: value.multiscales,
            labels: value.labels,
            image_label: value.image_label,
            plate: value.plate,
            well: value.well,
            scene: value.scene,
            omero: value.omero,
        }
    }
}

/// OME-Zarr top-level group attributes.
///
/// This can be deserialised from a representation of a group's user attributes.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct OmeZarrGroupAttributes {
    /// OME-Zarr "ome" fields.
    pub ome: OmeFields,
}

impl Validate for OmeZarrGroupAttributes {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        accum.validate_member_at("ome", &self.ome)?;
        Ok(())
    }
}

impl From<prev::OmeZarrGroupAttributes> for OmeZarrGroupAttributes {
    fn from(value: prev::OmeZarrGroupAttributes) -> Self {
        Self {
            ome: value.ome.into(),
        }
    }
}

/// OME-Zarr top-level group metadata.
///
/// This can be deserialised from a representation of the whole metadata document
/// (i.e. the contents of `zarr.json` in zarr v3, which includes user attributes and core metadata).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct OmeZarrGroupMetadata {
    /// Zarr attributes with "ome" metadata.
    pub attributes: OmeZarrGroupAttributes,
}

impl Validate for OmeZarrGroupMetadata {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        accum.validate_member_at("attributes", &self.attributes)?;
        Ok(())
    }
}

impl From<prev::OmeZarrGroupMetadata> for OmeZarrGroupMetadata {
    fn from(value: prev::OmeZarrGroupMetadata) -> Self {
        Self {
            attributes: value.attributes.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_well() {
        let attrs: OmeZarrGroupAttributes = serde_json::from_str(
            r#"{"ome":{"version":"0.9.dev2","well":{"images":[{"path":".."}]}}}"#,
        )
        .unwrap();
        assert!(attrs.validate().is_err());
    }

    #[test]
    fn rejects_image_label_without_multiscales() {
        let attrs: OmeZarrGroupAttributes = serde_json::from_str(
            r#"{"ome":{"version":"0.9.dev2","image-label":{"colors":[{"label-value":0,"rgba":[0,0,0,0]}]}}}"#,
        )
        .unwrap();
        assert!(attrs.validate().is_err());
    }
}

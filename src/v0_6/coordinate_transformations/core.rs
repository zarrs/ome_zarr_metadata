//! Core transformations: identity, scale, and translation.

use serde::{Deserialize, Serialize};
use validatrix::{Accumulator, DiagnosticError, Level, Validate};

use super::{TransformDimensions, TransformType};
use crate::{util::ValidNum, v0_5 as prev};

/// `identity` transformation.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Identity {}

impl Validate for Identity {
    fn validate_inner(&self, _accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        Ok(())
    }
}

impl TransformType for Identity {
    fn dimensions(&self) -> TransformDimensions {
        TransformDimensions::linked(0, 0)
    }

    fn input_ndim(&self) -> Option<usize> {
        None
    }

    fn check_ndim(&self, input: usize, output: usize) -> Option<bool> {
        Some(input == output)
    }
}

/// `translation` transformation.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Translation {
    /// Values to add to each coordinate.
    pub translation: Vec<f64>,
}

impl TryFrom<prev::CoordinateTransformTranslation> for Translation {
    type Error = crate::Error;

    fn try_from(value: prev::CoordinateTransformTranslation) -> Result<Self, Self::Error> {
        match value {
            prev::CoordinateTransformTranslation::List { translation } => Ok(Self { translation }),
            prev::CoordinateTransformTranslation::Path { .. } => Err(Self::Error::requires_zarr(
                "v0.6 does not support path-form translations",
            )),
        }
    }
}

impl Validate for Translation {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        if self.translation.is_empty() {
            accum.diagnose_at("translation", Level::Error, "empty")?;
        }
        accum.with_key("translation", |a| {
            for (i, &v) in self.translation.iter().enumerate() {
                a.validate_member_at(i, &ValidNum(v))?;
            }
            Ok(())
        })?;
        Ok(())
    }
}

impl From<Vec<f64>> for Translation {
    fn from(translation: Vec<f64>) -> Self {
        Self { translation }
    }
}

impl TransformType for Translation {
    fn dimensions(&self) -> TransformDimensions {
        TransformDimensions::fixed(self.translation.len(), self.translation.len())
    }

    fn input_ndim(&self) -> Option<usize> {
        Some(self.translation.len())
    }
}

/// `scale` transformation.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Scale {
    /// Values to multiply each coordinate by.
    pub scale: Vec<f64>,
}

impl TryFrom<prev::CoordinateTransformScale> for Scale {
    type Error = crate::Error;

    fn try_from(value: prev::CoordinateTransformScale) -> Result<Self, Self::Error> {
        match value {
            prev::CoordinateTransformScale::List { scale } => Ok(Self { scale }),
            prev::CoordinateTransformScale::Path { .. } => Err(Self::Error::requires_zarr(
                "v0.6 does not support path-form scales",
            )),
        }
    }
}

impl Validate for Scale {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        if self.scale.is_empty() {
            accum.diagnose_at("scale", Level::Error, "empty")?;
        }
        accum.with_key("scale", |a| {
            for (i, &v) in self.scale.iter().enumerate() {
                a.validate_member_at(i, &ValidNum(v))?;
                // The 0.6 JSON schema has `"exclusiveMinimum": 0`, but the prose is
                // normative ("SHOULD be non-zero") and negative scales are allowed;
                // see https://github.com/ome/ngff/issues/637.
                if v == 0.0 {
                    a.diagnose_at(i, Level::Warning, "scale factor should be non-zero")?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}

impl From<Vec<f64>> for Scale {
    fn from(scale: Vec<f64>) -> Self {
        Self { scale }
    }
}

impl TransformType for Scale {
    fn dimensions(&self) -> TransformDimensions {
        TransformDimensions::fixed(self.scale.len(), self.scale.len())
    }

    fn input_ndim(&self) -> Option<usize> {
        Some(self.scale.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::strict_warning_validator;

    #[test]
    fn scale_positive_and_negative_valid() {
        strict_warning_validator()
            .validate(Scale::from(vec![1.0, 2.5]))
            .unwrap();
        strict_warning_validator()
            .validate(Scale::from(vec![-1.0, 2.5]))
            .unwrap();
    }

    #[test]
    fn scale_zero_emits_warning() {
        for z in [0.0, -0.0] {
            let s = Scale::from(vec![z, 1.0]);
            s.validate().unwrap();
            let err = strict_warning_validator().validate(s).unwrap_err();
            assert_eq!(err.len(), 1, "{err}");
            assert!(err.to_string().contains("non-zero"), "{err}");
        }
    }

    #[test]
    fn scale_non_finite_errors() {
        assert!(Scale::from(vec![f64::NAN, 1.0]).validate().is_err());
        assert!(Scale::from(vec![f64::INFINITY, 1.0]).validate().is_err());
        assert!(
            Scale::from(vec![f64::NEG_INFINITY, 1.0])
                .validate()
                .is_err()
        );
    }
}

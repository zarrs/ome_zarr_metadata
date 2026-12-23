//! Matrix transformations: affine and rotation.

use serde::{Deserialize, Serialize};
use validatrix::{Accumulator, DiagnosticError, Level, Validate};

use crate::linalg::Matrix;

use super::{TransformDimensions, TransformType};

/// `affine` transformation: either an inline matrix or a path to a zarr array.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum Affine {
    /// Rows of the upper `M x (N+1)` part of a homogeneous affine matrix.
    Inline {
        /// Matrix rows.
        affine: Matrix,
    },
    /// Path to a 2D zarr array containing the matrix.
    Path {
        /// Path to the array.
        path: String,
    },
}

impl Validate for Affine {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        match self {
            Affine::Inline { affine } => accum.with_key("affine", |a| {
                if affine.rows() == 0 {
                    a.diagnose(Level::Error, "empty")?;
                }
                if affine.cols() < 2 {
                    a.diagnose(
                        Level::Error,
                        format_args!(
                            "affine matrix must have at least 2 columns; got {}",
                            affine.cols()
                        ),
                    )?;
                }
                affine.validate_inner(a)?;
                Ok(())
            })?,
            Affine::Path { path } => {
                if path.is_empty() {
                    accum.diagnose_at("path", Level::Error, "empty")?;
                }
            }
        }
        Ok(())
    }
}

impl TransformType for Affine {
    fn dimensions(&self) -> TransformDimensions {
        match self {
            Affine::Inline { affine } => match affine.cols().checked_sub(1) {
                Some(input) => TransformDimensions::fixed(input, affine.rows()),
                None => TransformDimensions::IMPOSSIBLE,
            },
            Affine::Path { .. } => TransformDimensions::independent(0..=usize::MAX, 0..=usize::MAX),
        }
    }

    fn input_ndim(&self) -> Option<usize> {
        match self {
            Affine::Inline { affine } => Some(affine.cols().saturating_sub(1)),
            _ => None,
        }
    }

    fn output_ndim(&self) -> Option<usize> {
        match self {
            Affine::Inline { affine } => Some(affine.rows()),
            _ => None,
        }
    }
}

/// `rotation` transformation: either an inline matrix or a path to a zarr array.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum Rotation {
    /// Rows of an `N x N` rotation matrix.
    Inline {
        /// Matrix rows.
        rotation: Matrix,
    },
    /// Path to a 2D zarr array containing the matrix.
    Path {
        /// Path to the array.
        path: String,
    },
}

impl Validate for Rotation {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        match self {
            Rotation::Inline { rotation } => accum.with_key("rotation", |a| {
                rotation.validate_inner(a)?;
                if rotation.rows() < 2 {
                    a.diagnose(
                        Level::Error,
                        format_args!(
                            "rotation matrix must be at least 2x2; got {}x{}",
                            rotation.rows(),
                            rotation.cols()
                        ),
                    )?;
                }
                if rotation.is_orthogonal(1e-6) {
                    let det = rotation
                        .determinant()
                        .expect("orthogonal matrix must be square");
                    if !det.is_finite() || (det - 1.0).abs() > 1e-6 {
                        a.diagnose(
                            Level::Error,
                            format_args!("matrix determinant must be 1; got {det}"),
                        )?;
                    }
                } else {
                    a.diagnose(Level::Error, "matrix is not orthogonal")?;
                }
                Ok(())
            })?,
            Rotation::Path { path } => {
                if path.is_empty() {
                    accum.diagnose_at("path", Level::Error, "empty")?;
                }
            }
        }
        Ok(())
    }
}

impl TransformType for Rotation {
    fn dimensions(&self) -> TransformDimensions {
        match self {
            Rotation::Inline { rotation } if rotation.is_square() => {
                TransformDimensions::fixed(rotation.rows(), rotation.cols())
            }
            Rotation::Inline { .. } => TransformDimensions::IMPOSSIBLE,
            Rotation::Path { .. } => TransformDimensions::linked(0, 0),
        }
    }

    fn input_ndim(&self) -> Option<usize> {
        match self {
            Rotation::Inline { rotation } => Some(rotation.rows()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn affine_rejects_one_column() {
        let a: Affine = serde_json::from_str(r#"{"affine": [[1], [2]]}"#).unwrap();
        assert!(a.validate().is_err());
    }

    #[test]
    fn affine_rejects_nan() {
        let a = Affine::Inline {
            affine: Matrix::new(vec![1.0, f64::NAN, 0.0, 1.0], 2, 2).unwrap(),
        };
        assert!(a.validate().is_err());
    }

    #[test]
    fn rotation_rejects_1x1() {
        let r: Rotation = serde_json::from_str(r#"{"rotation": [[1]]}"#).unwrap();
        assert!(r.validate().is_err());
    }

    #[test]
    fn rotation_rejects_nan() {
        let r = Rotation::Inline {
            rotation: Matrix::new(vec![f64::NAN, 0.0, 0.0, 1.0], 2, 2).unwrap(),
        };
        assert!(r.validate().is_err());
    }
}

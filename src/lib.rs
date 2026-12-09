#![doc = include_str!("../README.md")]
#![warn(unused_variables)]
#![warn(dead_code)]
#![deny(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

pub use pep440_rs;

/// Utilities for working with OME-Zarr version strings.
pub(crate) mod version;

/// Version `0.4` (OME-NGFF) metadata.
///
/// <https://ngff.openmicroscopy.org/specifications/0.4/>.
pub mod v0_4;

/// Version `0.5` (OME-Zarr) metadata.
///
/// <https://ngff.openmicroscopy.org/specifications/0.5/>.
pub mod v0_5;

/// Version `0.6` (OME-Zarr) metadata.
///
/// <https://ngff.openmicroscopy.org/specifications/0.6/>.
pub mod v0_6;

/// Future version of OME-Zarr metadata.
///
/// May not be up to date with the latest development specification.
/// May implement not-yet-stabilised RFCs.
/// Breaking API changes may be made at any time.
///
/// <https://ngff.openmicroscopy.org/specifications/dev/>
#[cfg(feature = "next")]
pub mod next;

mod errors;
pub use errors::{Error, Result};

mod ndim;
pub use ndim::{MaybeNDim, NDim};

pub use validatrix;
pub use validatrix::{DiagnosticError, Level, Policy, Valid, Validate, Validator};

mod any;
pub use any::AnyOmeFields;

mod linalg;

pub(crate) mod util;

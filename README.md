# ome_zarr_metadata

[![Latest Version](https://img.shields.io/crates/v/ome_zarr_metadata.svg)](https://crates.io/crates/ome_zarr_metadata)
[![ome_zarr_metadata documentation](https://docs.rs/ome_zarr_metadata/badge.svg)](https://docs.rs/ome_zarr_metadata)
![msrv](https://img.shields.io/crates/msrv/ome_zarr_metadata)
[![build](https://github.com/zarrs/ome_zarr_metadata/actions/workflows/ci.yml/badge.svg)](https://github.com/zarrs/ome_zarr_metadata/actions/workflows/ci.yml)

A Rust library for [OME-Zarr](https://ngff.openmicroscopy.org/latest/) (previously OME-NGFF) metadata.

A changelog can be found [here](https://github.com/zarrs/ome_zarr_metadata/blob/main/CHANGELOG.md).

## Version Support

- [x] [0.4](https://ngff.openmicroscopy.org/specifications/0.4/index.html)
- [x] [0.5](https://ngff.openmicroscopy.org/specifications/0.5/index.html) (22 November 2024)
- [x] [0.6](https://ngff.openmicroscopy.org/specifications/0.6/index.html) (14 September 2026)
- [x] Possibly some unreleased RFCs (`--features next`)

## Features

- [x] Serialisation and deserialisation
- [x] Validation
- [x] Forward conversion
- [x] CLI for validating OME-Zarr metadata contained in Zarr attributes

## Licence

`ome_zarr_metadata` is licensed under either of

- the Apache License, Version 2.0 [LICENSE-APACHE](./LICENCE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0> or
- the MIT license [LICENSE-MIT](./LICENCE-MIT) or <http://opensource.org/licenses/MIT>, at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

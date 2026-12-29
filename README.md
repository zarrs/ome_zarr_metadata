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

## Validate attributes from another language

The [build workflow](https://github.com/zarrs/ome_zarr_metadata/actions/workflows/ci.yml?query=branch%3Amain) produces `ome_zarr_metadata_validate.wasm`.
Run it with a WASI Preview 1 runtime such as [Wasmtime](https://wasmtime.dev/).
Pass `-` to read one UTF-8 JSON document from stdin, or pass the JSON directly as an argument.
Use the Zarr group's `attributes` object, including the `ome` key for OME-Zarr 0.5 and later.

```sh
echo '{"ome":{"version":"0.6"}}' | wasmtime run ome_zarr_metadata_validate.wasm -
# {"valid":true}
```

The native CLI accepts the same input. Both print a JSON object to stdout.
Check `valid` for the result and `message` for details on invalid metadata.
Use `-o 0.5`, for example, to require a specific version instead of auto-detection.

These commands build the module under `target/wasm32-wasip1/release/`.

```sh
rustup target add wasm32-wasip1
cargo build --release --target wasm32-wasip1 --features cli --bin ome_zarr_metadata_validate
```

## Licence

`ome_zarr_metadata` is licensed under either of

- the Apache License, Version 2.0 [LICENSE-APACHE](./LICENCE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0> or
- the MIT license [LICENSE-MIT](./LICENCE-MIT) or <http://opensource.org/licenses/MIT>, at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

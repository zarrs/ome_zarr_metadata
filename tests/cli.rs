#![cfg(feature = "cli")]

use std::io::Write;
use std::process::{Command, Stdio};

const VALIDATOR: &str = env!("CARGO_BIN_EXE_ome_zarr_metadata_validate");

#[test]
fn validate_attributes_from_stdin() {
    let attrs = r#"{"ome":{"version":"0.6"}}"#;
    for (args, json, valid) in [
        (&[][..], attrs, true),
        (&["-o", "0.6"], attrs, true),
        (&["-o", "0.5"], attrs, false),
        (&["-o", "0.5"], r#"{"ome":{"version":42}}"#, false),
        (&[], "{", false),
    ] {
        let inline = Command::new(VALIDATOR)
            .args(args)
            .arg(json)
            .output()
            .unwrap();
        assert!(inline.status.success());

        let mut child = Command::new(VALIDATOR)
            .args(args)
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(json.as_bytes())
            .unwrap();
        let piped = child.wait_with_output().unwrap();
        assert!(piped.status.success());
        let output: serde_json::Value = serde_json::from_slice(&piped.stdout).unwrap();
        let expected: serde_json::Value = serde_json::from_slice(&inline.stdout).unwrap();
        assert_eq!(output, expected);
        assert_eq!(output["valid"], valid);
    }
}

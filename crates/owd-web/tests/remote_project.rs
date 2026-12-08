//! A project's text file read by the web engine: a pre-signed address placed where a path belongs
//! (`dem`, `design`, an `inputs` key, a `files` key) is refused, and the refusal never shows its
//! signature, its user name or password. The page shows the refusal as given.
//!
//! Label: property

use owd_format::project::INPUTS;
use owd_web::remote_project_json;

/// Pre-signed addresses as they may be pasted: plain, with a quote mark, a space or a backslash in
/// the signature, and with a password.
const ADDRESSES: [&str; 5] = [
    "https://cdn.example.net/a.tif?X-Amz-Signature=SIGSECRET",
    "https://cdn.example.net/a.tif?X-Amz-Signature=AB'SIGSECRET",
    "https://cdn.example.net/a.tif?X-Amz-Signature=AB SIGSECRET",
    "https://cdn.example.net/a\\b.tif?X-Amz-Signature=SIGSECRET",
    "https://me:PWSECRET@cdn.example.net/a.tif",
];

fn refusal(project: serde_json::Value) -> String {
    remote_project_json(
        "https://h.example/p/?tok=TOKSECRET",
        Some(project.to_string()),
    )
    .expect_err("an address where a path belongs is refused")
}

fn assert_hidden(field: &str, url: &str, e: &str) {
    for secret in ["SIGSECRET", "PWSECRET", "TOKSECRET", "X-Amz"] {
        assert!(!e.contains(secret), "{field} = {url}: {e}");
    }
    assert!(e.contains(field), "{field} = {url}: {e}");
}

#[test]
fn an_address_in_the_dem_or_design_is_refused_without_its_signature() {
    for url in ADDRESSES {
        for field in ["dem", "design"] {
            let e = refusal(serde_json::json!({"owd_project": 1, field: url}));
            assert_hidden(field, url, &e);
            // Not text: the value is named without its address's signature too.
            let e = refusal(serde_json::json!({"owd_project": 1, field: {"url": url}}));
            assert_hidden(field, url, &e);
        }
    }
}

#[test]
fn an_address_in_an_input_is_refused_without_its_signature() {
    for url in ADDRESSES {
        for (key, _, _) in INPUTS {
            let e = refusal(serde_json::json!({"owd_project": 1, "inputs": {key: url}}));
            assert_hidden(&format!("inputs.{key}"), url, &e);
        }
        let e = refusal(serde_json::json!({"owd_project": 1, "inputs": [url]}));
        assert_hidden("inputs", url, &e);
    }
}

#[test]
fn an_address_as_a_files_key_is_refused_without_its_signature() {
    for url in ADDRESSES {
        let e = refusal(serde_json::json!({
            "owd_project": 1,
            "files": {url: "https://cdn.example.net/b.tif?X-Amz-Signature=SIGSECRET"}
        }));
        assert_hidden("files.", url, &e);
    }
}

#[test]
fn a_version_that_is_not_the_number_1_is_named_by_its_type_only() {
    for url in ADDRESSES {
        for v in [
            serde_json::json!(url),
            serde_json::json!([url]),
            serde_json::json!({"v": url}),
        ] {
            let e = refusal(serde_json::json!({"owd_project": v}));
            assert_hidden("owd_project", url, &e);
            assert!(!e.contains("cdn.example.net"), "{v}: {e}");
        }
    }
}

#[test]
fn a_path_of_the_wrong_kind_is_named_by_its_key_only() {
    for (key, path) in [
        ("dem", "terrain/SIGSECRET.png"),
        ("design", "design/SIGSECRET.json"),
        ("dem", "terrain\\SIGSECRET.tif"),
        ("dem", "../SIGSECRET.tif"),
    ] {
        let e = refusal(serde_json::json!({"owd_project": 1, key: path}));
        assert_hidden(key, path, &e);
    }
}

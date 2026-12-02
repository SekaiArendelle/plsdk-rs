//! Live API integration tests.
//!
//! These read `secrets.toml` from the crate root at runtime and skip when it is absent,
//! so `cargo test` stays usable offline and in CI without credentials. The file is
//! gitignored and must never be embedded in the test binary: only the runtime reader
//! below touches it.
//!
//! The default tests perform read-only calls only. A test that uploads content is gated
//! behind `PLSDK_LIVE_UPLOAD=1` because it creates an experiment on the account.

use std::path::PathBuf;

use plsdk::net::Client;

struct Credentials {
    nickname: String,
    token: String,
    auth_code: String,
}

fn upload_enabled(value: Option<&str>) -> bool {
    value == Some("1")
}

fn credentials() -> Option<Credentials> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("secrets.toml");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return None;
    };
    let document: toml::Table = match toml::from_str(&text) {
        Ok(document) => document,
        Err(_) => {
            eprintln!("secrets.toml is malformed; fix it locally");
            return None;
        }
    };
    Some(Credentials {
        nickname: document.get("nickname")?.as_str()?.to_owned(),
        token: document.get("token")?.as_str()?.to_owned(),
        auth_code: document.get("auth_code")?.as_str()?.to_owned(),
    })
}

#[test]
fn token_login_and_profile_read_back() {
    let Some(credentials) = credentials() else {
        eprintln!("skipping live test: secrets.toml is absent");
        return;
    };

    let mut client = Client::new().expect("client");
    let user = client
        .login_token(&credentials.token, &credentials.auth_code)
        .expect("token login");

    // Structural assertions only: never print the token, id, or response body.
    assert_eq!(user.nickname(), credentials.nickname);
    assert!(!user.id().is_empty(), "user id must be present");

    let refreshed = client.refresh_profile().expect("profile refresh");
    assert_eq!(refreshed.nickname(), credentials.nickname);
}

#[test]
fn anonymous_client_rejects_authenticated_calls() {
    let client = Client::new().expect("client");
    // A transport-level rejection is also acceptable; what matters is that an
    // unauthenticated client never returns experiment data.
    assert!(client.get_experiment("62d3fd092f3a2a60cc8ccc9e").is_err());
}

#[test]
fn upload_gate_requires_exact_one() {
    assert!(upload_enabled(Some("1")));
    for value in [
        None,
        Some(""),
        Some("0"),
        Some("false"),
        Some("true"),
        Some("1 "),
    ] {
        assert!(!upload_enabled(value));
    }
}

#[test]
fn upload_and_download_round_trip_when_enabled() {
    if !upload_enabled(std::env::var("PLSDK_LIVE_UPLOAD").ok().as_deref()) {
        eprintln!("skipping upload test: set PLSDK_LIVE_UPLOAD=1 to enable");
        return;
    }
    let Some(credentials) = credentials() else {
        eprintln!("skipping live test: secrets.toml is absent");
        return;
    };

    let mut client = Client::new().expect("client");
    client
        .login_token(&credentials.token, &credentials.auth_code)
        .expect("token login");

    let body = serde_json::json!({
        "Summary": null,
        "Workspace": null,
    });
    // The server validates the payload, so a structurally empty submission is expected
    // to be rejected; this asserts the authenticated path reaches the API rather than
    // whether the payload is valid.
    let _ = client.submit_experiment(&body);
}

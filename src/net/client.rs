//! Blocking HTTP client for the Physics-Lab-AR API.

use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use ureq::Agent;

use crate::net::error::Error;
use crate::net::types::User;

const DEFAULT_DOMAIN: &str = "physics-api-cn.turtlesim.com";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const API_VERSION: &str = "2411";
const DEVICE_IDENTIFIER: &str = "7db01528cf13e2199e141c402d79190e";
const MAX_RETRIES: usize = 3;
const RETRY_BASE: Duration = Duration::from_millis(100);
const RETRY_CAP: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RetryPolicy {
    RetryTransient,
    AtMostOnce,
}

/// A blocking client with one pooled HTTP agent and per-client credentials.
pub struct Client {
    agent: Agent,
    domain: String,
    base_url: String,
    user: Option<User>,
}

impl Client {
    /// Construct an anonymous client without making a login request.
    pub fn new() -> Result<Self, Error> {
        Self::with_domain(DEFAULT_DOMAIN)
    }

    /// Construct a client for a host name, without making a login request.
    pub fn with_domain(domain: impl Into<String>) -> Result<Self, Error> {
        let domain = domain.into();
        let host = domain.trim_end_matches('/');
        let base_url = format!("https://{host}:443/");
        let timeout = DEFAULT_TIMEOUT;
        Ok(Self {
            agent: make_agent(timeout),
            domain,
            base_url,
            user: None,
        })
    }

    /// Set the overall timeout used by the client's shared HTTP agent.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.agent = make_agent(timeout);
        self
    }

    /// Authenticate with an existing token and auth code.
    ///
    /// The response credentials replace the supplied values in the cached user.
    pub fn login_token(&mut self, token: &str, auth_code: &str) -> Result<&User, Error> {
        let payload = authenticate_body(Value::Null, Value::Null);
        let body = encode_json(&payload)?;
        let headers = authenticated_headers(token, auth_code);
        let response = self.post_bytes(
            "Users/Authenticate",
            &headers,
            &body,
            RetryPolicy::RetryTransient,
        )?;
        let response: Value = decode_json(&response)?;
        check_api_status(&response)?;
        let user = parse_authenticated_user(&response, self.domain.clone())?;
        self.user = Some(user);
        self.user.as_ref().ok_or(Error::Unauthorized)
    }

    /// Authenticate with email and password.
    pub fn login_email(&mut self, email: &str, password: &str) -> Result<&User, Error> {
        let payload = authenticate_body(
            Value::String(email.to_owned()),
            Value::String(password.to_owned()),
        );
        let body = encode_json(&payload)?;
        let headers = email_login_headers();
        let response = self.post_bytes(
            "Users/Authenticate",
            &headers,
            &body,
            RetryPolicy::RetryTransient,
        )?;
        let response: Value = decode_json(&response)?;
        check_api_status(&response)?;
        let user = parse_authenticated_user(&response, self.domain.clone())?;
        self.user = Some(user);
        self.user.as_ref().ok_or(Error::Unauthorized)
    }

    /// Return the cached profile created by a successful login.
    pub fn user(&self) -> Result<&User, Error> {
        self.user.as_ref().ok_or(Error::Unauthorized)
    }

    /// Refresh the cached profile with `Users/GetUser`.
    ///
    /// `Contents/GetProfile` looks like the obvious endpoint but returns homepage
    /// widgets (`Data.Experiments`, `Data.Survey`), not the account record; only
    /// `Users/GetUser` returns `Data.User`.
    pub fn refresh_profile(&mut self) -> Result<&User, Error> {
        let (id, token, auth_code) = {
            let user = self.user()?;
            (user.id.clone(), user.token.clone(), user.auth_code.clone())
        };
        let body = encode_json(&json!({ "ID": id }))?;
        let headers = authenticated_headers(&token, &auth_code);
        let response = self.post_bytes(
            "Users/GetUser",
            &headers,
            &body,
            RetryPolicy::RetryTransient,
        )?;
        let response: Value = decode_json(&response)?;
        check_api_status(&response)?;
        let profile = parse_profile(&response)?;

        let user = self.user.as_mut().ok_or(Error::Unauthorized)?;
        user.id = profile.id;
        user.nickname = profile.nickname;
        user.signature = profile.signature;
        user.gold = profile.gold;
        user.level = profile.level;
        user.avatar = profile.avatar;
        user.avatar_region = profile.avatar_region;
        user.decoration = profile.decoration;
        user.verification = profile.verification;
        Ok(user)
    }

    /// Fetch an experiment and return the decoded API response.
    pub fn get_experiment(&self, content_id: &str) -> Result<Value, Error> {
        let user = self.user()?;
        let headers = authenticated_headers(&user.token, &user.auth_code);
        let body = encode_json(&json!({ "ContentID": content_id }))?;
        let response = self.post_bytes(
            "Contents/GetExperiment",
            &headers,
            &body,
            RetryPolicy::RetryTransient,
        )?;
        let response: Value = decode_json(&response)?;
        check_api_status(&response)?;
        Ok(response)
    }

    /// Submit a gzip-compressed JSON body and return the decoded API response.
    pub fn submit_experiment(&self, body: &Value) -> Result<Value, Error> {
        let user = self.user()?;
        let headers = submit_headers(&user.token, &user.auth_code);
        let json_body = encode_json(body)?;
        let gzip_body = gzip_store(&json_body);
        let response = self.post_bytes(
            "Contents/SubmitExperiment",
            &headers,
            &gzip_body,
            RetryPolicy::AtMostOnce,
        )?;
        let response: Value = decode_json(&response)?;
        check_api_status(&response)?;
        Ok(response)
    }

    fn post_bytes(
        &self,
        path: &str,
        headers: &[(&'static str, String)],
        body: &[u8],
        retry_policy: RetryPolicy,
    ) -> Result<Vec<u8>, Error> {
        let url = format!("{}{path}", self.base_url);
        for attempt in 0..=MAX_RETRIES {
            let mut request = self.agent.post(&url);
            for (name, value) in headers {
                request = request.header(*name, value);
            }

            match request.send(body) {
                Ok(mut response) => {
                    let code = response.status().as_u16();
                    if (500..=599).contains(&code) {
                        if should_retry(retry_policy, attempt) {
                            drop(response);
                            thread::sleep(retry_delay(attempt));
                            continue;
                        }
                        return Err(Error::Status { code });
                    }
                    if !(200..=299).contains(&code) {
                        let retry_after = response
                            .headers()
                            .get("Retry-After")
                            .and_then(|value| value.to_str().ok())
                            .and_then(|value| value.parse::<u64>().ok());
                        return Err(map_http_status(code, retry_after));
                    }
                    match response.body_mut().read_to_vec() {
                        Ok(bytes) => return Ok(bytes),
                        Err(_) if should_retry(retry_policy, attempt) => {
                            thread::sleep(retry_delay(attempt));
                        }
                        Err(_) => return Err(transport_error()),
                    }
                }
                Err(_) if should_retry(retry_policy, attempt) => {
                    thread::sleep(retry_delay(attempt));
                }
                Err(_) => return Err(transport_error()),
            }
        }
        Err(transport_error())
    }
}

fn should_retry(policy: RetryPolicy, attempt: usize) -> bool {
    policy == RetryPolicy::RetryTransient && attempt < MAX_RETRIES
}

fn make_agent(timeout: Duration) -> Agent {
    let config = Agent::config_builder()
        .timeout_global(Some(timeout))
        .max_redirects(0)
        .http_status_as_error(false)
        .build();
    Agent::new_with_config(config)
}

fn authenticate_body(login: Value, password: Value) -> Value {
    json!({
        "Login": login,
        "Password": password,
        "Version": 2411,
        "Device": {
            "Identifier": DEVICE_IDENTIFIER,
            "Language": "Chinese"
        }
    })
}

fn authenticated_headers(token: &str, auth_code: &str) -> Vec<(&'static str, String)> {
    vec![
        ("Content-Type", "application/json".to_owned()),
        ("x-API-Token", token.to_owned()),
        ("x-API-AuthCode", auth_code.to_owned()),
    ]
}

fn email_login_headers() -> Vec<(&'static str, String)> {
    vec![
        ("Content-Type", "application/json".to_owned()),
        ("x-API-Token", "null".to_owned()),
    ]
}

fn submit_headers(token: &str, auth_code: &str) -> Vec<(&'static str, String)> {
    vec![
        ("x-API-Token", token.to_owned()),
        ("x-API-AuthCode", auth_code.to_owned()),
        ("x-API-Version", API_VERSION.to_owned()),
        ("Accept-Encoding", "gzip".to_owned()),
        ("Content-Type", "gzipped/json".to_owned()),
    ]
}

fn encode_json(value: &Value) -> Result<Vec<u8>, Error> {
    serde_json::to_vec(value).map_err(|error| Error::Decode(error.to_string()))
}

fn decode_json(bytes: &[u8]) -> Result<Value, Error> {
    serde_json::from_slice(bytes).map_err(|error| Error::Decode(error.to_string()))
}

fn check_api_status(response: &Value) -> Result<(), Error> {
    let status_value = response
        .get("Status")
        .ok_or_else(|| Error::Decode("missing API Status field".to_owned()))?;
    let status = status_value
        .as_i64()
        .ok_or_else(|| Error::Decode("invalid API Status field".to_owned()))?;
    if status == 200 {
        return Ok(());
    }
    let message = response
        .get("Message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Err(Error::Api { status, message })
}

fn parse_authenticated_user(response: &Value, domain: String) -> Result<User, Error> {
    let token = required_string(response, "Token")?;
    let auth_code = required_string(response, "AuthCode")?;
    let profile = parse_profile(response)?;
    Ok(User {
        id: profile.id,
        nickname: profile.nickname,
        signature: profile.signature,
        gold: profile.gold,
        level: profile.level,
        avatar: profile.avatar,
        avatar_region: profile.avatar_region,
        decoration: profile.decoration,
        verification: profile.verification,
        token,
        auth_code,
        domain,
    })
}

struct Profile {
    id: String,
    nickname: String,
    signature: Option<String>,
    gold: i64,
    level: i64,
    avatar: i64,
    avatar_region: i64,
    decoration: i64,
    verification: Option<String>,
}

fn parse_profile(response: &Value) -> Result<Profile, Error> {
    let user = response
        .get("Data")
        .and_then(|data| data.get("User"))
        .ok_or_else(|| Error::Decode("missing Data.User profile".to_owned()))?;
    Ok(Profile {
        id: required_string(user, "ID")?,
        nickname: required_string(user, "Nickname")?,
        signature: optional_string(user, "Signature")?,
        gold: required_i64(user, "Gold")?,
        level: required_i64(user, "Level")?,
        avatar: required_i64(user, "Avatar")?,
        avatar_region: required_i64(user, "AvatarRegion")?,
        decoration: required_i64(user, "Decoration")?,
        verification: optional_string(user, "Verification")?,
    })
}

fn required_string(object: &Value, field: &str) -> Result<String, Error> {
    object
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::Decode(format!("missing or invalid {field} field")))
}

fn optional_string(object: &Value, field: &str) -> Result<Option<String>, Error> {
    match object.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(Error::Decode(format!("invalid {field} field"))),
    }
}

fn required_i64(object: &Value, field: &str) -> Result<i64, Error> {
    object
        .get(field)
        .and_then(Value::as_i64)
        .ok_or_else(|| Error::Decode(format!("missing or invalid {field} field")))
}

fn map_http_status(code: u16, retry_after: Option<u64>) -> Error {
    match code {
        401 | 403 => Error::Unauthorized,
        429 => Error::RateLimited { retry_after },
        _ => Error::Status { code },
    }
}

fn transport_error() -> Error {
    Error::Transport("request failed due to a network transport error".to_owned())
}

fn retry_delay(attempt: usize) -> Duration {
    let multiplier = 1_u32 << attempt.min(8);
    RETRY_BASE
        .checked_mul(multiplier)
        .unwrap_or(RETRY_CAP)
        .min(RETRY_CAP)
}

/// Emit a valid gzip stream containing DEFLATE stored blocks.
///
/// The stored blocks keep this encoder dependency-free while still producing the gzip
/// body expected by `Contents/SubmitExperiment`.
fn gzip_store(input: &[u8]) -> Vec<u8> {
    let block_count = input.len().div_ceil(usize::from(u16::MAX)).max(1);
    let mut output = Vec::with_capacity(input.len() + 18 + block_count * 5);
    output.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0, 0xff]);

    if input.is_empty() {
        output.extend_from_slice(&[0x01, 0, 0, 0xff, 0xff]);
    } else {
        let chunks = input.chunks(usize::from(u16::MAX));
        let chunk_count = chunks.len();
        for (index, chunk) in chunks.enumerate() {
            output.push(u8::from(index + 1 == chunk_count));
            let length = chunk.len() as u16;
            output.extend_from_slice(&length.to_le_bytes());
            output.extend_from_slice(&(!length).to_le_bytes());
            output.extend_from_slice(chunk);
        }
    }

    output.extend_from_slice(&crc32(input).to_le_bytes());
    output.extend_from_slice(&(input.len() as u32).to_le_bytes());
    output
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0_u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_credentials_reject_experiment_calls() {
        let client = Client::new().expect("client construction should not perform I/O");
        assert!(matches!(
            client.get_experiment("content-id"),
            Err(Error::Unauthorized)
        ));
        assert!(matches!(
            client.submit_experiment(&json!({})),
            Err(Error::Unauthorized)
        ));
    }

    #[test]
    fn agent_disables_redirects_and_maps_3xx_to_status() {
        let agent = make_agent(DEFAULT_TIMEOUT);
        assert_eq!(agent.config().max_redirects(), 0);
        assert!(matches!(
            map_http_status(302, None),
            Error::Status { code: 302 }
        ));
    }

    #[test]
    fn mutation_retry_policy_performs_exactly_one_attempt() {
        let mut attempts = 0;
        for attempt in 0..=MAX_RETRIES {
            attempts += 1;
            if !should_retry(RetryPolicy::AtMostOnce, attempt) {
                break;
            }
        }
        assert_eq!(attempts, 1);
    }

    #[test]
    fn api_status_is_required_for_all_response_shapes() {
        for body in [b"{}".as_slice(), b"null".as_slice()] {
            let response = decode_json(body).expect("valid JSON response body");
            assert!(matches!(check_api_status(&response), Err(Error::Decode(_))));
        }
    }

    #[test]
    fn request_headers_have_exact_values() {
        let headers = submit_headers("token-value", "auth-value");
        let actual: Vec<(&str, &str)> = headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        assert_eq!(
            actual,
            vec![
                ("x-API-Token", "token-value"),
                ("x-API-AuthCode", "auth-value"),
                ("x-API-Version", "2411"),
                ("Accept-Encoding", "gzip"),
                ("Content-Type", "gzipped/json"),
            ]
        );

        let json_headers = authenticated_headers("token-value", "auth-value");
        let json_actual: Vec<(&str, &str)> = json_headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        assert_eq!(
            json_actual,
            vec![
                ("Content-Type", "application/json"),
                ("x-API-Token", "token-value"),
                ("x-API-AuthCode", "auth-value"),
            ]
        );
    }

    #[test]
    fn gzip_body_round_trips_to_original_json_bytes() {
        let original = br#"{"Summary":{"Title":"test"},"Workspace":{}}"#;
        let compressed = gzip_store(original);
        assert_eq!(decode_stored_gzip(&compressed), original);
    }

    #[test]
    fn http_status_codes_map_to_expected_errors() {
        assert!(matches!(
            map_http_status(400, None),
            Error::Status { code: 400 }
        ));
        assert!(matches!(map_http_status(401, None), Error::Unauthorized));
        assert!(matches!(map_http_status(403, None), Error::Unauthorized));
        assert!(matches!(
            map_http_status(429, Some(7)),
            Error::RateLimited {
                retry_after: Some(7)
            }
        ));
        assert!(matches!(
            map_http_status(503, None),
            Error::Status { code: 503 }
        ));
    }

    fn decode_stored_gzip(compressed: &[u8]) -> Vec<u8> {
        assert!(compressed.starts_with(&[0x1f, 0x8b, 0x08]));
        let mut cursor = 10;
        let mut decoded = Vec::new();
        loop {
            let header = compressed[cursor];
            cursor += 1;
            assert_eq!(header & 0b110, 0, "expected a stored DEFLATE block");
            let final_block = header & 1 != 0;
            let length = u16::from_le_bytes([compressed[cursor], compressed[cursor + 1]]);
            let inverse = u16::from_le_bytes([compressed[cursor + 2], compressed[cursor + 3]]);
            assert_eq!(length, !inverse);
            cursor += 4;
            decoded.extend_from_slice(&compressed[cursor..cursor + usize::from(length)]);
            cursor += usize::from(length);
            if final_block {
                break;
            }
        }

        let expected_crc = u32::from_le_bytes(compressed[cursor..cursor + 4].try_into().unwrap());
        let expected_size =
            u32::from_le_bytes(compressed[cursor + 4..cursor + 8].try_into().unwrap());
        assert_eq!(expected_crc, crc32(&decoded));
        assert_eq!(expected_size, decoded.len() as u32);
        decoded
    }
}

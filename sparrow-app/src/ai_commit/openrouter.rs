//! OpenRouter OAuth PKCE and credential exchange.

use std::{
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;
use zeroize::Zeroizing;

use super::providers::CloudEndpoint;

const AUTH_URL: &str = "https://openrouter.ai/auth";
const EXCHANGE_URL: &str = "https://openrouter.ai/api/v1/auth/keys";
const AUTHORIZATION_TIMEOUT: Duration = Duration::from_secs(9 * 60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_CALLBACK_HEADER_BYTES: usize = 8 * 1024;
const MAX_CALLBACK_READ_TIME: Duration = Duration::from_secs(5);
const MAX_EXCHANGE_RESPONSE_BYTES: u64 = 16 * 1024;

#[derive(Clone)]
pub(crate) struct ManualSession {
    verifier: Zeroizing<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum CallbackError {
    Invalid,
    Denied,
}

pub(crate) fn manual_authorization() -> Result<(ManualSession, Url), String> {
    let verifier = random_token()?;
    let challenge = code_challenge(&verifier);
    let url = authorization_url(&challenge, None, None)?;
    Ok((ManualSession { verifier }, url))
}

pub(crate) fn exchange_manual_code(
    endpoint: &CloudEndpoint,
    session: &ManualSession,
    code: &str,
) -> Result<(), String> {
    exchange_and_save(endpoint, &session.verifier, code)
}

pub(crate) fn connect_with_callback(
    endpoint: &CloudEndpoint,
    cancelled: Arc<AtomicBool>,
) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("OpenRouter authorization was cancelled.".into());
    }
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .map_err(|_| {
            "Unable to start the local OpenRouter authorization callback.".to_owned()
        })?;
    listener.set_nonblocking(true).map_err(|_| {
        "Unable to prepare the local OpenRouter authorization callback.".to_owned()
    })?;

    let verifier = random_token()?;
    let state = random_token()?;
    let challenge = code_challenge(&verifier);
    let callback_url = Url::parse(&format!(
        "http://127.0.0.1:{}/callback",
        listener
            .local_addr()
            .map_err(|_| {
                "Unable to prepare the local OpenRouter authorization callback."
                    .to_owned()
            })?
            .port()
    ))
    .map_err(|_| {
        "Unable to prepare the local OpenRouter authorization callback.".to_owned()
    })?;
    let authorization =
        authorization_url(&challenge, Some(&callback_url), Some(&state))?;
    if cancelled.load(Ordering::Relaxed) {
        return Err("OpenRouter authorization was cancelled.".into());
    }
    open::that(authorization.as_str()).map_err(|_| {
        "Unable to open OpenRouter in the default browser.".to_owned()
    })?;

    let code =
        Zeroizing::new(receive_authorization_code(listener, &state, &cancelled)?);
    exchange_and_save(endpoint, &verifier, &code)
}

fn random_token() -> Result<Zeroizing<String>, String> {
    let mut random = Zeroizing::new([0_u8; 32]);
    getrandom::fill(&mut random[..]).map_err(|_| {
        "The operating system could not create a secure authorization token."
            .to_owned()
    })?;
    Ok(Zeroizing::new(URL_SAFE_NO_PAD.encode(&random[..])))
}

fn code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn authorization_url(
    challenge: &str,
    callback_url: Option<&Url>,
    state: Option<&str>,
) -> Result<Url, String> {
    let mut url = Url::parse(AUTH_URL).map_err(|_| {
        "Unable to prepare the OpenRouter authorization URL.".to_owned()
    })?;
    let mut query = url.query_pairs_mut();
    query
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("key_label", "Sparrow");
    if let Some(callback_url) = callback_url {
        query.append_pair("callback_url", callback_url.as_str());
    }
    if let Some(state) = state {
        query.append_pair("state", state);
    }
    drop(query);
    Ok(url)
}

fn receive_authorization_code(
    listener: TcpListener,
    expected_state: &str,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let deadline = Instant::now() + AUTHORIZATION_TIMEOUT;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err("OpenRouter authorization was cancelled.".into());
        }
        if Instant::now() >= deadline {
            return Err(
                "OpenRouter authorization timed out. Start a new connection attempt.".into(),
            );
        }
        match listener.accept() {
            Ok((mut stream, peer)) => {
                if peer.ip() != IpAddr::V4(Ipv4Addr::LOCALHOST) {
                    continue;
                }
                let request = read_request_line(&mut stream).and_then(|line| {
                    parse_callback_request_line(&line, expected_state)
                });
                match request {
                    Ok(code) => {
                        write_callback_response(
                            &mut stream,
                            "200 OK",
                            "OpenRouter connected to Sparrow. You can close this tab.",
                        );
                        return Ok(code);
                    }
                    Err(CallbackError::Denied) => {
                        write_callback_response(
                            &mut stream,
                            "403 Forbidden",
                            "Authorization was not completed. Return to Sparrow and try again.",
                        );
                        return Err("OpenRouter authorization was denied or could not be completed.".into());
                    }
                    Err(CallbackError::Invalid) => {
                        write_callback_response(
                            &mut stream,
                            "400 Bad Request",
                            "This authorization response could not be verified. Return to Sparrow and retry.",
                        );
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(100));
            }
            Err(_) => {
                return Err(
                    "The local OpenRouter authorization callback failed.".into()
                );
            }
        }
    }
}

fn read_request_line(stream: &mut TcpStream) -> Result<String, CallbackError> {
    let deadline = Instant::now() + MAX_CALLBACK_READ_TIME;
    let mut header = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        if header.len() >= MAX_CALLBACK_HEADER_BYTES {
            return Err(CallbackError::Invalid);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(CallbackError::Invalid);
        }
        stream
            .set_read_timeout(Some(remaining.min(Duration::from_secs(2))))
            .map_err(|_| CallbackError::Invalid)?;
        let limit = chunk.len().min(MAX_CALLBACK_HEADER_BYTES - header.len());
        let read = stream
            .read(&mut chunk[..limit])
            .map_err(|_| CallbackError::Invalid)?;
        if read == 0 {
            return Err(CallbackError::Invalid);
        }
        header.extend_from_slice(&chunk[..read]);
        if header.windows(4).any(|window| window == b"\r\n\r\n") {
            let line = header
                .split(|byte| *byte == b'\n')
                .next()
                .ok_or(CallbackError::Invalid)?;
            return std::str::from_utf8(line)
                .map(|line| line.trim_end_matches('\r').to_owned())
                .map_err(|_| CallbackError::Invalid);
        }
    }
}

fn parse_callback_request_line(
    line: &str,
    expected_state: &str,
) -> Result<String, CallbackError> {
    let mut parts = line.split_whitespace();
    if parts.next() != Some("GET") {
        return Err(CallbackError::Invalid);
    }
    let target = parts.next().ok_or(CallbackError::Invalid)?;
    if !matches!(parts.next(), Some("HTTP/1.0" | "HTTP/1.1"))
        || parts.next().is_some()
        || !target.starts_with('/')
    {
        return Err(CallbackError::Invalid);
    }
    let url = Url::parse(&format!("http://127.0.0.1{target}"))
        .map_err(|_| CallbackError::Invalid)?;
    if url.path() != "/callback" || url.fragment().is_some() {
        return Err(CallbackError::Invalid);
    }

    let mut code = None;
    let mut state = None;
    let mut denied = false;
    for (name, value) in url.query_pairs() {
        match name.as_ref() {
            "code" if code.is_none() => code = Some(value.into_owned()),
            "state" if state.is_none() => state = Some(value.into_owned()),
            "error" => denied = true,
            "code" | "state" => return Err(CallbackError::Invalid),
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return Err(CallbackError::Invalid);
    }
    if denied {
        return Err(CallbackError::Denied);
    }
    let code = code.ok_or(CallbackError::Invalid)?;
    validate_auth_code(&code).map_err(|_| CallbackError::Invalid)?;
    Ok(code)
}

fn write_callback_response(stream: &mut TcpStream, status: &str, message: &str) {
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Sparrow</title><p>{message}</p>"
    );
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.write_all(response.as_bytes());
}

fn validate_auth_code(code: &str) -> Result<(), String> {
    if code.is_empty()
        || code.len() > 4096
        || !code.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return Err("The OpenRouter authorization code is invalid.".into());
    }
    Ok(())
}

fn exchange_and_save(
    endpoint: &CloudEndpoint,
    verifier: &str,
    code: &str,
) -> Result<(), String> {
    validate_auth_code(code.trim())?;
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|_| {
            "Unable to prepare the OpenRouter credential exchange.".to_owned()
        })?;
    let request = ExchangeRequest {
        code: code.trim(),
        code_verifier: verifier,
        code_challenge_method: "S256",
    };
    let response =
        client
            .post(EXCHANGE_URL)
            .json(&request)
            .send()
            .map_err(|_| {
                "Could not reach OpenRouter to exchange the authorization code."
                    .to_owned()
            })?;
    if !response.status().is_success() {
        return Err(match response.status().as_u16() {
            403 => "OpenRouter rejected or expired the authorization code. Start a new connection attempt.".into(),
            _ => "OpenRouter could not exchange the authorization code.".into(),
        });
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_EXCHANGE_RESPONSE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| {
            "Unable to read OpenRouter's credential response.".to_owned()
        })?;
    if bytes.len() as u64 > MAX_EXCHANGE_RESPONSE_BYTES {
        return Err(
            "OpenRouter's credential response exceeded the size limit.".into()
        );
    }
    let response: KeyResponse = serde_json::from_slice(&bytes).map_err(|_| {
        "OpenRouter returned an unreadable credential response.".to_owned()
    })?;
    let key = Zeroizing::new(response.key);
    endpoint.save_key(&key)
}

#[derive(Serialize)]
struct ExchangeRequest<'a> {
    code: &'a str,
    code_verifier: &'a str,
    code_challenge_method: &'static str,
}

#[derive(Deserialize)]
struct KeyResponse {
    key: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_uses_the_s256_url_safe_no_padding_challenge() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            code_challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn manual_authorization_omits_callback_and_never_exposes_the_verifier() {
        let (session, url) = manual_authorization().unwrap();
        let query = url.query_pairs().collect::<Vec<_>>();
        assert_eq!(url.origin().ascii_serialization(), "https://openrouter.ai");
        assert_eq!(url.path(), "/auth");
        assert_eq!(
            query
                .iter()
                .find(|(name, _)| name == "code_challenge_method")
                .unwrap()
                .1,
            "S256"
        );
        assert_eq!(
            query
                .iter()
                .find(|(name, _)| name == "key_label")
                .unwrap()
                .1,
            "Sparrow"
        );
        assert!(
            !query
                .iter()
                .any(|(name, _)| name == "callback_url" || name == "state")
        );
        let challenge = &query
            .iter()
            .find(|(name, _)| name == "code_challenge")
            .unwrap()
            .1;
        let expected = code_challenge(&session.verifier);
        assert_eq!(challenge.as_ref(), expected.as_str());
        assert!(!url.as_str().contains(session.verifier.as_str()));
    }

    #[test]
    fn callback_authorization_url_binds_loopback_callback_to_random_state() {
        let callback = Url::parse("http://127.0.0.1:49152/callback").unwrap();
        let url = authorization_url("challenge", Some(&callback), Some("state-1"))
            .unwrap();
        let query = url.query_pairs().collect::<Vec<_>>();
        assert_eq!(
            query
                .iter()
                .find(|(name, _)| name == "callback_url")
                .unwrap()
                .1,
            callback.as_str()
        );
        assert_eq!(
            query.iter().find(|(name, _)| name == "state").unwrap().1,
            "state-1"
        );
        assert_eq!(
            query
                .iter()
                .find(|(name, _)| name == "code_challenge")
                .unwrap()
                .1,
            "challenge"
        );
    }

    #[test]
    fn callback_accepts_only_the_expected_state_and_a_single_code() {
        assert_eq!(
            parse_callback_request_line(
                "GET /callback?code=auth_code_123&state=state-1 HTTP/1.1",
                "state-1"
            ),
            Ok("auth_code_123".into())
        );
        for request in [
            "GET /callback?code=auth_code_123&state=wrong HTTP/1.1",
            "GET /callback?code=one&code=two&state=state-1 HTTP/1.1",
            "GET /other?code=auth_code_123&state=state-1 HTTP/1.1",
            "POST /callback?code=auth_code_123&state=state-1 HTTP/1.1",
        ] {
            assert_eq!(
                parse_callback_request_line(request, "state-1"),
                Err(CallbackError::Invalid),
                "accepted {request}"
            );
        }
    }

    #[test]
    fn callback_reports_denial_only_after_matching_state() {
        assert_eq!(
            parse_callback_request_line(
                "GET /callback?error=access_denied&state=state-1 HTTP/1.1",
                "state-1"
            ),
            Err(CallbackError::Denied)
        );
        assert_eq!(
            parse_callback_request_line(
                "GET /callback?error=access_denied&state=wrong HTTP/1.1",
                "state-1"
            ),
            Err(CallbackError::Invalid)
        );
    }

    #[test]
    fn authorization_codes_reject_whitespace_and_unbounded_values() {
        assert!(validate_auth_code("valid-code").is_ok());
        assert!(validate_auth_code("not a code").is_err());
        assert!(validate_auth_code(&"x".repeat(4097)).is_err());
    }
}

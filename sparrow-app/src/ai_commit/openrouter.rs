//! OpenRouter browser authorization using PKCE S256.
//! https://openrouter.ai/docs/guides/overview/auth/oauth

use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;
use zeroize::Zeroizing;

use super::providers::Provider;

const AUTH_URL: &str = "https://openrouter.ai/auth";
const EXCHANGE_URL: &str = "https://openrouter.ai/api/v1/auth/keys";
const SESSION_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_MESSAGE_BYTES: u64 = 16 * 1024;
const CALLBACK_PATH: &str = "/sparrow/oauth";

pub(crate) struct Authorization {
    verifier: Zeroizing<String>,
    state: String,
    started: Instant,
}

impl Authorization {
    pub(crate) fn new() -> Result<Self, String> {
        Ok(Self {
            verifier: Zeroizing::new(random_token()?),
            state: random_token()?,
            started: Instant::now(),
        })
    }

    pub(crate) fn browser_url(&self, callback: Option<&Url>) -> Url {
        let mut url =
            Url::parse(AUTH_URL).expect("valid OpenRouter authorization URL");
        url.query_pairs_mut()
            .append_pair("key_label", "Sparrow")
            .append_pair("code_challenge", &challenge(&self.verifier))
            .append_pair("code_challenge_method", "S256");
        if let Some(callback) = callback {
            url.query_pairs_mut()
                .append_pair("callback_url", callback.as_str())
                .append_pair("state", &self.state);
        }
        url
    }

    pub(crate) fn exchange(
        self,
        code: Zeroizing<String>,
        cancelled: &AtomicBool,
    ) -> Result<(), String> {
        check_pending(self.started, cancelled)?;
        if !valid_code(&code) {
            return Err("Enter a valid OpenRouter authorization code.".into());
        }
        #[derive(Serialize)]
        struct Exchange<'a> {
            code: &'a str,
            code_verifier: &'a str,
            code_challenge_method: &'static str,
        }
        #[derive(Deserialize)]
        struct Key {
            key: String,
        }
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| {
                "Unable to prepare the OpenRouter authorization request.".to_owned()
            })?;
        let response = client
            .post(EXCHANGE_URL)
            .json(&Exchange {
                code: &code,
                code_verifier: &self.verifier,
                code_challenge_method: "S256",
            })
            .send()
            .map_err(|_| {
                "Could not reach OpenRouter to exchange the code.".to_owned()
            })?;
        if !response.status().is_success() {
            return Err("OpenRouter rejected the authorization code. Start a new sign-in if the code expired.".into());
        }
        let mut bytes = Zeroizing::new(Vec::new());
        response
            .take(MAX_MESSAGE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| {
                "Could not read the OpenRouter authorization response.".to_owned()
            })?;
        if bytes.len() as u64 > MAX_MESSAGE_BYTES {
            return Err(
                "OpenRouter returned an oversized authorization response.".into()
            );
        }
        let key = Zeroizing::new(
            serde_json::from_slice::<Key>(&bytes)
                .map_err(|_| {
                    "OpenRouter did not return a readable API key.".to_owned()
                })?
                .key,
        );
        check_pending(self.started, cancelled)?;
        Provider::OpenRouter
            .cloud_endpoint()
            .expect("OpenRouter endpoint")
            .save_key(&key)
    }
}

pub(crate) fn sign_in_with_loopback(cancelled: &AtomicBool) -> Result<(), String> {
    let request = Authorization::new()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| {
        "The private callback listener is unavailable. Use Enter browser code instead.".to_owned()
    })?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "Could not prepare the private sign-in listener.".to_owned())?;
    let endpoint = listener.local_addr().map_err(|_| {
        "Could not read the private sign-in listener address.".to_owned()
    })?;
    let callback = Url::parse(&format!("http://{endpoint}{CALLBACK_PATH}"))
        .map_err(|_| {
            "Could not create a private sign-in callback URL.".to_owned()
        })?;
    check_pending(request.started, cancelled)?;
    open::that_detached(request.browser_url(Some(&callback)).as_str()).map_err(
        |_| {
            "Could not open the browser. Use Enter browser code if needed."
                .to_owned()
        },
    )?;
    let code = loop {
        check_pending(request.started, cancelled)?;
        match listener.accept() {
            Ok((mut stream, _)) => {
                let timeout = Some(Duration::from_millis(300));
                if stream.set_read_timeout(timeout).is_err()
                    || stream.set_write_timeout(timeout).is_err()
                {
                    continue;
                }
                let code = read_callback_line(&mut stream, cancelled)
                    .and_then(|line| callback_code(&line, &request.state));
                let response = if code.is_some() {
                    "HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nReturn to Sparrow to check sign-in."
                } else {
                    "HTTP/1.1 400 Bad Request\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThe Sparrow sign-in callback was not accepted."
                };
                let _ = stream.write_all(response.as_bytes());
                if let Some(code) = code {
                    break code;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                return Err(
                    "The private sign-in listener stopped. Start a new sign-in."
                        .into(),
                );
            }
        }
    };
    drop(listener);
    request.exchange(code, cancelled)
}

fn read_callback_line(
    stream: &mut TcpStream,
    cancelled: &AtomicBool,
) -> Option<Zeroizing<String>> {
    let start = Instant::now();
    let mut bytes = Zeroizing::new(Vec::new());
    let mut chunk = Zeroizing::new([0; 1024]);
    while start.elapsed() < Duration::from_secs(1)
        && !cancelled.load(Ordering::Acquire)
    {
        let size = stream.read(chunk.as_mut()).ok()?;
        if size == 0 || bytes.len() + size > MAX_MESSAGE_BYTES as usize {
            return None;
        }
        bytes.extend_from_slice(&chunk[..size]);
        if let Some(newline) = bytes.iter().position(|byte| *byte == b'\n') {
            let line = std::str::from_utf8(&bytes[..=newline]).ok()?;
            return Some(Zeroizing::new(line.to_owned()));
        }
    }
    None
}

fn check_pending(started: Instant, cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Acquire) {
        return Err("OpenRouter sign-in cancelled.".into());
    }
    if started.elapsed() >= SESSION_TIMEOUT {
        return Err("OpenRouter sign-in expired. Start a new sign-in.".into());
    }
    Ok(())
}

fn random_token() -> Result<String, String> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    getrandom::fill(bytes.as_mut())
        .map_err(|_| "Could not generate a secure sign-in token.".to_owned())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes.as_ref()))
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn valid_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 4096
        && code.bytes().all(|byte| byte.is_ascii_graphic())
}

fn callback_code(line: &str, state: &str) -> Option<Zeroizing<String>> {
    if !line.ends_with("\r\n") {
        return None;
    }
    let mut words = line.split_whitespace();
    if words.next()? != "GET" {
        return None;
    }
    let target = words.next()?;
    if !matches!(words.next(), Some("HTTP/1.0" | "HTTP/1.1"))
        || words.next().is_some()
    {
        return None;
    }
    let (path, query) = target.split_once('?')?;
    if path != CALLBACK_PATH {
        return None;
    }
    let mut received_state = None;
    let mut code = None;
    for (name, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match name.as_ref() {
            "state" if received_state.is_none() => received_state = Some(value),
            "code" if code.is_none() && valid_code(&value) => {
                code = Some(Zeroizing::new(value.into_owned()));
            }
            _ => return None,
        }
    }
    if received_state.as_deref() != Some(state) {
        return None;
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openrouter_pkce_matches_rfc_7636() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn openrouter_browser_url_never_contains_the_verifier() {
        let request = Authorization::new().unwrap();
        let callback = Url::parse("http://127.0.0.1:32123/sparrow/oauth").unwrap();
        let loopback = request.browser_url(Some(&callback));
        let query: std::collections::BTreeMap<_, _> =
            loopback.query_pairs().collect();
        assert_eq!(query["state"], request.state);
        assert_eq!(query["callback_url"], callback.as_str());
        assert_eq!(query["code_challenge_method"], "S256");
        assert!(!loopback.as_str().contains(request.verifier.as_str()));
        let manual = request.browser_url(None);
        assert!(
            !manual
                .query_pairs()
                .any(|(name, _)| name == "state" || name == "callback_url")
        );
    }

    #[test]
    fn openrouter_callback_requires_one_code_and_matching_state() {
        let accepted =
            "GET /sparrow/oauth?code=fixture-code&state=fixture-state HTTP/1.1\r\n";
        assert_eq!(
            callback_code(accepted, "fixture-state").unwrap().as_str(),
            "fixture-code"
        );
        assert!(callback_code(accepted, "other-state").is_none());
        for invalid in [
            "GET /wrong?code=fixture-code&state=fixture-state HTTP/1.1\r\n",
            "GET /sparrow/oauth?code=one&code=two&state=fixture-state HTTP/1.1\r\n",
            "GET /sparrow/oauth?code=one&state=fixture-state&state=fixture-state HTTP/1.1\r\n",
            "GET /sparrow/oauth?code=one HTTP/1.1\r\n",
            "POST /sparrow/oauth?code=one&state=fixture-state HTTP/1.1\r\n",
            "GET /sparrow/oauth?code=%0Abad&state=fixture-state HTTP/1.1\r\n",
        ] {
            assert!(callback_code(invalid, "fixture-state").is_none());
        }
    }

    #[test]
    fn openrouter_cancel_and_expiry_are_checked_before_exchange() {
        let cancel = AtomicBool::new(true);
        assert!(
            check_pending(Instant::now(), &cancel)
                .unwrap_err()
                .contains("cancelled")
        );
        cancel.store(false, Ordering::Release);
        assert!(
            check_pending(Instant::now() - SESSION_TIMEOUT, &cancel)
                .unwrap_err()
                .contains("expired")
        );
    }
}

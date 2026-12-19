use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    routing::get,
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    ptr,
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::TcpListener,
    sync::{oneshot, Mutex},
    time::timeout,
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

const ORIGIN: &str = "https://auth.openai.com";
const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const DISCOVERY: &str = "https://auth.openai.com/.well-known/openid-configuration";
const JWKS: &str = "https://auth.openai.com/.well-known/jwks.json";
const RESOURCE: &str = "https://api.openai.com/v1";
const DIRECT_SCOPE: &str = "chatgpt.tokens.use.direct";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

#[derive(Serialize, Deserialize)]
struct Record {
    host_id: String,
    registration: Option<Registration>,
    tokens: Option<Tokens>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Registration {
    client_id: String,
    subject: String,
}

#[derive(Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
    id: String,
    scopes: String,
    expires_at: i64,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    scope: Option<String>,
    expires_in: u32,
    token_type: String,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    nonce: String,
}

#[derive(Deserialize)]
struct Discovery {
    revocation_endpoint: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionStatus {
    pub signed_in: bool,
    pub plan_enabled: bool,
}

pub struct Auth {
    path: PathBuf,
    record: Mutex<Record>,
}

impl Auth {
    pub fn load(path: PathBuf) -> Result<Self, String> {
        let record = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&dpapi(&bytes, false)?)
                .map_err(|_| "The saved ChatGPT connection has an invalid format.")?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let record = Record {
                    host_id: format!("urn:uuid:{}", Uuid::new_v4()),
                    registration: None,
                    tokens: None,
                };
                save(&path, &record)?;
                record
            }
            Err(_) => return Err("The protected ChatGPT connection could not be read.".into()),
        };
        Ok(Self {
            path,
            record: Mutex::new(record),
        })
    }

    pub async fn status(&self) -> ConnectionStatus {
        let record = self.record.lock().await;
        status(&record)
    }

    pub async fn sign_in(&self, client: &Client) -> Result<ConnectionStatus, String> {
        let mut record = self.record.lock().await;
        let saved_client = record.registration.as_ref().map(|r| r.client_id.as_str());
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| "Could not start the local sign-in callback.")?;
        let port = listener
            .local_addr()
            .map_err(|_| "Could not select the local callback port.")?
            .port();
        let redirect = format!("http://127.0.0.1:{port}/auth/callback");
        let expected_state = random_string();
        let nonce = random_string();
        let verifier = random_string();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse(AUTHORIZE).expect("static authorize URL");
        {
            let mut query = url.query_pairs_mut();
            query.extend_pairs([
                ("client_id", saved_client.unwrap_or("dynamic_agent_client")),
                ("ext_agent_host_id", &record.host_id),
                ("response_type", "code"),
                ("redirect_uri", &redirect),
                ("scope", SCOPES),
                ("resource", RESOURCE),
                ("state", &expected_state),
                ("nonce", &nonce),
                ("code_challenge_method", "S256"),
                ("code_challenge", &challenge),
            ]);
            if saved_client.is_none() {
                query.append_pair("agent_name_hint", "MyFinance");
            } else if let Some(tokens) = &record.tokens {
                query.append_pair("id_token_hint", &tokens.id);
                if !has_plan(&tokens.scopes) {
                    query.append_pair("prompt", "consent");
                }
            }
        }

        let (returned, result) = oneshot::channel();
        let (stop, stopping) = oneshot::channel();
        let router = Router::new()
            .route("/auth/callback", get(receive_callback))
            .with_state(Arc::new(CallbackState {
                expected_state,
                returned: Mutex::new(Some(returned)),
            }));
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = stopping.await;
                })
                .await;
        });
        let callback = if opener::open(url.as_str()).is_ok() {
            match timeout(Duration::from_secs(180), result).await {
                Ok(Ok(callback)) => Ok(callback),
                _ => Err("ChatGPT sign-in timed out. Start a new attempt."),
            }
        } else {
            Err("The default browser could not be opened.")
        };
        let _ = stop.send(());
        let mut server = server;
        if timeout(Duration::from_secs(1), &mut server).await.is_err() {
            server.abort();
        }
        let callback = callback?;
        if callback.error.is_some() {
            return Err("ChatGPT authorization was declined or interrupted.".into());
        }
        let client_id = match (saved_client, callback.client_id.as_deref()) {
            (Some(saved), None) => saved.to_owned(),
            (Some(saved), Some(returned)) if saved == returned => saved.to_owned(),
            (None, Some(returned)) if valid_client_id(returned) => returned.to_owned(),
            _ => return Err("The sign-in returned an unexpected registration.".into()),
        };
        let code = callback
            .code
            .ok_or("The sign-in returned no authorization code.")?;
        let reply = token_request(
            client,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &client_id),
                ("code", &code),
                ("code_verifier", &verifier),
                ("redirect_uri", &redirect),
                ("resource", RESOURCE),
            ],
        )
        .await
        .map_err(|error| error.message)?;
        let id = reply
            .id_token
            .ok_or("ChatGPT did not return a verifiable ID token.")?;
        let subject = verify_id(client, &id, &client_id, &nonce).await?;
        if record
            .registration
            .as_ref()
            .is_some_and(|previous| previous.subject != subject)
        {
            return Err("The sign-in returned a different ChatGPT account.".into());
        }
        let next = Record {
            host_id: record.host_id.clone(),
            registration: Some(Registration { client_id, subject }),
            tokens: Some(Tokens {
                access: reply.access_token,
                refresh: reply.refresh_token.unwrap_or_default(),
                id,
                scopes: reply.scope.unwrap_or_default(),
                expires_at: expires_at(reply.expires_in),
            }),
        };
        save(&self.path, &next)?;
        *record = next;
        Ok(status(&record))
    }

    pub async fn access(&self, client: &Client, force_refresh: bool) -> Result<String, String> {
        let mut record = self.record.lock().await;
        let registration = record
            .registration
            .as_ref()
            .ok_or("Connect ChatGPT first.")?;
        let current = record.tokens.as_ref().ok_or("Connect ChatGPT first.")?;
        if !has_plan(&current.scopes) {
            return Err(
                "ChatGPT plan usage was not granted. Reconnect and review the permission.".into(),
            );
        }
        if !force_refresh && current.expires_at > expires_at(60) {
            return Ok(current.access.clone());
        }
        if current.refresh.is_empty() {
            return Err("This session has no renewable credential. Reconnect ChatGPT.".into());
        }
        let result = token_request(
            client,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &registration.client_id),
                ("refresh_token", &current.refresh),
                ("resource", RESOURCE),
            ],
        )
        .await;
        let reply = match result {
            Ok(reply) => reply,
            Err(error) if error.terminal => {
                record.tokens = None;
                save(&self.path, &record)?;
                return Err(
                    "The ChatGPT session expired or was revoked. Reconnect ChatGPT.".into(),
                );
            }
            Err(error) => return Err(error.message),
        };
        let next = Record {
            host_id: record.host_id.clone(),
            registration: record.registration.clone(),
            tokens: Some(Tokens {
                access: reply.access_token,
                refresh: reply
                    .refresh_token
                    .unwrap_or_else(|| current.refresh.clone()),
                id: current.id.clone(),
                scopes: reply.scope.unwrap_or_else(|| current.scopes.clone()),
                expires_at: expires_at(reply.expires_in),
            }),
        };
        // Keep the rotated token in memory even if saving it fails.
        *record = next;
        save(&self.path, &record)?;
        let saved = record.tokens.as_ref().expect("replacement token");
        if !has_plan(&saved.scopes) {
            return Err("The refreshed session no longer grants ChatGPT plan usage.".into());
        }
        Ok(saved.access.clone())
    }

    pub async fn sign_out(&self, client: &Client) -> Result<String, String> {
        let mut record = self.record.lock().await;
        let remote =
            if let (Some(registration), Some(tokens)) = (&record.registration, &record.tokens) {
                if tokens.refresh.is_empty() {
                    false
                } else {
                    revoke(client, &registration.client_id, &tokens.refresh).await
                }
            } else {
                return Ok("No ChatGPT session is active.".into());
            };
        record.tokens = None;
        save(&self.path, &record)?;
        Ok(if remote {
            "Signed out and verified remote session revocation."
        } else {
            "Signed out locally. Remote revocation was unconfirmed. You can disconnect the app in ChatGPT settings."
        }.into())
    }
}

fn status(record: &Record) -> ConnectionStatus {
    ConnectionStatus {
        signed_in: record.tokens.is_some(),
        plan_enabled: record
            .tokens
            .as_ref()
            .is_some_and(|tokens| has_plan(&tokens.scopes)),
    }
}

fn valid_client_id(value: &str) -> bool {
    value.starts_with("oaiapp_")
        && value.len() > 7
        && value.len() <= 180
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

fn has_plan(scopes: &str) -> bool {
    scopes
        .split_ascii_whitespace()
        .any(|scope| scope == DIRECT_SCOPE)
}

fn random_string() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn expires_at(seconds: u32) -> i64 {
    chrono::Utc::now().timestamp() + i64::from(seconds)
}

struct CallbackState {
    expected_state: String,
    returned: Mutex<Option<oneshot::Sender<Callback>>>,
}

#[derive(Deserialize)]
struct Callback {
    state: String,
    client_id: Option<String>,
    code: Option<String>,
    error: Option<String>,
}

async fn receive_callback(
    State(attempt): State<Arc<CallbackState>>,
    Query(query): Query<Callback>,
) -> (
    StatusCode,
    [(header::HeaderName, &'static str); 2],
    &'static str,
) {
    let headers = [
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
    ];
    if query.state != attempt.expected_state
        || (query.error.is_none() && query.code.as_ref().is_none_or(String::is_empty))
    {
        return (
            StatusCode::BAD_REQUEST,
            headers,
            "This callback does not match the active sign-in.",
        );
    }
    if let Some(returned) = attempt.returned.lock().await.take() {
        let _ = returned.send(query);
        return (
            StatusCode::OK,
            headers,
            "Return to MyFinance Phase 0 to see the authorization result.",
        );
    }
    (
        StatusCode::GONE,
        headers,
        "This sign-in callback has already been used.",
    )
}

async fn verify_id(
    client: &Client,
    token: &str,
    client_id: &str,
    nonce: &str,
) -> Result<String, String> {
    let header = decode_header(token).map_err(|_| "The ChatGPT ID token format was invalid.")?;
    if header.alg != Algorithm::RS256 {
        return Err("The ChatGPT ID token used an unexpected signature algorithm.".into());
    }
    let key_id = header
        .kid
        .ok_or("The ChatGPT ID token did not identify its signing key.")?;
    let keys: JwkSet = client
        .get(JWKS)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| "Could not load the OpenAI signing keys.")?
        .json()
        .await
        .map_err(|_| "The OpenAI signing keys could not be read.")?;
    let key = keys
        .find(&key_id)
        .ok_or("The ID token signing key was not found.")?;
    let key = DecodingKey::from_jwk(key).map_err(|_| "The ID token signing key was invalid.")?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_issuer(&[ORIGIN]);
    validation.set_audience(&[client_id]);
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    validation.validate_nbf = true;
    let claims = decode::<Claims>(token, &key, &validation)
        .map_err(|_| "The ChatGPT ID token could not be verified.")?
        .claims;
    if claims.nonce != nonce || claims.sub.is_empty() {
        return Err("The ChatGPT ID token did not match the active sign-in.".into());
    }
    Ok(claims.sub)
}

struct TokenError {
    message: String,
    terminal: bool,
}

async fn token_request(
    client: &Client,
    fields: &[(&str, &str)],
) -> Result<TokenResponse, TokenError> {
    let temporary = |message: &str| TokenError {
        message: message.into(),
        terminal: false,
    };
    let response = client
        .post(TOKEN)
        .form(fields)
        .send()
        .await
        .map_err(|_| temporary("The OpenAI authorization service could not be reached."))?;
    let status = response.status();
    if !status.is_success() {
        let body: serde_json::Value = response.json().await.unwrap_or_default();
        let code = body
            .get("error")
            .and_then(|value| value.as_str().or_else(|| value.get("code")?.as_str()));
        let terminal = matches!(
            code,
            Some(
                "invalid_grant"
                    | "invalid_refresh_token"
                    | "token_expired"
                    | "refresh_token_expired"
                    | "refresh_token_invalidated"
                    | "refresh_token_reused"
            )
        );
        return Err(TokenError {
            message: format!(
                "The OpenAI authorization service returned HTTP {}.",
                status.as_u16()
            ),
            terminal,
        });
    }
    let tokens: TokenResponse = response
        .json()
        .await
        .map_err(|_| temporary("The OAuth reply could not be read."))?;
    if tokens.access_token.is_empty()
        || tokens.expires_in == 0
        || !tokens.token_type.eq_ignore_ascii_case("bearer")
    {
        return Err(temporary(
            "The OAuth reply did not contain a usable bearer credential.",
        ));
    }
    Ok(tokens)
}

async fn revoke(client: &Client, client_id: &str, refresh_token: &str) -> bool {
    let Ok(response) = client
        .get(DISCOVERY)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
    else {
        return false;
    };
    let Ok(discovery) = response.json::<Discovery>().await else {
        return false;
    };
    let Ok(url) = Url::parse(&discovery.revocation_endpoint) else {
        return false;
    };
    if url.origin().ascii_serialization() != ORIGIN {
        return false;
    }
    client
        .post(url)
        .form(&[
            ("token", refresh_token),
            ("token_type_hint", "refresh_token"),
            ("client_id", client_id),
        ])
        .send()
        .await
        .is_ok_and(|response| response.status() == StatusCode::OK)
}

fn save(path: &Path, record: &Record) -> Result<(), String> {
    let json =
        serde_json::to_vec(record).map_err(|_| "Could not encode the ChatGPT connection.")?;
    let protected = dpapi(&json, true)?;
    let parent = path.parent().ok_or("Missing app-data directory.")?;
    let mut pending = tempfile::NamedTempFile::new_in(parent)
        .map_err(|_| "Could not stage the protected ChatGPT connection.")?;
    pending
        .write_all(&protected)
        .and_then(|_| pending.as_file().sync_all())
        .map_err(|_| "Could not write the protected ChatGPT connection.")?;
    pending
        .persist(path)
        .map_err(|_| "Could not save the protected ChatGPT connection.")?;
    Ok(())
}

pub(crate) fn dpapi(data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(|_| "The protected connection is too large.")?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    // DPAPI owns the returned allocation, which must be released with LocalFree.
    unsafe {
        let success = if encrypt {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if success == 0 || output.pbData.is_null() {
            return Err("Windows could not access the protected ChatGPT connection.".into());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_fixture_credentials_and_reloads_host_id() {
        let sample = b"synthetic secret";
        let protected = dpapi(sample, true).unwrap();
        assert!(!protected.windows(sample.len()).any(|chunk| chunk == sample));
        assert_eq!(dpapi(&protected, false).unwrap(), sample);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.dpapi");
        let host = Auth::load(path.clone())
            .unwrap()
            .record
            .into_inner()
            .host_id;
        let reopened = Auth::load(path).unwrap().record.into_inner();
        assert_eq!(host, reopened.host_id);
        assert!(!status(&reopened).signed_in);
    }

    #[test]
    fn rejects_partial_scope_and_unexpected_registration_formats() {
        assert!(has_plan("openid chatgpt.tokens.use.direct resource.invoke"));
        assert!(!has_plan("openid chatgpt.tokens.use.direct.other"));
        assert!(valid_client_id("oaiapp_fixture"));
        assert!(!valid_client_id("dynamic_agent_client"));
        assert!(!valid_client_id("oaiapp_fixture&scope="));
    }

    #[tokio::test]
    async fn callback_rejects_mismatched_state_and_consumes_valid_state_once() {
        let (sender, result) = oneshot::channel();
        let state = Arc::new(CallbackState {
            expected_state: "synthetic-state".into(),
            returned: Mutex::new(Some(sender)),
        });
        let callback = |state: &str| Callback {
            state: state.into(),
            client_id: Some("oaiapp_fixture".into()),
            code: Some("synthetic-code".into()),
            error: None,
        };
        let (rejected, _, _) =
            receive_callback(State(state.clone()), Query(callback("wrong-state"))).await;
        assert_eq!(rejected, StatusCode::BAD_REQUEST);
        let (accepted, headers, _) =
            receive_callback(State(state.clone()), Query(callback("synthetic-state"))).await;
        assert_eq!(accepted, StatusCode::OK);
        assert_eq!(headers[0], (header::CACHE_CONTROL, "no-store"));
        assert_eq!(
            result.await.unwrap().code.as_deref(),
            Some("synthetic-code")
        );
        let (replayed, _, _) =
            receive_callback(State(state), Query(callback("synthetic-state"))).await;
        assert_eq!(replayed, StatusCode::GONE);
    }
}

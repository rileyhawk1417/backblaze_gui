use crate::error::{B2ApiError, B2Error};
use crate::types::auth::{AuthAccount, ListKeysRequest, ListKeysResponse, StorageApi};
use reqwest::header::AUTHORIZATION;
use reqwest::{Client, Response};
use std::time::Duration;
use tokio::sync::RwLock;

/// Realm host + API version. The realm is the ONLY host that sees the
/// authorize call (next-hop law: everything else → `storage_api.api_url`;
/// third-host law: downloads → `download_url`).
const BACK_BLAZE_API: &str = "https://api.backblazeb2.com/b2api";
pub(crate) const BACK_BLAZE_API_VERSION: &str = "v4";

/// One authenticated B2 session: credentials + the live authorize response.
///
/// The response sits behind a lock because the only mutable thing a session
/// ever does is refresh itself (401 `expired_auth_token` → re-auth → replay).
/// Read-lock snapshots are handed out as owned clones so callers never hold
/// the lock across an await on a network call.
pub struct B2Session {
    /// Shared HTTP client. `pub(crate)` because sibling call-family modules
    /// (files/, buckets/, large-file/) build their own third-host requests on
    /// it — credentials stay inside `session.rs`.
    pub(crate) client: Client,
    key_id: String,
    app_key: String,
    auth: RwLock<AuthAccount>,
    /// The authorize host. A B2 constant in production; a field only so the
    /// in-crate mock-server tests can point re-auth at 127.0.0.1 (see
    /// `error_flows.rs`).
    realm: String,
}

impl B2Session {
    /// Auth round-trip: GET realm + Basic auth, no body (v4 contract — the
    /// POST-empty form the SDK uses is also accepted; GET is our canonical).
    ///
    /// Port fix vs. harness: the prototype called `.json().await.unwrap()`
    /// with no status check — a wrong key (401 with an error body) would
    /// panic instead of returning `B2Error::B2`. Status is checked first now.
    pub async fn authorize(key_id: &str, app_key: &str) -> Result<Self, B2Error> {
        let client = Client::new();
        let auth = authorize_on(&client, BACK_BLAZE_API, key_id, app_key).await?;
        Ok(Self {
            client,
            key_id: key_id.to_string(),
            app_key: app_key.to_string(),
            auth: RwLock::new(auth),
            realm: BACK_BLAZE_API.to_string(),
        })
    }

    /// Builds a session from a caller-provided authorize response — the seam
    /// T028's fixture tests decode through, with no network involved.
    pub fn from_auth(key_id: &str, app_key: &str, auth: AuthAccount) -> Self {
        Self {
            client: Client::new(),
            key_id: key_id.to_string(),
            app_key: app_key.to_string(),
            auth: RwLock::new(auth),
            realm: BACK_BLAZE_API.to_string(),
        }
    }

    /// Test-only realm override: points re-auth (and only re-auth) at a local
    /// mock server. Hidden behind `cfg(test)` — the realm is a B2 constant in
    /// production, not a knob.
    #[cfg(test)]
    pub(crate) fn with_realm(mut self, realm: String) -> Self {
        self.realm = realm;
        self
    }

    /// Snapshot of the account id.
    pub async fn account_id(&self) -> String {
        self.auth.read().await.account_id.clone()
    }

    /// Snapshot of the storage-api block (hosts, part sizes, capabilities).
    /// Cheap clone; callers must not hold locks across network calls.
    pub async fn storage_api(&self) -> StorageApi {
        self.auth.read().await.api_info.storage_api.clone()
    }

    /// Snapshot of the current bearer token.
    pub async fn authorization_token(&self) -> String {
        self.auth.read().await.authorization_token.clone()
    }

    /// POST a JSON body to `{api_url}/b2api/v4/{call}` and decode the response.
    ///
    /// Auto re-auth (D1: mandatory, not optional): on 401 `expired_auth_token`
    /// the session re-authorizes with its stored keys and replays the
    /// *identical* request once. A second 401 of the same kind propagates —
    /// the session never loops. (429/503 + Retry-After is a separate policy,
    /// slice 3 — not silently bundled here.)
    ///
    /// Rate-limit policy (slice 3): 429/503 retries are bounded (3) and honor
    /// the server's `Retry-After` (seconds, clamped to `[1, 30]` so a GUI stays
    /// responsive); without the header the backoff is 1s, 2s, 4s. Auth 401s
    /// are NOT retried on a timer — they refresh the session, exactly once.
    pub(crate) async fn post_json<S, T>(&self, call: &str, body: &S) -> Result<T, B2Error>
    where
        S: serde::Serialize,
        T: serde::de::DeserializeOwned,
    {
        const MAX_RATE_RETRIES: u32 = 3;
        const MAX_BACKOFF_SECS: u64 = 30;
        let mut reauthed = false;
        let mut rate_retries = 0u32;
        loop {
            match send_json::<S, T>(self, call, body).await {
                Err(B2Error::B2 {
                    status: 401,
                    ref code,
                    ..
                }) if code == "expired_auth_token" && !reauthed => {
                    reauthed = true; // replay-once law: a second 401 propagates
                    self.reauthorize().await?;
                }
                Err(B2Error::B2 {
                    status: 429 | 503,
                    retry_after,
                    ..
                }) if rate_retries < MAX_RATE_RETRIES => {
                    rate_retries += 1;
                    let delay = match retry_after {
                        Some(secs) => secs.clamp(1, MAX_BACKOFF_SECS),
                        None => 1u64 << (rate_retries - 1), // 1, 2, 4
                    };
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                }
                other => return other,
            }
        }
    }

    /// Refresh the authorize response in place. Keys never change; only this
    /// field is ever written.
    async fn reauthorize(&self) -> Result<(), B2Error> {
        let fresh = authorize_on(&self.client, &self.realm, &self.key_id, &self.app_key).await?;
        *self.auth.write().await = fresh;
        Ok(())
    }

    /// `b2_list_keys` — the first caller wired through `post_json`, proving the
    /// next-hop plumbing (api_url + bearer token) beyond authorization itself.
    pub async fn list_keys(&self, max_key_count: Option<u32>) -> Result<ListKeysResponse, B2Error> {
        let body = ListKeysRequest {
            account_id: self.account_id().await,
            max_key_count,
        };
        self.post_json("b2_list_keys", &body).await
    }
}

/// The authorize request itself, usable both for `B2Session::authorize` and
/// for in-place refresh (same host, same auth style, same decode).
async fn authorize_on(
    client: &Client,
    realm: &str,
    key_id: &str,
    app_key: &str,
) -> Result<AuthAccount, B2Error> {
    let url = format!("{realm}/{BACK_BLAZE_API_VERSION}/b2_authorize_account");
    let res = client
        .get(url)
        // reqwest builds the `Basic <b64>` header itself — the harness did this
        // by hand with the `base64` crate; no dependency needed for this.
        .basic_auth(key_id, Some(app_key))
        .send()
        .await?;
    let res = b2_or_err(res).await?;
    let auth = res.json::<AuthAccount>().await?;
    Ok(auth)
}

/// Response custody law: `.text()` consumes the response, so on the error
/// path the body is drained BEFORE anything else; on success the untouched
/// response is handed back to the caller for `.json()`.
pub(crate) async fn b2_or_err(res: Response) -> Result<Response, B2Error> {
    if res.status().is_success() {
        return Ok(res);
    }
    let status = res.status().as_u16();
    // Borrow the headers BEFORE `.text()` consumes the response (custody law).
    // Retry-After rides 429 (too_many_requests) and 503 (service_unavailable)
    // bodies as an integer-seconds header.
    let retry_after = res
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let body = res.text().await?;
    // Harness behavior kept: a non-JSON error body (HTML interstitials, empty
    // bodies behind proxies) still comes back as a B2 error with code
    // "unparsed" and the raw body as the message — the caller sees the
    // transport truth, not a decode error.
    let parsed: B2ApiError = serde_json::from_str(&body).unwrap_or(B2ApiError {
        status,
        code: "unparsed".into(),
        message: body,
    });
    Err(B2Error::B2 {
        status: parsed.status,
        code: parsed.code,
        message: parsed.message,
        retry_after,
    })
}

async fn send_json<S, T>(session: &B2Session, call: &str, body: &S) -> Result<T, B2Error>
where
    S: serde::Serialize,
    T: serde::de::DeserializeOwned,
{
    // One lock acquisition for both fields; short critical section, no await
    // on the network inside it.
    let (api_url, token) = {
        let auth = session.auth.read().await;
        (
            auth.api_info.storage_api.api_url.clone(),
            auth.authorization_token.clone(),
        )
    };
    let url = format!("{api_url}/b2api/{BACK_BLAZE_API_VERSION}/{call}");
    let res = session
        .client
        .post(&url)
        .header(AUTHORIZATION, token)
        .json(body)
        .send()
        .await?;
    let res = b2_or_err(res).await?;
    let decoded = res.json::<T>().await?;
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use crate::types::auth::{AuthAccount, ListKeysResponse};

    /// Shape test on a synthetic authorize response (real captures are locked
    /// in harness/fixtures; T028 wires those through `B2Session::from_auth`).
    #[tokio::test]
    async fn authorize_response_shape_decodes() {
        let json = r#"{
            "accountId": "acc123",
            "authorizationToken": "tok_abc",
            "applicationKeyExpirationTimestamp": null,
            "apiInfo": { "storageApi": {
                "apiUrl": "https://api003.backblazeb2.com",
                "downloadUrl": "https://f003.backblazeb2.com",
                "s3ApiUrl": "https://s3.api003.backblazeb2.com",
                "absoluteMinimumPartSize": 5000000,
                "recommendedPartSize": 100000000,
                "allowed": { "capabilities": ["listBuckets", "listFiles"], "buckets": [], "namePrefix": null }
            }}
        }"#;
        let auth: AuthAccount = serde_json::from_str(json).expect("authorize shape must decode");
        assert_eq!(auth.api_info.storage_api.recommended_part_size, 100_000_000);
        assert_eq!(auth.api_info.storage_api.allowed.capabilities.len(), 2);
        assert_eq!(auth.account_id, "acc123");
    }

    /// Restricted-key grant scope: current B2 wire shape is the single
    /// `bucketId`/`bucketName` pair (T013 result card) — `buckets` stays a
    /// tolerated legacy shape, and serde ignores only what it never modeled.
    #[tokio::test]
    async fn restricted_key_allowed_maps_bucket() {
        let json = r#"{
            "accountId": "acc123",
            "authorizationToken": "tok_abc",
            "applicationKeyExpirationTimestamp": null,
            "apiInfo": { "storageApi": {
                "apiUrl": "https://api003.backblazeb2.com",
                "downloadUrl": "https://f003.backblazeb2.com",
                "s3ApiUrl": "https://s3.api003.backblazeb2.com",
                "absoluteMinimumPartSize": 5000000,
                "recommendedPartSize": 100000000,
                "allowed": {
                    "capabilities": ["listFiles", "writeFiles", "listBuckets"],
                    "bucketId": "ae78481125250795aa29091a",
                    "bucketName": "backups-only",
                    "namePrefix": null
                }
            }}
        }"#;
        let auth: AuthAccount = serde_json::from_str(json).expect("restricted scope must decode");
        let allowed = &auth.api_info.storage_api.allowed;
        assert_eq!(
            allowed.bucket_id.as_deref(),
            Some("ae78481125250795aa29091a")
        );
        assert_eq!(allowed.bucket_name.as_deref(), Some("backups-only"));
        assert!(allowed.buckets.is_none()); // legacy field absent on modern wire
    }

    /// u64 law check: an expiring key's ms-epoch must decode (would fail with
    /// the harness's old `Option<u32>`).
    #[tokio::test]
    async fn expiring_key_timestamp_is_u64() {
        let json = r#"{
            "accountId": "acc123",
            "authorizationToken": "tok_abc",
            "applicationKeyExpirationTimestamp": 1790000000000,
            "apiInfo": { "storageApi": {
                "apiUrl": "https://api003.backblazeb2.com",
                "downloadUrl": "https://f003.backblazeb2.com",
                "s3ApiUrl": "https://s3.api003.backblazeb2.com",
                "absoluteMinimumPartSize": 5000000,
                "recommendedPartSize": 100000000,
                "allowed": { "capabilities": ["listBuckets"], "buckets": null, "namePrefix": null }
            }}
        }"#;
        let auth: AuthAccount = serde_json::from_str(json).expect("ms-epoch needs u64");
        assert_eq!(
            auth.application_key_expiration_timestamp,
            Some(1_790_000_000_000)
        );
    }

    /// list_keys shape: nullable bucketIds + ms-epoch expiration + no secret in
    /// list responses. Ports the simulator's `as_key` dict verbatim.
    #[test]
    fn list_keys_response_shape_decodes() {
        let json = r#"{
            "keys": [
                {
                    "accountId": "acc123",
                    "bucketIds": null,
                    "applicationKeyId": "4:acc123:key1",
                    "capabilities": ["listBuckets", "listFiles", "writeFiles"],
                    "expirationTimestamp": null,
                    "keyName": "master-key",
                    "namePrefix": null
                },
                {
                    "accountId": "acc123",
                    "bucketIds": ["bucket123"],
                    "applicationKeyId": "4:acc123:key2",
                    "capabilities": ["readFiles"],
                    "expirationTimestamp": 1790000000000,
                    "keyName": "laptop",
                    "namePrefix": "photos/"
                }
            ],
            "nextApplicationKeyId": null
        }"#;
        let res: ListKeysResponse =
            serde_json::from_str(json).expect("list_keys shape must decode");
        assert_eq!(res.keys.len(), 2);
        assert!(res.keys[0].bucket_ids.is_none());
        assert!(res.keys[0].application_key.is_none());
        assert_eq!(res.keys[1].expiration_timestamp, Some(1_790_000_000_000));
        assert_eq!(res.next_application_key_id, None);
    }
}

use crate::types::auth_acc::{self, AuthAccount};
use crate::types::errors::{B2ApiError, HarnessError};
use crate::utils::constants::{BACK_BLAZE_API, BACK_BLAZE_API_VERSION};
use crate::utils::helpers::client_helper;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::Client;
use reqwest::header::AUTHORIZATION;
use std::env;
use std::error::Error;

pub struct B2Session {
    client: Client,
    auth: AuthAccount,
}

impl B2Session {
    pub async fn authorize(key_id: &str, app_key: &str) -> Result<Self, Box<dyn Error>> {
        let url = format!(
            "{}/{}/b2_authorize_account",
            BACK_BLAZE_API, BACK_BLAZE_API_VERSION
        );
        let client = client_helper();
        let auth_format = format!("{}:{}", key_id, app_key);
        let encoded_key = STANDARD.encode(auth_format);
        let auth_header = format!("Basic {}", encoded_key);
        let res = client
            .get(url)
            .header(AUTHORIZATION, auth_header)
            .send()
            .await?;
        let auth: AuthAccount = res.json().await.unwrap();
        Ok(Self {
            client: Client::new(),
            auth,
        })
    }

    pub fn new(auth: AuthAccount) -> Self {
        Self {
            client: Client::new(),
            auth,
        }
    }

    pub(super) async fn b2_or_err(
        &self,
        res: reqwest::Response,
    ) -> Result<reqwest::Response, HarnessError> {
        let status = res.status();
        if status.is_success() {
            Ok(res)
        } else {
            let body = res.text().await?;
            let parsed: B2ApiError = serde_json::from_str(&body).unwrap_or(B2ApiError {
                status: status.as_u16(),
                code: "unparsed".into(),
                message: body,
            });
            Err(HarnessError::B2 {
                status: parsed.status,
                code: parsed.code,
                message: parsed.message,
            })
        }
    }
}

mod auth;
mod buckets;
mod files;

use crate::types::auth_acc::{self, AuthAccount};
use crate::utils::constants::BACK_BLAZE_API;
use crate::utils::helpers::client_helper;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::Client;
use reqwest::header::AUTHORIZATION;
use std::env;

pub async fn auth_account() -> Result<AuthAccount, Box<dyn std::error::Error>> {
    //TODO: Check if the token has already been issued if so use the cached entry, if not well ask for a new one
    let b2_key_id = env::var("B2_KEY_ID")?;
    let b2_app_key = env::var("B2_APP_KEY")?;
    let url = format!("{}/b2_authorize_account", BACK_BLAZE_API);
    let client = client_helper();
    let auth_format = format!("{}:{}", b2_key_id, b2_app_key);
    let encoded_key = STANDARD.encode(auth_format);
    let auth_header = format!("Basic {}", encoded_key);
    let res = client
        .get(url)
        .header(AUTHORIZATION, auth_header)
        .send()
        .await?;
    let response_json: auth_acc::AuthAccount = res.error_for_status()?.json().await?;
    //TODO: Wire in fail handlers
    Ok(response_json)
}

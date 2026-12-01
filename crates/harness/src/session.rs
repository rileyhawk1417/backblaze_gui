use std::error::Error;

use reqwest::Client;

use crate::{methods::auth::auth_account::auth_account, types::auth_acc::AuthAccount};

pub struct B2Session {
    client: Client,
    auth: AuthAccount,
}

impl B2Session {
    pub async fn authorize(key_id: &str, app_key: &str) -> Result<Self, Box<dyn Error>> {
        let auth = auth_account().await?;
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
}

mod auth;
mod buckets;
mod files;

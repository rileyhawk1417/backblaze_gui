use reqwest::Client;

pub fn client_helper() -> Client {
    let client = Client::new();
    return client;
}

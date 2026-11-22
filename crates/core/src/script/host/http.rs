//! `http_get`.

use {
    crate::script::ScriptResult,
    rhai::{Engine, Map},
    std::{future::Future, time::Duration},
};

/// Some sites reject requests that do not look like they come from a browser.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36";
const TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn register(engine: &mut Engine) {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .build()
        .expect("failed to build the HTTP client");
    let with_headers = client.clone();
    engine
        .register_fn("http_get", move |url: &str| get(&client, url, Map::new()))
        .register_fn("http_get", move |url: &str, headers: Map| {
            get(&with_headers, url, headers)
        });
}

/// Body of the response, failing on error statuses.
fn get(client: &reqwest::Client, url: &str, headers: Map) -> ScriptResult<String> {
    let mut request = client.get(url);
    for (name, value) in headers {
        let value = if value.is_string() {
            value.into_string().unwrap()
        } else {
            value.to_string()
        };
        request = request.header(name.as_str(), value);
    }
    block_on(async { request.send().await?.error_for_status()?.text().await })
        .map_err(|error| format!("GET {url}: {:#}", anyhow::Error::from(error)).into())
}

/// Scripts run on blocking threads (see the runner), where they may wait on
/// the runtime's futures.
fn block_on<F: Future>(future: F) -> F::Output {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => handle.block_on(future),
        Err(_) => tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("failed to start a tokio runtime")
            .block_on(future),
    }
}

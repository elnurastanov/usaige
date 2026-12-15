//! Runs the core's request recipes. No cookies, no cache, no redirects: every request carries exactly the headers
//! the core built, and a key never follows a redirect to another host. https only.

use std::sync::OnceLock;
use std::time::Duration;

use usaige_core::HttpRequest;

pub struct Response {
    /// 0 when the request never got an answer (offline, timeout, TLS failure).
    pub status: u16,
    pub body: String,
}

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        let os = if cfg!(windows) { "Windows" } else { "Linux" };
        reqwest::Client::builder()
            .user_agent(format!("Usaige/{} ({os})", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(40))
            .build()
            .expect("HTTP client")
    })
}

pub async fn send(request: HttpRequest) -> Response {
    let failed = Response {
        status: 0,
        body: String::new(),
    };
    let Ok(url) = reqwest::Url::parse(&request.url) else {
        return failed;
    };
    if url.scheme() != "https" {
        return failed;
    }
    let Ok(method) = reqwest::Method::from_bytes(request.method.as_bytes()) else {
        return failed;
    };
    let mut builder = client().request(method, url);
    for header in &request.headers {
        builder = builder.header(&header.name, &header.value);
    }
    if let Some(body) = request.body {
        builder = builder.body(body);
    }
    match builder.send().await {
        Ok(response) => {
            let status = response.status().as_u16();
            let body = response.text().await.unwrap_or_default();
            Response { status, body }
        }
        Err(_) => failed,
    }
}

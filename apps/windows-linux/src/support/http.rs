//! Runs the core's request recipes. No cookies, no cache, no redirects: every request carries exactly the headers
//! the core built, and a key never follows a redirect to another host. https only.
//!
//! `download` is for the files of a release: it carries no key, so there it does follow redirects (GitHub sends every
//! download on to its file host).

use std::io::Write;
use std::sync::OnceLock;
use std::time::Duration;

use usaige_core::HttpRequest;

pub struct Response {
    /// 0 when the request never got an answer (offline, timeout, TLS failure).
    pub status: u16,
    pub body: String,
}

fn builder() -> reqwest::ClientBuilder {
    let os = if cfg!(windows) { "Windows" } else { "Linux" };
    reqwest::Client::builder().user_agent(format!("Usaige/{} ({os})", env!("CARGO_PKG_VERSION")))
}

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        builder()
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    /// The release has no such file.
    Missing,
    Failed(String),
}

/// Downloads `url` into `to`. `progress` gets the bytes so far and the size, when the server says it.
pub async fn download(
    url: &str,
    max_bytes: u64,
    to: &mut impl Write,
    mut progress: impl FnMut(u64, Option<u64>),
) -> Result<(), DownloadError> {
    let failed = |e: &dyn std::fmt::Display| DownloadError::Failed(e.to_string());
    let client = builder()
        .redirect(reqwest::redirect::Policy::limited(5))
        .referer(false)
        // Debug builds may try updates from a local server (`updater::test_release`).
        .https_only(!cfg!(debug_assertions))
        .connect_timeout(Duration::from_secs(20))
        // Between two pieces: a slow download may take as long as it needs, a dead one is given up.
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| failed(&e))?;
    let mut response = client.get(url).send().await.map_err(|e| failed(&e))?;
    match response.status().as_u16() {
        200 => {}
        404 => return Err(DownloadError::Missing),
        status => return Err(DownloadError::Failed(format!("HTTP {status}"))),
    }
    let total = response.content_length();
    if total.is_some_and(|t| t > max_bytes) {
        return Err(DownloadError::Failed("the file is too large".into()));
    }
    let mut done = 0;
    progress(done, total);
    while let Some(piece) = response.chunk().await.map_err(|e| failed(&e))? {
        done += piece.len() as u64;
        if done > max_bytes {
            return Err(DownloadError::Failed("the file is too large".into()));
        }
        to.write_all(&piece).map_err(|e| failed(&e))?;
        progress(done, total);
    }
    to.flush().map_err(|e| failed(&e))
}

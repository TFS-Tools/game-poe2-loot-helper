//! Web requests. Everything that goes online uses this trait, so tests run without a network.
use std::{io::Read, time::Duration};

pub const USER_AGENT: &str = concat!("poe2-loot-helper/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug, Default)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// JSON body: the request becomes a POST.
    pub json: Option<String>,
    /// Longest answer that is accepted, in bytes (0 = 20 MB).
    pub max_bytes: u64,
}

impl Request {
    pub fn get(url: impl Into<String>) -> Self {
        Request { url: url.into(), ..Default::default() }
    }
    pub fn post(url: impl Into<String>, json: String) -> Self {
        Request { url: url.into(), json: Some(json), ..Default::default() }
    }
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct Response {
    pub status: u16,
    /// Names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Address after redirects.
    pub url: String,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json(&self) -> Result<serde_json::Value, String> {
        serde_json::from_slice(&self.body).map_err(|e| format!("unreadable answer: {e}"))
    }
}

pub trait Http: Send + Sync {
    /// Err only if there was no answer at all; HTTP errors are answers with their status.
    fn send(&self, req: &Request) -> Result<Response, String>;

    /// A file of known size. `progress` gets the number of bytes that are here.
    fn download(&self, url: &str, size: u64, progress: &dyn Fn(u64)) -> Result<Vec<u8>, String> {
        let r = self.send(&Request { max_bytes: size, ..Request::get(url) })?;
        progress(r.body.len() as u64);
        if r.ok() { Ok(r.body) } else { Err(format!("The server answered with error {}.", r.status)) }
    }
}

/// A closure works as a fake server in tests.
impl<F: Fn(&Request) -> Result<Response, String> + Send + Sync> Http for F {
    fn send(&self, req: &Request) -> Result<Response, String> {
        self(req)
    }
}

/// The real network, with the certificates and encryption of Windows.
pub struct Web(ureq::Agent);

impl Default for Web {
    fn default() -> Self {
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        Web(ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(30)))
            .user_agent(USER_AGENT)
            .build()
            .into())
    }
}

impl Http for Web {
    fn download(&self, url: &str, size: u64, progress: &dyn Fn(u64)) -> Result<Vec<u8>, String> {
        let request = self.0.get(url).config().timeout_global(Some(Duration::from_secs(900))).build();
        let mut res = request.call().map_err(|e| format!("The download failed: {e}"))?;
        if !res.status().is_success() {
            return Err(format!("The server answered with error {}.", res.status().as_u16()));
        }
        let mut reader = res.body_mut().as_reader().take(size + 1);
        let (mut data, mut part) = (Vec::with_capacity(size as usize), vec![0; 1 << 16]);
        loop {
            match reader.read(&mut part).map_err(|e| format!("The download failed: {e}"))? {
                0 => return Ok(data),
                n => data.extend(&part[..n]),
            }
            progress(data.len() as u64);
        }
    }

    fn send(&self, req: &Request) -> Result<Response, String> {
        use ureq::ResponseExt;
        let err = |e: ureq::Error| e.to_string();
        let mut res = match &req.json {
            Some(body) => {
                let mut r = self.0.post(&req.url).header("Content-Type", "application/json");
                for (k, v) in &req.headers {
                    r = r.header(k, v);
                }
                r.send(body.as_str()).map_err(err)?
            }
            None => {
                let mut r = self.0.get(&req.url);
                for (k, v) in &req.headers {
                    r = r.header(k, v);
                }
                r.call().map_err(err)?
            }
        };
        let limit = if req.max_bytes == 0 { 20_000_000 } else { req.max_bytes };
        let mut body = Vec::new();
        res.body_mut().as_reader().take(limit + 1).read_to_end(&mut body).map_err(|e| e.to_string())?;
        if body.len() as u64 > limit {
            return Err("the answer is too large".into());
        }
        Ok(Response {
            status: res.status().as_u16(),
            headers: res.headers().iter().map(|(k, v)| (k.as_str().to_lowercase(), String::from_utf8_lossy(v.as_bytes()).into_owned())).collect(),
            url: res.get_uri().to_string(),
            body,
        })
    }
}

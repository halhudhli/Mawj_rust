//! One client for the whole app, so connections are shared and pictures travel together.

use std::time::Duration;

#[derive(Clone)]
pub struct Net {
    client: reqwest::Client,
    /// For what takes as long as a film: only silence ends it.
    long: reqwest::Client,
}

/// What an address answered, and where it led.
pub struct Peek {
    pub status: u16,
    pub address: String,
    pub body: Vec<u8>,
}

/// What goes with a call.
pub enum Body<'a> {
    None,
    Json(&'a serde_json::Value),
    Form(&'a [(&'a str, &'a str)]),
    /// Written elsewhere, with its kind.
    Raw(&'a str, Vec<u8>),
}

/// Fields as a page would send them.
pub fn form(fields: &[(&str, &str)]) -> String {
    let safe = |s: &str| crate::addon::encode(s).replace(':', "%3A");
    fields.iter().map(|(k, v)| format!("{}={}", safe(k), safe(v))).collect::<Vec<_>>().join("&")
}

const WIKIMEDIA: &[&str] = &["wikidata.org", "wikipedia.org", "wikimedia.org"];

impl Net {
    pub fn new() -> Result<Net, String> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("Mawj/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(30))
            .pool_idle_timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        let long = reqwest::Client::builder()
            .user_agent("Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0 Mobile Safari/537.36")
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(60))
            .no_gzip()
            .no_brotli()
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Net { client, long })
    }

    pub fn long(&self) -> &reqwest::Client {
        &self.long
    }

    /// Fetches a body no larger than `max`. One more try follows a dropped connection or a busy
    /// server; an answer such as "not found" is final.
    pub async fn get(&self, url: &str, max: usize) -> Result<Vec<u8>, String> {
        let mut last = String::new();
        for attempt in 0..2 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(600)).await;
            }
            match self.once(url, max).await {
                Ok(b) => return Ok(b),
                Err((message, again)) => {
                    last = message;
                    if !again {
                        break;
                    }
                }
            }
        }
        Err(last)
    }

    async fn once(&self, url: &str, max: usize) -> Result<Vec<u8>, (String, bool)> {
        let mut ask = self.client.get(url);
        // Wikimedia wants to know which app is asking and where it is described.
        if WIKIMEDIA.iter().any(|w| url.split('/').nth(2).is_some_and(|host| host.ends_with(w))) {
            ask = ask.header("user-agent", concat!("Mawj/", env!("CARGO_PKG_VERSION"), " (https://github.com/halhudhli/Mawj_rust) reqwest"));
        }
        let mut r = ask.send().await.map_err(|e| (e.without_url().to_string(), true))?;
        let status = r.status();
        if !status.is_success() {
            return Err((format!("HTTP {}", status.as_u16()), status.is_server_error() || status.as_u16() == 429));
        }
        let mut out = Vec::with_capacity(r.content_length().unwrap_or(0).min(max as u64) as usize);
        while let Some(part) = r.chunk().await.map_err(|e| (e.without_url().to_string(), true))? {
            if out.len() + part.len() > max {
                return Err(("answer too large".into(), false));
            }
            out.extend_from_slice(&part);
        }
        Ok(out)
    }

    /// A picture is worth a short wait only: another address, or a card without one, is better.
    pub async fn picture(&self, url: &str) -> Result<Vec<u8>, (String, bool)> {
        match tokio::time::timeout(Duration::from_secs(9), self.once(url, 15 << 20)).await {
            Ok(r) => r.map_err(|e| (e.0, false)),
            Err(_) => Err(("too slow".into(), true)),
        }
    }

    pub async fn text(&self, url: &str) -> Result<String, String> {
        String::from_utf8(self.get(url, 12 << 20).await?).map_err(|e| e.to_string())
    }

    /// Looks at an address with its own headers, reading no more than `max`: a channel never ends by
    /// itself. The error says whether the other side was reached at all.
    pub async fn peek(&self, url: &str, headers: &[(String, String)], max: usize, patience: Duration) -> Result<Peek, (String, bool)> {
        let look = async {
            let mut r = self.client.get(url).timeout(patience);
            for (k, v) in headers {
                r = r.header(k, v);
            }
            let mut a = r.send().await.map_err(|e| {
                let reached = !(e.is_connect() || e.is_timeout() || e.is_builder());
                (e.without_url().to_string(), reached)
            })?;
            let (status, address) = (a.status().as_u16(), a.url().to_string());
            let mut body = Vec::new();
            while body.len() < max {
                match a.chunk().await {
                    Ok(Some(part)) => body.extend_from_slice(&part),
                    Ok(None) => break,
                    Err(e) => return Err((e.without_url().to_string(), true)),
                }
            }
            Ok(Peek { status, address, body })
        };
        tokio::time::timeout(patience, look).await.unwrap_or(Err(("too slow".into(), true)))
    }

    /// Any other call: how, where to, with what, and what is sent. The answer is given whole, whatever
    /// its number; the error says whether the request certainly never arrived.
    pub async fn send(&self, how: &str, url: &str, headers: &[(&str, &str)], body: Body<'_>) -> Result<(u16, Vec<u8>), (String, bool)> {
        let how = reqwest::Method::from_bytes(how.as_bytes()).map_err(|e| (e.to_string(), true))?;
        let mut r = self.client.request(how, url);
        for (k, v) in headers {
            r = r.header(*k, *v);
        }
        r = match body {
            Body::None => r,
            Body::Json(v) => r.header("content-type", "application/json").body(v.to_string()),
            Body::Form(f) => r.header("content-type", "application/x-www-form-urlencoded").body(form(f)),
            Body::Raw(kind, b) => r.header("content-type", kind).body(b),
        };
        let mut a = r.send().await.map_err(|e| (e.is_connect(), e.without_url().to_string())).map_err(|(never, e)| (e, never))?;
        let status = a.status().as_u16();
        let mut out = Vec::new();
        while let Some(part) = a.chunk().await.map_err(|e| (e.without_url().to_string(), false))? {
            if out.len() + part.len() > 24 << 20 {
                return Err(("answer too large".into(), false));
            }
            out.extend_from_slice(&part);
        }
        Ok((status, out))
    }

    /// The same, for those who answer in JSON.
    pub async fn talk(&self, how: &str, url: &str, headers: &[(&str, &str)], body: Body<'_>) -> Result<(u16, serde_json::Value), String> {
        let (status, bytes) = self.send(how, url, headers, body).await.map_err(|e| e.0)?;
        Ok((status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)))
    }

    /// A call to the account service: a JSON body makes it a POST. The error says whether the
    /// request certainly never reached the other side.
    pub async fn exchange(&self, url: &str, headers: &[(&str, String)], body: Option<&serde_json::Value>) -> Result<(u16, Vec<u8>), (String, bool)> {
        let mut r = match body {
            Some(b) => self.client.post(url).header("content-type", "application/json").body(b.to_string()),
            None => self.client.get(url),
        };
        for (k, v) in headers {
            r = r.header(*k, v);
        }
        let answer = r.send().await.map_err(|e| {
            let never = e.is_connect();
            (e.without_url().to_string(), never)
        })?;
        let status = answer.status().as_u16();
        let bytes = answer.bytes().await.map_err(|e| (e.without_url().to_string(), false))?;
        Ok((status, bytes.to_vec()))
    }
}

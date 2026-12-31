//! Optional: asks an embedding server for vectors, so callers do not have to.
//! Speaks the OpenAI format, which Ollama and most other servers also accept.
use crate::error::{invalid, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

const BATCH: usize = 64;

/// Where to get vectors. Texts and questions are sent to this address.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Embedder {
    /// Address up to but not including `/embeddings`, e.g. `http://localhost:11434/v1`.
    pub url: String,
    pub model: String,
    /// Sent as a bearer token. Never stored in the database.
    #[serde(default)]
    pub key: Option<String>,
}
impl fmt::Debug for Embedder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key = self.key.as_ref().map(|_| "hidden");
        f.debug_struct("Embedder").field("url", &self.url).field("model", &self.model).field("key", &key).finish()
    }
}

pub(crate) struct Client {
    agent: ureq::Agent,
    to: Embedder,
}

#[derive(Deserialize)]
struct Answer {
    data: Vec<Item>,
}
#[derive(Deserialize)]
struct Item {
    index: usize,
    embedding: Vec<f32>,
}

impl Client {
    pub fn new(mut to: Embedder) -> Result<Client> {
        if !(to.url.starts_with("http://") || to.url.starts_with("https://")) || to.model.is_empty() {
            return Err(invalid("embedder needs an http(s) url and a model"));
        }
        to.url = format!("{}/embeddings", to.url.trim_end_matches('/'));
        // Marked deprecated only because it lacks post-quantum key exchange.
        #[allow(deprecated)]
        let ring = Arc::new(rustls::crypto::ring::default_provider());
        let tls = ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(ring).build();
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(120))) // a local model may have to load first
            .http_status_as_error(false)
            .tls_config(tls)
            .build();
        Ok(Client { agent: config.into(), to })
    }

    /// One vector per text, in the same order.
    pub fn embed(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        let mut out = Vec::with_capacity(texts.len());
        for part in texts.chunks(BATCH) {
            out.extend(self.request(part)?);
        }
        Ok(out)
    }

    fn request(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        let fail = |e: ureq::Error| Error::Embedding(e.to_string());
        let mut req = self.agent.post(&self.to.url).header("content-type", "application/json");
        if let Some(k) = &self.to.key {
            req = req.header("authorization", format!("Bearer {k}"));
        }
        let mut res = req.send(json!({"model": self.to.model, "input": texts}).to_string()).map_err(fail)?;
        let status = res.status();
        let body = res.body_mut().with_config().limit(64 << 20).read_to_vec().map_err(fail)?;
        if !status.is_success() {
            // Only the server's own message: a body could repeat the text it was sent.
            let v: Value = serde_json::from_slice(&body).unwrap_or_default();
            let why = v["error"]["message"].as_str().or(v["error"].as_str()).unwrap_or("no details");
            return Err(Error::Embedding(format!("server answered {status}: {why}")));
        }
        let answer: Answer =
            serde_json::from_slice(&body).map_err(|_| Error::Embedding("answer is not in the OpenAI format".into()))?;
        let mut out = vec![vec![]; texts.len()];
        for i in answer.data {
            *out.get_mut(i.index).ok_or_else(|| Error::Embedding("answer has too many vectors".into()))? = i.embedding;
        }
        if out.iter().any(|v| v.is_empty()) {
            return Err(Error::Embedding("answer has too few vectors".into()));
        }
        Ok(out)
    }
}

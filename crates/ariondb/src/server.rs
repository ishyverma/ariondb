//! Optional help from AI models on a server the caller chooses: vectors for search by
//! meaning, and a language model for extraction and reranking. Speaks the OpenAI
//! format, which Ollama and most other servers also accept.
use crate::error::{invalid, Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

const BATCH: usize = 64;

/// A model on a server. What it works on is sent to this address.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelServer {
    /// Address without `/embeddings` or `/chat/completions`, e.g. `http://localhost:11434/v1`.
    pub url: String,
    pub model: String,
    /// Sent as a bearer token. Never stored in the database.
    #[serde(default)]
    pub key: Option<String>,
    /// For language models that think before they answer: `none`, `low`, ... Sent only if
    /// given, because other models refuse it. `none` makes small local models much faster.
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}
impl fmt::Debug for ModelServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key = self.key.as_ref().map(|_| "hidden");
        f.debug_struct("ModelServer").field("url", &self.url).field("model", &self.model).field("key", &key).finish()
    }
}

pub(crate) struct Client {
    agent: ureq::Agent,
    to: ModelServer,
}

fn bad(m: &str) -> Error {
    Error::Model(m.into())
}

impl Client {
    pub fn new(to: ModelServer) -> Result<Client> {
        if !(to.url.starts_with("http://") || to.url.starts_with("https://")) || to.model.is_empty() {
            return Err(invalid("a model server needs an http(s) url and a model"));
        }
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
        #[derive(Deserialize)]
        struct Answer {
            data: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            index: usize,
            embedding: Vec<f32>,
        }
        let mut all = Vec::with_capacity(texts.len());
        for part in texts.chunks(BATCH) {
            let answer: Answer = self.post("embeddings", json!({"model": self.to.model, "input": part}))?;
            let mut out = vec![vec![]; part.len()];
            for i in answer.data {
                *out.get_mut(i.index).ok_or_else(|| bad("answer has too many vectors"))? = i.embedding;
            }
            if out.iter().any(|v| v.is_empty()) {
                return Err(bad("answer has too few vectors"));
            }
            all.extend(out);
        }
        Ok(all)
    }

    /// Asks a language model for one JSON object.
    pub fn ask<T: for<'a> Deserialize<'a>>(&self, instructions: &str, input: &str) -> Result<T> {
        let messages = json!([{"role": "system", "content": instructions}, {"role": "user", "content": input}]);
        let mut body = json!({"model": self.to.model, "messages": messages, "response_format": {"type": "json_object"}});
        if let Some(e) = &self.to.reasoning_effort {
            body["reasoning_effort"] = json!(e);
        }
        let answer: Value = self.post("chat/completions", body)?;
        let text = answer["choices"][0]["message"]["content"].as_str().ok_or_else(|| bad("answer has no text"))?;
        // Some models wrap the object in a code block.
        let object = text.find('{').zip(text.rfind('}')).and_then(|(a, b)| text.get(a..=b));
        object.and_then(|o| serde_json::from_str(o).ok()).ok_or_else(|| bad("the model did not answer with the JSON it was asked for"))
    }

    fn post<T: for<'a> Deserialize<'a>>(&self, path: &str, body: Value) -> Result<T> {
        let fail = |e: ureq::Error| Error::Model(e.to_string());
        let url = format!("{}/{path}", self.to.url.trim_end_matches('/'));
        let mut req = self.agent.post(url).header("content-type", "application/json");
        if let Some(k) = &self.to.key {
            req = req.header("authorization", format!("Bearer {k}"));
        }
        let mut res = req.send(body.to_string()).map_err(fail)?;
        let status = res.status();
        let body = res.body_mut().with_config().limit(64 << 20).read_to_vec().map_err(fail)?;
        if !status.is_success() {
            // Only the server's own message: a body could repeat the text it was sent.
            let v: Value = serde_json::from_slice(&body).unwrap_or_default();
            let why = v["error"]["message"].as_str().or(v["error"].as_str()).unwrap_or("no details");
            return Err(Error::Model(format!("server answered {status}: {why}")));
        }
        serde_json::from_slice(&body).map_err(|_| bad("answer is not in the OpenAI format"))
    }
}

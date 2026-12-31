//! Every call runs on Node's worker pool, so the event loop never waits for the disk.
//! Results are envelopes; index.js turns errors into ArionError.
use ariondb::api::{envelope, Handle};
use ariondb::Error;
use napi::bindgen_prelude::AsyncTask;
use napi::{Env, Result, Task};
use napi_derive::napi;
use serde_json::Value;
use std::sync::{Arc, OnceLock};

type Shared = Arc<OnceLock<Handle>>;
enum Work {
    Open(String, String, Value),
    Call(String, Value),
    Close,
}
pub struct Job {
    db: Shared,
    work: Option<Work>,
}
impl Task for Job {
    type Output = Value;
    type JsValue = Value;
    fn compute(&mut self) -> Result<Value> {
        let open = |h: Option<&Handle>, f: &dyn Fn(&Handle) -> ariondb::Result<Value>| h.ok_or(Error::Closed).and_then(f);
        Ok(envelope(match self.work.take() {
            Some(Work::Open(path, pass, options)) => Handle::open(&path, &pass, options).and_then(|h| {
                self.db.set(h).map(|_| Value::Null).map_err(|_| Error::Invalid("already open".into()))
            }),
            Some(Work::Call(op, args)) => open(self.db.get(), &|h| h.call(&op, args.clone())),
            Some(Work::Close) => open(self.db.get(), &|h| h.close().map(|_| Value::Null)),
            None => Err(Error::Closed),
        }))
    }
    fn resolve(&mut self, _: Env, out: Value) -> Result<Value> {
        Ok(out)
    }
}

#[napi]
#[derive(Default)]
pub struct Native(Shared);

#[napi]
impl Native {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }
    fn job(&self, work: Work) -> AsyncTask<Job> {
        AsyncTask::new(Job { db: self.0.clone(), work: Some(work) })
    }
    #[napi]
    pub fn open(&self, path: String, passphrase: String, options: Value) -> AsyncTask<Job> {
        self.job(Work::Open(path, passphrase, options))
    }
    #[napi]
    pub fn call(&self, op: String, args: Value) -> AsyncTask<Job> {
        self.job(Work::Call(op, args))
    }
    #[napi]
    pub fn close(&self) -> AsyncTask<Job> {
        self.job(Work::Close)
    }
}

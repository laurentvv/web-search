use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Provider {
    calls: u64,
    errors: u64,
    skipped: u64,
    until: Option<Instant>,
}
#[derive(Default)]
pub struct Metrics {
    providers: Mutex<BTreeMap<&'static str, Provider>>,
    cache: Mutex<BTreeMap<&'static str, (u64, u64)>>,
}
impl Metrics {
    pub fn begin(&self, name: &'static str) -> bool {
        let mut map = self.providers.lock().unwrap_or_else(|e| e.into_inner());
        let p = map.entry(name).or_default();
        if p.until.is_some_and(|until| until > Instant::now()) {
            p.skipped += 1;
            return false;
        }
        p.calls += 1;
        true
    }
    pub fn fail(&self, name: &'static str, duration: Duration) {
        let mut map = self.providers.lock().unwrap_or_else(|e| e.into_inner());
        let p = map.entry(name).or_default();
        p.errors += 1;
        p.until = Some(Instant::now() + duration);
    }
    pub fn cache(&self, kind: &'static str, hit: bool) {
        let mut map = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let c = map.entry(kind).or_default();
        c.0 += 1;
        c.1 += u64::from(hit);
    }
    pub fn report(&self, names: Vec<&'static str>) -> Value {
        let mut providers = json!({});
        let mut map = self.providers.lock().unwrap_or_else(|e| e.into_inner());
        for name in names {
            let p = map.entry(name).or_default();
            let wait = p
                .until
                .map(|t| {
                    t.saturating_duration_since(Instant::now())
                        .as_secs_f64()
                        .ceil() as u64
                })
                .unwrap_or_default();
            providers[name] = json!({"calls":p.calls,"errors":p.errors,"skipped":p.skipped,"cooldown_seconds":wait});
        }
        let cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let mut counts = json!({});
        for kind in ["search", "read"] {
            let (requests, hits) = cache.get(kind).copied().unwrap_or_default();
            counts[kind] = json!({"requests":requests,"hits":hits,"hit_rate":hits as f64/requests.max(1) as f64});
        }
        json!({"cache":counts,"providers":providers})
    }
}

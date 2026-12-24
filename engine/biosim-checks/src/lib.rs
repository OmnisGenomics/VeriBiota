pub mod spatial;
mod expression;
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive};
use anyhow::{anyhow, Context, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::Verifier;
use once_cell::sync::OnceCell;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::CStr;
use std::io::BufRead;
use std::os::raw::{c_char, c_int};
use std::sync::Mutex;

#[repr(C)]
pub struct Snapshot<'a> {
    pub t: f64,
    pub counts: Option<&'a [i64]>,
    pub conc: Option<&'a [f64]>,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Outcome {
    pub indeterminate: bool,
    pub t: f64,
    pub any_neg: bool,
    pub violated: bool,
    pub max_abs_drift: f64,
    pub max_rel_drift: f64,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Serialize)]
pub struct EvaluationSummary {
    pub indeterminate: bool,
    pub any_neg: bool,
    pub violated: bool,
    pub max_abs_drift: f64,
    pub max_rel_drift: f64,
}

#[derive(Clone, Copy)]
pub enum SigMode {
    Unsigned,
    SignedSoft,
    SignedEnforced,
}

impl SigMode {
    fn requires_signature(&self) -> bool {
        matches!(self, SigMode::SignedSoft | SigMode::SignedEnforced)
    }
    fn from_int(value: c_int) -> Result<Self> {
        match value {
            0 => Ok(SigMode::Unsigned),
            1 => Ok(SigMode::SignedSoft),
            2 => Ok(SigMode::SignedEnforced),
            other => Err(anyhow!("unknown signature mode {}", other)),
        }
    }
}

pub trait RuntimeChecks {
    fn preload_jwks(&mut self, _jwks_json: &str) -> Result<()> {
        Ok(())
    }
    fn load_checks(&mut self, checks_json: &str, _mode: SigMode) -> Result<()>;
    fn evaluate(&self, snap: &Snapshot) -> Outcome;
}

#[derive(Deserialize, Clone, Default, Serialize)]
struct Tolerance {
    mode: String,
    value: f64,
}

#[derive(Deserialize, Clone, Serialize)]
#[serde(tag = "type")]
enum CheckSpec {
    #[serde(rename = "expression")]
    Expression(ExpressionSpec),
    #[serde(rename = "positivity_counts")]
    PosCounts { species: Vec<String> },
    #[serde(rename = "positivity_conc")]
    PosConc {
        species: Vec<String>,
        #[serde(default)]
        tolerance: Option<f64>,
    },
    #[serde(rename = "lin_invariant")]
    LinInv {
        name: String,
        #[serde(rename = "proofId")]
        proof_id: String,
        weights: serde_json::Value, // object: species->int
        tolerance: Tolerance,
        #[serde(default)]
        strict: bool,
        #[serde(default = "zero_baseline")]
        baseline: f64,
    },
}

#[derive(Deserialize, Clone, Serialize)]
#[serde(deny_unknown_fields)]
struct ExpressionSpec {
    formula: String,
}

#[derive(Default, Clone)]
struct ParsedInvariant {
    weights: Vec<(usize, i64)>,
    exact_base: BigInt,
    exact_bound: BigInt,
    native: Option<(i128, u128)>,
    strict: bool,
    baseline: f64,
}

#[derive(Default)]
struct StubChecks {
    model_hash: String,
    expressions: Vec<expression::Plan>,
    runs: expression::Runs,
    invariants: Vec<ParsedInvariant>,
    species_index: HashMap<String, usize>,
    count_limits: Vec<(usize, f64)>,
    conc_limits: Vec<(usize, f64)>,
}

impl RuntimeChecks for StubChecks {
    fn load_checks(&mut self, checks_json: &str, _mode: SigMode) -> Result<()> {
        let bundle: ChecksBundle =
            serde_json::from_str(checks_json).context("parse checks bundle JSON")?;
        self.model_hash = bundle.model_hash;
        // Legacy demo bundles omit the order. Only the fixed SIR layout is implicit.
        if bundle.species.is_empty() && bundle.checks.iter().any(|c| matches!(c, CheckSpec::Expression(_))) {
            return Err(anyhow!("expressions require an explicit species order"));
        }
        let names = if bundle.species.is_empty() {
            vec!["S".to_owned(), "I".to_owned(), "R".to_owned()]
        } else {
            bundle.species
        };
        self.species_index.clear();
        for (i, name) in names.into_iter().enumerate() {
            if name.trim().is_empty() || self.species_index.insert(name, i).is_some() {
                return Err(anyhow!("empty or duplicate species"));
            }
        }
        self.invariants.clear();
        self.expressions.clear();
        self.count_limits.clear();
        self.conc_limits.clear();
        for check in bundle.checks {
            let (species, limit, limits) = match check {
                CheckSpec::Expression(spec) => {
                    self.expressions.push(expression::Plan::raw(&spec.formula, &self.species_index)?);
                    continue;
                }
                CheckSpec::LinInv { weights, tolerance, strict, baseline, .. } => {
                    if !matches!(tolerance.mode.as_str(), "absolute" | "relative")
                        || tolerance.value < 0.0 {
                        return Err(anyhow!("invalid invariant tolerance"));
                    }
                    // Integral drift units allow flooring the bound exactly.
                    let exact_base = units(baseline);
                    let limit = units(tolerance.value);
                    let exact_bound = if tolerance.mode == "relative" {
                        (exact_base.abs() * limit) >> 1074usize
                    } else {
                        limit
                    };
                    let native = fixed(baseline).map(|b| {
                        let bound = (&exact_bound >> 1010usize).to_u128().unwrap_or(u128::MAX);
                        (b, bound)
                    });
                    self.invariants.push(ParsedInvariant {
                        weights: weights_from_json(&weights, &self.species_index)?,
                        exact_base, exact_bound, native, strict, baseline,
                    });
                    continue;
                }
                CheckSpec::PosCounts { species } => (species, 0.0, &mut self.count_limits),
                CheckSpec::PosConc { species, tolerance } =>
                    (species, tolerance.unwrap_or(0.0), &mut self.conc_limits),
            };
            if species.is_empty() || limit < 0.0 {
                return Err(anyhow!("invalid positivity check"));
            }
            for name in species {
                let idx = self.species_index.get(&name)
                    .ok_or_else(|| anyhow!("unknown species {}", name))?;
                limits.push((*idx, limit));
            }
        }
        self.runs.extract(&mut self.expressions);
        expression::compile(&mut self.expressions);
        Ok(())
    }

    fn evaluate(&self, snap: &Snapshot) -> Outcome {
        let mut outcome = Outcome { t: snap.t, ..Outcome::default() };
        if self.check_snapshot(snap, &mut outcome).is_err() {
            outcome.violated = true;
        }
        outcome
    }
}

// Express finite binary64 inputs in exact units of 2^-1074, including subnormals.
fn units(value: f64) -> BigInt {
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 2047) as usize;
    let fraction = bits & ((1u64 << 52) - 1);
    let magnitude = if exponent == 0 {
        BigInt::from(fraction)
    } else {
        BigInt::from(fraction | (1u64 << 52)) << (exponent - 1)
    };
    if value.is_sign_negative() { -magnitude } else { magnitude }
}

// Reduce to a small significand before converting diagnostics back to floats.
fn display_drift(d: &BigInt) -> f64 {
    let shift = d.bits().saturating_sub(53) as usize;
    let top = (d >> shift).to_f64().unwrap_or(f64::MAX);
    ((top * 2f64.powi(-52)) * 2f64.powi(shift as i32 - 1022)).min(f64::MAX)
}

// Return x * 2^64 only when it is exactly representable as a signed integer.
// Reject the outer exponent bin to leave a sign bit. Inputs are finite.
fn fixed(x: f64) -> Option<i128> {
    if x == 0.0 { return Some(0); }
    let bits = x.to_bits();
    let shift = ((bits >> 52) & 2047) as i32 - 1011;
    if !(-52..=74).contains(&shift) { return None; }
    let mantissa = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    let v = if shift < 0 {
        if mantissa.trailing_zeros() < (-shift) as u32 { return None; }
        (mantissa >> -shift) as i128
    } else {
        (mantissa as i128) << shift
    };
    Some(if bits >> 63 == 0 { v } else { -v })
}

impl ParsedInvariant {
    fn native_drift(&self, values: &[f64]) -> Option<(bool, f64)> {
        let (base, bound) = self.native?;
        let mut total = 0i128;
        for &(i, weight) in &self.weights {
            let term = fixed(values[i])?.checked_mul(weight as i128)?;
            total = total.checked_add(term)?;
        }
        let d = total.checked_sub(base)?.unsigned_abs();
        // Truncate diagnostics to the same leading 53 bits as display_drift.
        let shift = 75u32.saturating_sub(d.leading_zeros());
        let top = (d >> shift) as u64;
        let scale = f64::from_bits(((959 + shift) as u64) << 52);
        Some((d > bound, top as f64 * scale))
    }

    #[cold]
    fn wide_drift(&self, values: &[f64]) -> (bool, f64) {
        let total: BigInt = self.weights.iter()
            .map(|&(i, a)| units(values[i]) * a).sum();
        let drift = (total - &self.exact_base).abs();
        (drift > self.exact_bound, display_drift(&drift))
    }
}

impl StubChecks {
    fn check_snapshot(&self, snap: &Snapshot, outcome: &mut Outcome) -> Result<()> {
        let counts = !self.count_limits.is_empty();
        let conc = !self.conc_limits.is_empty();
        // Bundles covering both representations accept either. Check every supplied channel.
        if (snap.counts.is_none() && snap.conc.is_none())
            || (counts && !conc && snap.counts.is_none())
            || (conc && !counts && snap.conc.is_none())
            || (!counts && !conc && self.invariants.is_empty() && self.expressions.is_empty() && self.runs.empty()) {
            return Err(anyhow!("missing required state or checks"));
        }
        if let Some(values) = snap.counts {
            if values.iter().any(|v| v.unsigned_abs() > (1u64 << 53)) {
                return Err(anyhow!("count outside exact evaluation range"));
            }
            let converted: Vec<_> = values.iter().map(|&v| v as f64).collect();
            self.check_values(&converted, &self.count_limits, outcome)?;
        }
        if let Some(values) = snap.conc {
            self.check_values(values, &self.conc_limits, outcome)?;
        }
        Ok(())
    }

    fn check_values(&self, values: &[f64], limits: &[(usize, f64)], outcome: &mut Outcome) -> Result<()> {
        if values.len() != self.species_index.len() || values.iter().any(|v| !v.is_finite()) {
            return Err(anyhow!("invalid state width or nonfinite state"));
        }
        for &(i, limit) in limits {
            if values[i] < -limit {
                outcome.any_neg = true;
                outcome.violated = true;
            }
        }
        outcome.violated |= !self.runs.passes(values);
        expression::evaluate(&self.expressions,values,outcome)?;
        for inv in &self.invariants {
            let (exceeds, abs) = inv.native_drift(values)
                .unwrap_or_else(|| inv.wide_drift(values));
            outcome.violated |= inv.strict && exceeds;
            let scale = inv.baseline.abs();
            outcome.max_abs_drift = outcome.max_abs_drift.max(abs);
            if scale > 0.0 {
                outcome.max_rel_drift = outcome.max_rel_drift.max((abs / scale).min(f64::MAX));
            }
        }
        Ok(())
    }
}

/// High-level helper for Rust engines to evaluate VeriBiota checks without FFI.
pub struct Evaluator {
    inner: StubChecks,
}

/// Caller-owned, bounded cache. Keys include the complete checks bundle,
/// including column order. Only successfully parsed plans enter the cache.
pub struct PlanCache {
    capacity: usize,
    entries: std::collections::VecDeque<(String, std::sync::Arc<Evaluator>)>,
}

impl PlanCache {
    pub fn new(capacity: usize) -> Self {
        Self { capacity, entries: Default::default() }
    }

    pub fn load(&mut self, json: &str) -> Result<std::sync::Arc<Evaluator>> {
        if let Some(i) = self.entries.iter().position(|(key,_)| key == json) {
            let entry = self.entries.remove(i).unwrap();
            let plan = entry.1.clone();
            self.entries.push_front(entry);
            return Ok(plan)
        }
        let plan = std::sync::Arc::new(Evaluator::from_json(json)?);
        if self.capacity != 0 {
            if self.entries.len() == self.capacity { self.entries.pop_back(); }
            self.entries.push_front((json.to_owned(), plan.clone()));
        }
        Ok(plan)
    }
}

impl Evaluator {
    /// One result per input, including invalid or indeterminate rows.
    pub fn evaluate_batch(&self, rows: &[Snapshot<'_>]) -> Vec<Outcome> {
        rows.iter().map(|row| self.inner.evaluate(row)).collect()
    }

    pub fn from_json(checks_json: &str) -> Result<Self> {
        let mut inner = StubChecks::default();
        inner.load_checks(checks_json, SigMode::Unsigned)?;
        Ok(Self { inner })
    }

    pub fn evaluate_conc(&self, t: f64, conc: &[f64]) -> Outcome {
        let snapshot = Snapshot {
            t,
            counts: None,
            conc: Some(conc),
        };
        self.inner.evaluate(&snapshot)
    }

    pub fn evaluate_counts(&self, t: f64, counts: &[i64]) -> Outcome {
        let snapshot = Snapshot {
            t,
            counts: Some(counts),
            conc: None,
        };
        self.inner.evaluate(&snapshot)
    }

    pub fn evaluate_jsonl<R: BufRead>(&self, reader: R) -> Result<EvaluationSummary> {
        let mut seen = false;
        let mut summary = EvaluationSummary::default();

        for (line_no, line) in reader.lines().enumerate() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let rec: ResultLine = serde_json::from_str(&line)
                .with_context(|| format!("parse JSONL at line {}", line_no + 1))?;
            if rec.model_hash != self.inner.model_hash {
                return Err(anyhow!(
                    "modelHash mismatch at line {}: expected {}, got {}",
                    line_no + 1,
                    self.inner.model_hash,
                    rec.model_hash
                ));
            }

            let snap = Snapshot {
                t: 0.0,
                counts: rec.counts.as_deref(),
                conc: rec.conc.as_deref(),
            };
            let mut result = Outcome::default();
            self.inner.check_snapshot(&snap, &mut result)
                .with_context(|| format!("invalid state on line {}", line_no + 1))?;
            seen = true;
            summary.indeterminate |= result.indeterminate;
            summary.violated |= result.violated;
            summary.any_neg |= result.any_neg;
            summary.max_abs_drift = summary.max_abs_drift.max(result.max_abs_drift);
            summary.max_rel_drift = summary.max_rel_drift.max(result.max_rel_drift);
        }
        if !seen {
            return Err(anyhow!("no samples"));
        }
        Ok(summary)
    }
}

#[derive(Deserialize, Serialize)]
struct ChecksBundle {
    #[serde(rename = "modelHash")]
    model_hash: String,
    checks: Vec<CheckSpec>,
    #[serde(default)]
    species: Vec<String>,
}

#[derive(Deserialize)]
struct ResultLine {
    #[serde(default)]
    counts: Option<Vec<i64>>,
    #[serde(default)]
    conc: Option<Vec<f64>>,
    #[serde(rename = "modelHash")]
    model_hash: String,
}

fn weights_from_json(
    v: &serde_json::Value,
    index: &HashMap<String, usize>,
) -> Result<Vec<(usize, i64)>> {
    let obj = v
        .as_object()
        .ok_or_else(|| anyhow!("weights must be an object"))?;
    let mut out = Vec::new();
    for (k, val) in obj.iter() {
        let idx = *index.get(k).ok_or_else(|| anyhow!("unmapped weight {}", k))?;
        let w = val.as_i64().ok_or_else(|| anyhow!("noninteger weight {}", k))?;
        out.push((idx, w));
    }
    if out.is_empty() {
        return Err(anyhow!("empty invariant weights"));
    }
    Ok(out)
}

static CHECKS_STATE: OnceCell<Mutex<Option<StubChecks>>> = OnceCell::new();

fn state() -> &'static Mutex<Option<StubChecks>> {
    CHECKS_STATE.get_or_init(|| Mutex::new(None))
}

fn cstr_to_string(ptr: *const c_char) -> Result<String> {
    if ptr.is_null() {
        return Err(anyhow!("null pointer"));
    }
    unsafe { Ok(CStr::from_ptr(ptr).to_string_lossy().into_owned()) }
}

fn with_counts<'a>(ptr: *const i64, len: usize) -> Option<&'a [i64]> {
    if ptr.is_null() || len == 0 {
        None
    } else {
        Some(unsafe { std::slice::from_raw_parts(ptr, len) })
    }
}

fn with_conc<'a>(ptr: *const f64, len: usize) -> Option<&'a [f64]> {
    if ptr.is_null() || len == 0 {
        None
    } else {
        Some(unsafe { std::slice::from_raw_parts(ptr, len) })
    }
}

#[derive(Deserialize)]
struct SignatureBlock {
    #[serde(default)]
    alg: String,
    #[serde(default)]
    kid: String,
    #[serde(default)]
    #[serde(rename = "payloadHash")]
    payload_hash: String,
    #[serde(default)]
    jws: String,
}

#[derive(Deserialize)]
struct JwksDoc {
    #[serde(default)]
    keys: Vec<JwkEntry>,
}

#[derive(Deserialize)]
struct JwkEntry {
    #[serde(default)]
    kty: String,
    #[serde(default)]
    crv: String,
    #[serde(default)]
    kid: String,
    #[serde(default)]
    x: String,
}

fn parse_jwks(raw: &str) -> Result<HashMap<String, Vec<u8>>> {
    let doc: JwksDoc = serde_json::from_str(raw).context("parse JWKS JSON")?;
    let mut map = HashMap::new();
    for key in doc.keys {
        if key.kty != "OKP" || key.crv != "Ed25519" || key.kid.is_empty() || key.x.is_empty() {
            continue;
        }
        let decoded = URL_SAFE_NO_PAD
            .decode(key.x.as_bytes())
            .map_err(|e| anyhow!("decode JWKS x: {e}"))?;
        map.insert(key.kid.clone(), decoded);
    }
    if map.is_empty() {
        Err(anyhow!("no usable Ed25519 keys in JWKS"))
    } else {
        Ok(map)
    }
}

fn zero_baseline() -> f64 {
    0.0
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    hex::encode(digest)
}

fn verify_jws(jws: &str, jwks: &HashMap<String, Vec<u8>>) -> Result<(String, Vec<u8>)> {
    let mut parts = jws.split('.');
    let header_b64 = parts.next().ok_or_else(|| anyhow!("invalid JWS"))?;
    let payload_b64 = parts.next().ok_or_else(|| anyhow!("invalid JWS"))?;
    let signature_b64 = parts.next().ok_or_else(|| anyhow!("invalid JWS"))?;
    if parts.next().is_some() {
        return Err(anyhow!("invalid JWS segment count"));
    }

    let header_bytes = URL_SAFE_NO_PAD
        .decode(header_b64.as_bytes())
        .map_err(|e| anyhow!("decode JWS header: {e}"))?;
    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64.as_bytes())
        .map_err(|e| anyhow!("decode JWS payload: {e}"))?;
    let signature_bytes = URL_SAFE_NO_PAD
        .decode(signature_b64.as_bytes())
        .map_err(|e| anyhow!("decode JWS signature: {e}"))?;

    let header_json: serde_json::Value =
        serde_json::from_slice(&header_bytes).context("parse JWS header JSON")?;
    let kid = header_json
        .get("kid")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("JWS header missing kid"))?;
    let alg = header_json
        .get("alg")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("JWS header missing alg"))?;
    if alg != "EdDSA" {
        return Err(anyhow!("unsupported JWS alg {}", alg));
    }
    let pubkey = jwks
        .get(kid)
        .ok_or_else(|| anyhow!("no jwk for kid {}", kid))?;
    let verifying_key = ed25519_dalek::PublicKey::from_bytes(pubkey)
        .map_err(|e| anyhow!("build verifying key: {e}"))?;
    let sig = ed25519_dalek::Signature::from_bytes(&signature_bytes)
        .map_err(|e| anyhow!("parse signature bytes: {e}"))?;
    let signing_input = format!("{}.{}", header_b64, payload_b64);
    verifying_key
        .verify(signing_input.as_bytes(), &sig)
        .map_err(|e| anyhow!("signature verification failed: {e}"))?;
    Ok((kid.to_string(), payload_bytes))
}

fn parse_signed_bundle(
    checks_json: &str,
    sig_mode: SigMode,
    jwks_json: Option<&str>,
) -> Result<ChecksBundle> {
    let unsigned_bundle: ChecksBundle =
        serde_json::from_str(checks_json).context("parse checks bundle JSON")?;
    if !sig_mode.requires_signature() {
        return Ok(unsigned_bundle);
    }
    let doc: serde_json::Value =
        serde_json::from_str(checks_json).context("parse checks JSON for signature")?;
    let sig_obj = doc
        .get("signature")
        .ok_or_else(|| anyhow!("missing signature"))?;
    let sig: SignatureBlock =
        serde_json::from_value(sig_obj.clone()).context("decode signature block")?;
    if sig.alg != "Ed25519" {
        return Err(anyhow!("unsupported signature alg {}", sig.alg));
    }
    if sig.jws.is_empty() {
        return Err(anyhow!("missing jws in signature"));
    }
    let jwks_raw = jwks_json.ok_or_else(|| anyhow!("JWKS required for signed mode"))?;
    let jwks = parse_jwks(jwks_raw)?;
    let (kid, payload_bytes) = verify_jws(&sig.jws, &jwks)?;
    if sig.kid != kid {
        return Err(anyhow!("signature kid mismatch"));
    }
    let payload_hash = format!("sha256:{}", sha256_hex(&payload_bytes));
    if sig.payload_hash != payload_hash {
        return Err(anyhow!("payloadHash mismatch"));
    }
    let bundle: ChecksBundle =
        serde_json::from_slice(&payload_bytes).context("parse unsigned payload from JWS")?;
    Ok(bundle)
}

#[repr(C)]
pub struct VeribiotaSnapshot {
    pub t: f64,
    pub counts: *const i64,
    pub counts_len: usize,
    pub conc: *const f64,
    pub conc_len: usize,
}

#[repr(C)]
pub struct VeribiotaOutcome {
    pub t: f64,
    pub any_neg: bool,
    pub violated: bool,
    pub max_abs_drift: f64,
    pub max_rel_drift: f64,
}

#[no_mangle]
pub extern "C" fn veribiota_checks_init(
    jwks_json: *const c_char,
    checks_json: *const c_char,
    sig_mode: c_int,
) -> c_int {
    let result: Result<(), anyhow::Error> = (|| {
        let checks_str = cstr_to_string(checks_json)?;
        let mode = SigMode::from_int(sig_mode)?;
        let jwks_str: Option<String> = if jwks_json.is_null() {
            None
        } else {
            Some(cstr_to_string(jwks_json)?)
        };
        let bundle = parse_signed_bundle(&checks_str, mode, jwks_str.as_deref())?;
        let mut guard = state()
            .lock()
            .map_err(|_| anyhow!("failed to lock runtime state"))?;
        let mut stub = guard.take().unwrap_or_default();
        stub.load_checks(&serde_json::to_string(&bundle)?, mode)?;
        *guard = Some(stub);
        Ok(())
    })();
    match result {
        Ok(_) => 0,
        Err(err) => {
            eprintln!("veribiota_checks_init error: {err}");
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn veribiota_checks_eval(
    snap: *const VeribiotaSnapshot,
    out: *mut VeribiotaOutcome,
) -> c_int {
    if snap.is_null() || out.is_null() {
        eprintln!("veribiota_checks_eval received null pointers");
        return -1;
    }
    let result: Result<(), anyhow::Error> = (|| {
        let guard = state()
            .lock()
            .map_err(|_| anyhow!("failed to lock runtime state"))?;
        let runtime = guard
            .as_ref()
            .ok_or_else(|| anyhow!("runtime not initialized"))?;
        let snapshot = unsafe { &*snap };
        let snapshot = Snapshot {
            t: snapshot.t,
            counts: with_counts(snapshot.counts, snapshot.counts_len),
            conc: with_conc(snapshot.conc, snapshot.conc_len),
        };
        let evaluation = runtime.evaluate(&snapshot);
        unsafe {
            (*out).t = evaluation.t;
            (*out).any_neg = evaluation.any_neg;
            (*out).violated = evaluation.violated;
            (*out).max_abs_drift = evaluation.max_abs_drift;
            (*out).max_rel_drift = evaluation.max_rel_drift;
        }
        // Return 2 on checks violation (contract), 0 otherwise
        if evaluation.indeterminate { return Err(anyhow!("indeterminate")) }
        if evaluation.violated {
            Err(anyhow!("checks-violation"))
        } else {
            Ok(())
        }
    })();
    match result {
        Ok(_) => 0,
        Err(err) => {
            let msg = err.to_string();
            if msg == "indeterminate" { 3 } else if msg.contains("checks-violation") {
                2
            } else {
                eprintln!("veribiota_checks_eval error: {err}");
                -1
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn veribiota_checks_free() {
    if let Ok(mut guard) = state().lock() {
        *guard = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::Signer;
    use std::ptr;

    fn make_signed_bundle() -> (String, String) {
        let secret = ed25519_dalek::SecretKey::from_bytes(&[
            0x10, 0x41, 0x72, 0xa3, 0xd4, 0x05, 0x36, 0x67, 0x98, 0xc9, 0xfa, 0x2b, 0x5c, 0x8d,
            0xbe, 0xef, 0x20, 0x51, 0x82, 0xb3, 0xe4, 0x15, 0x46, 0x77, 0xa8, 0xd9, 0x0a, 0x3b,
            0x6c, 0x9d, 0xce, 0xff,
        ])
        .unwrap();
        let public = ed25519_dalek::PublicKey::from(&secret);
        let keypair = ed25519_dalek::Keypair { secret, public };
        let payload = serde_json::json!({
            "modelHash": "sha256:test",
            "checks": []
        });
        let payload_bytes = serde_json::to_vec(&payload).unwrap();
        let payload_hash = format!("sha256:{}", sha256_hex(&payload_bytes));

        let header = serde_json::json!({
            "alg": "EdDSA",
            "kid": "test-kid",
            "veribiotaCanon": "veribiota-canon-v1"
        });
        let header_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).unwrap());
        let payload_b64 = URL_SAFE_NO_PAD.encode(&payload_bytes);
        let signing_input = format!("{}.{}", header_b64, payload_b64);
        let sig = keypair.sign(signing_input.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        let jws = format!("{}.{}.{}", header_b64, payload_b64, sig_b64);

        let signature_block = serde_json::json!({
            "alg": "Ed25519",
            "kid": "test-kid",
            "issuedAt": "2026-01-01T00:00:00Z",
            "payloadHash": payload_hash,
            "canonicalization": { "scheme": "veribiota-canon-v1", "newlineTerminated": true },
            "jws": jws
        });

        let mut full = payload;
        full["signature"] = signature_block;
        let checks_json = serde_json::to_string(&full).unwrap();

        let jwks = serde_json::json!({
            "keys": [{
                "kty": "OKP",
                "crv": "Ed25519",
                "kid": "test-kid",
                "x": URL_SAFE_NO_PAD.encode(keypair.public.to_bytes())
            }]
        });
        (checks_json, jwks.to_string())
    }

    fn init_with(mode: SigMode, checks: &str, jwks: Option<&str>) -> c_int {
        let checks_c = std::ffi::CString::new(checks).unwrap();
        let jwks_c = jwks.map(|j| std::ffi::CString::new(j).unwrap());
        let jwks_ptr = jwks_c.as_ref().map(|c| c.as_ptr()).unwrap_or(ptr::null());
        veribiota_checks_init(jwks_ptr, checks_c.as_ptr(), mode as c_int)
    }

    #[test]
    fn signed_init_ok() {
        let (checks, jwks) = make_signed_bundle();
        let code = init_with(SigMode::SignedEnforced, &checks, Some(&jwks));
        assert_eq!(code, 0);
        veribiota_checks_free();
    }

    #[test]
    fn signed_init_rejects_bad_signature() {
        let (mut checks, jwks) = make_signed_bundle();
        checks = checks.replacen("jws\":\"", "jws\":\"A", 1);
        let code = init_with(SigMode::SignedEnforced, &checks, Some(&jwks));
        assert_ne!(code, 0);
        veribiota_checks_free();
    }

    #[test]
    fn signed_init_rejects_payload_hash_mismatch() {
        let (checks, jwks) = make_signed_bundle();
        let mut json: serde_json::Value = serde_json::from_str(&checks).unwrap();
        if let Some(sig) = json.get_mut("signature") {
            if let Some(obj) = sig.as_object_mut() {
                obj.insert(
                    "payloadHash".to_string(),
                    serde_json::Value::String("sha256:deadbeef".to_string()),
                );
            }
        }
        let tampered = serde_json::to_string(&json).unwrap();
        let code = init_with(SigMode::SignedEnforced, &tampered, Some(&jwks));
        assert_ne!(code, 0);
        veribiota_checks_free();
    }

    #[test]
    fn signed_init_rejects_unsupported_signature_alg() {
        let (checks, jwks) = make_signed_bundle();
        let mut json: serde_json::Value = serde_json::from_str(&checks).unwrap();
        if let Some(sig) = json.get_mut("signature") {
            if let Some(obj) = sig.as_object_mut() {
                obj.insert(
                    "alg".to_string(),
                    serde_json::Value::String("EdDSA".to_string()),
                );
            }
        }
        let tampered = serde_json::to_string(&json).unwrap();
        let code = init_with(SigMode::SignedEnforced, &tampered, Some(&jwks));
        assert_ne!(code, 0);
        veribiota_checks_free();
    }

    #[test]
    fn signed_init_rejects_signature_kid_mismatch() {
        let (checks, jwks) = make_signed_bundle();
        let mut json: serde_json::Value = serde_json::from_str(&checks).unwrap();
        if let Some(sig) = json.get_mut("signature") {
            if let Some(obj) = sig.as_object_mut() {
                obj.insert(
                    "kid".to_string(),
                    serde_json::Value::String("other-kid".to_string()),
                );
            }
        }
        let tampered = serde_json::to_string(&json).unwrap();
        let code = init_with(SigMode::SignedEnforced, &tampered, Some(&jwks));
        assert_ne!(code, 0);
        veribiota_checks_free();
    }

    #[test]
    fn signed_init_requires_signature() {
        let (checks, jwks) = make_signed_bundle();
        let mut json: serde_json::Value = serde_json::from_str(&checks).unwrap();
        json.as_object_mut().unwrap().remove("signature");
        let without_sig = serde_json::to_string(&json).unwrap();
        let code = init_with(SigMode::SignedEnforced, &without_sig, Some(&jwks));
        assert_ne!(code, 0);
        veribiota_checks_free();
    }

    fn sample_checks_json() -> String {
        serde_json::json!({
            "schema": "veribiota.checks.v1",
            "modelHash": "sha256:test",
            "generatedAt": "2026-01-01T00:00:00Z",
            "canonicalization": { "scheme": "veribiota-canon-v1", "newlineTerminated": true },
            "toolchain": { "lean": "4", "mathlib": "x" },
            "species": ["S", "I", "R"],
            "checks": [
                { "type": "positivity_counts", "species": ["S", "I", "R"] },
                {
                    "type": "lin_invariant",
                    "name": "mass",
                    "proofId": "demo.mass",
                    "weights": { "S": 1, "I": 1, "R": 1 },
                    "tolerance": { "mode": "absolute", "value": 0.5 },
                    "strict": true,
                    "baseline": 100.0
                }
            ]
        })
        .to_string()
    }

    #[test]
    fn positivity_violation_detected() {
        let eval = Evaluator::from_json(&sample_checks_json()).unwrap();
        let out = eval.evaluate_counts(0.0, &[99, -1, 2]);
        assert!(out.any_neg);
        assert!(out.violated);
    }

    #[test]
    fn invariant_drift_detected_with_baseline() {
        let eval = Evaluator::from_json(&sample_checks_json()).unwrap();
        // Baseline is 100; drift to 120 should violate strict absolute tol 0.5
        let out = eval.evaluate_counts(0.0, &[110, 10, 0]);
        assert!(out.violated);
        assert!(out.max_abs_drift >= 19.9);
    }

    #[test]
    fn invariant_ok_at_baseline() {
        let eval = Evaluator::from_json(&sample_checks_json()).unwrap();
        let out = eval.evaluate_counts(0.0, &[100, 0, 0]);
        assert!(!out.violated);
        assert!(out.max_abs_drift < 1e-6);
    }
}

#[test]
fn cache_and_batch_preserve_order() {
    let mut c = PlanCache::new(1);
    let raw = r#"{"modelHash":"a","species":["X","Y"],"checks":[{"type":"expression","formula":"X < Y"}]}"#;
    let e = c.load(raw).unwrap();
    assert!(c.load("bad").is_err());
    assert!(std::sync::Arc::ptr_eq(&e,&c.load(raw).unwrap()));
    let rows = [
        Snapshot { t: 1., conc: Some(&[1.,2.]), counts: None },
        Snapshot { t: 2., conc: None, counts: Some(&[3,2]) },
        Snapshot { t: 3., conc: None, counts: None },
    ];
    let v = e.evaluate_batch(&rows);
    assert_eq!(v.len(),3);
    assert!(!v[0].violated && v[1].violated && v[2].violated);
    assert!(c.load(&raw.replace(r#""X","Y""#,r#""Y","X""#)).unwrap().evaluate_batch(&rows)[0].violated);
    assert!(!std::sync::Arc::ptr_eq(&e,&c.load(raw).unwrap()));
}

/// Evaluate a dense row-major matrix under one locked plan. Each status
/// describes one row. A nonzero call result invalidates the whole output.
///
/// # Safety
/// The caller supplies aligned, non-overlapping arrays valid for the entire
/// call, with rows*width inputs and rows writable status bytes.
#[no_mangle]
pub unsafe extern "C" fn veribiota_checks_batch(
    data: *const std::ffi::c_void, rows: usize, width: usize,
    counts: c_int, status: *mut u8,
) -> c_int {
    if rows == 0 || width == 0 || !matches!(counts,0|1) ||
        data.is_null() || status.is_null() || (data as usize)%8 != 0 ||
        rows > (isize::MAX as usize)/8/width { return -1 }
    let Ok(guard) = state().lock() else { return -1 };
    let Some(engine) = guard.as_ref() else { return -1 };
    if engine.species_index.len()!=width { return -1 }
    for i in 0..rows {
        let mut row = Snapshot { t:0., counts:None, conc:None };
        if counts == 1 {
            row.counts = Some(std::slice::from_raw_parts(data.cast::<i64>().add(i*width),width));
        } else {
            row.conc = Some(std::slice::from_raw_parts(data.cast::<f64>().add(i*width),width));
        }
        let mut out = Outcome::default();
        *status.add(i) = if engine.check_snapshot(&row,&mut out).is_err() { 1 }
            else if out.indeterminate { 3 }
            else if out.violated { 2 }
            else { 0 };
    }
    0
}

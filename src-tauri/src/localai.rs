// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The small AI on this computer (docs/local-ai.md): llama.cpp with Qwen3.5-0.8B
// (Apache-2.0, about half a gigabyte), downloaded when you switch it on. It sorts a
// question as light or heavy work for routing (tasks.ts) in one pass over the
// question: no text is generated, only which of the words "light" and "heavy" the
// model finds likelier next. The fixed instructions are read once and their state
// kept, so each question costs only its own tokens. Desktop only.

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::session::{LlamaStateSeqFlags, SeqState};
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::token::LlamaToken;
use serde::Serialize;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// The model: file name, where it comes from (a fixed revision) and its SHA-256.
pub const MODEL_FILE: &str = "Qwen3.5-0.8B-Q4_K_M.gguf";
pub const MODEL_URL: &str =
    "https://huggingface.co/unsloth/Qwen3.5-0.8B-GGUF/resolve/6ab461498e2023f6e3c1baea90a8f0fe38ab64d0/Qwen3.5-0.8B-Q4_K_M.gguf";
pub const MODEL_SHA256: &str = "bd258782e35f7f458f8aced1adc053e6e92e89bc735ba3be89d38a06121dc517";
pub const MODEL_BYTES: u64 = 532_517_120;

/// A question is cut to this many characters: longer ones are heavy work anyway
/// (tasks.ts), and each token costs time on a slow computer.
const MAX_CHARS: usize = 1_000;
/// Room for the instructions and one question.
const CONTEXT_TOKENS: u32 = 2_048;
/// The model leaves memory after this long without a question.
const IDLE: Duration = Duration::from_secs(300);

/// What the model is told. The examples are not in the test set
/// (tools/route-cases.json), so the measurement stays honest.
const INSTRUCTIONS: &str = "You sort messages to a coding assistant by how much work they are. Answer with one word.
light: a question, an explanation, a translation, a summary, finding something, or a small change in one place (rename, typo, a comment, a setting, one value).
heavy: building or changing code across files: a new feature or page, refactoring, finding and fixing a bug, writing tests, a migration, a design, making something faster.
Examples:
Hoe werkt de cache in deze app? -> light
What is a closure in JavaScript? -> light
Verander de kleur van de koptekst naar grijs -> light
Delete the comment on line 40 -> light
Voeg een exportknop toe die alle notities als CSV opslaat -> heavy
Users get logged out randomly, find the cause and fix it -> heavy
Schrijf tests voor de parser en maak ze groen -> heavy
Restructure the API client so every call retries -> heavy";

/// Chance that a question is light work, 0 to 1.
pub type Light = f32;

/// The model with its instructions read, ready to sort questions.
pub struct Sorter<'m> {
    model: &'m LlamaModel,
    ctx: LlamaContext<'m>,
    /// The state after the instructions, put back before each question.
    start: SeqState,
    at: i32,
    light: LlamaToken,
    heavy: LlamaToken,
    /// How much the model leans to "light" on an empty message: taken off every
    /// answer, so 0.5 means "can't tell" (contextual calibration). Without it the
    /// model said "light" to 9 of 10 heavy test questions.
    lean: f32,
}

/// Loads the model from `path`.
pub fn load(backend: &LlamaBackend, path: &Path) -> Result<LlamaModel, String> {
    // No graphics card for now: the build has only the processor's backend.
    let params = LlamaModelParams::default();
    LlamaModel::load_from_file(backend, path, &params).map_err(|e| format!("local AI: {e}"))
}

/// Threads to use: `threads`, or 0 for up to four (more gave no gain on a 20-core
/// processor, only now and then a slow answer, and leave the rest to the app).
fn threads_or_all(threads: i32) -> i32 {
    if threads > 0 {
        threads
    } else {
        std::thread::available_parallelism().map(|n| n.get() as i32).unwrap_or(4).min(4)
    }
}

impl<'m> Sorter<'m> {
    /// Reads the instructions once (the slow part, a few hundred tokens).
    pub fn new(backend: &LlamaBackend, model: &'m LlamaModel, threads: i32) -> Result<Self, String> {
        let threads = threads_or_all(threads);
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(CONTEXT_TOKENS))
            .with_n_batch(CONTEXT_TOKENS)
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
        let mut ctx = model.new_context(backend, params).map_err(|e| format!("local AI: {e}"))?;
        let vocab = model.vocab();
        let first = |w: &str| vocab.tokenize(w.as_bytes(), false, false).first().copied().ok_or("local AI: no token for a label");
        let (light, heavy) = (first("light")?, first("heavy")?);
        if light == heavy {
            return Err("local AI: the labels share a token".into());
        }
        let head = format!("<|im_start|>system\n{INSTRUCTIONS}<|im_end|>\n<|im_start|>user\n");
        let tokens = vocab.tokenize(head.as_bytes(), true, true);
        decode(&mut ctx, &tokens, 0)?;
        let start = ctx.state_seq_get(0, LlamaStateSeqFlags::empty()).map_err(|e| format!("local AI: {e}"))?;
        let mut sorter = Sorter { model, ctx, start, at: tokens.len() as i32, light, heavy, lean: 0.0 };
        sorter.lean = sorter.lean_of("")?;
        Ok(sorter)
    }

    /// The chance that `question` is light work, 0.5 when the model can't tell.
    pub fn sort(&mut self, question: &str) -> Result<Light, String> {
        let z = self.lean_of(question)? - self.lean;
        Ok(1.0 / (1.0 + (-z).exp()))
    }

    /// How much likelier "light" is than "heavy" after `question` (log odds).
    fn lean_of(&mut self, question: &str) -> Result<f32, String> {
        let question: String = question.trim().chars().take(MAX_CHARS).collect();
        // Back to just after the instructions (a model with recurrent layers, as
        // Qwen3.5 has, can't drop only the end of its state: it's put back whole).
        self.ctx.clear_kv_cache_seq(Some(0), None, None).map_err(|e| format!("local AI: {e}"))?;
        self.ctx.state_seq_set(&self.start, 0).map_err(|e| format!("local AI: {e}"))?;
        let tail = format!("{question}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n");
        let tokens = self.model.vocab().tokenize(tail.as_bytes(), false, true);
        decode(&mut self.ctx, &tokens, self.at)?;
        let logits = self.ctx.get_logits_ith(tokens.len() as i32 - 1);
        Ok(logits[self.light.0 as usize] - logits[self.heavy.0 as usize])
    }
}

/// Feeds `tokens` from position `from`, asking logits for the last one only.
fn decode(ctx: &mut LlamaContext, tokens: &[LlamaToken], from: i32) -> Result<(), String> {
    let mut batch = LlamaBatch::new(tokens.len().max(1), 1);
    let last = tokens.len().saturating_sub(1);
    for (i, t) in tokens.iter().enumerate() {
        batch.add(*t, from + i as i32, &[0], i == last).map_err(|e| format!("local AI: {e}"))?;
    }
    ctx.decode(&mut batch).map_err(|e| format!("local AI: {e}"))
}

/// One backend for the whole app (llama.cpp sets itself up once).
fn backend() -> Result<&'static LlamaBackend, String> {
    static BACKEND: LazyLock<Result<LlamaBackend, String>> = LazyLock::new(|| {
        let mut b = LlamaBackend::init().map_err(|e| format!("local AI: {e}"))?;
        b.void_logs();
        Ok(b)
    });
    BACKEND.as_ref().map_err(Clone::clone)
}

// --- the app's side: a thread that holds the model ------------------------------

struct Job {
    path: PathBuf,
    question: String,
    reply: Sender<Result<Light, String>>,
}

static WORKER: Mutex<Option<Sender<Job>>> = Mutex::new(None);

/// The thread that loads the model on the first question, keeps it while questions
/// come, and lets it go after IDLE. Questions wait their turn.
fn worker() -> Sender<Job> {
    let mut w = WORKER.lock().unwrap();
    if let Some(tx) = w.as_ref() {
        return tx.clone();
    }
    let (tx, rx) = mpsc::channel::<Job>();
    std::thread::Builder::new().name("local-ai".into()).spawn(move || serve(rx)).expect("local AI thread");
    *w = Some(tx.clone());
    tx
}

fn serve(rx: Receiver<Job>) {
    while let Ok(job) = rx.recv() {
        let Ok(backend) = backend().map_err(|e| job.reply.send(Err(e))) else { continue };
        let model = match load(backend, &job.path) {
            Ok(m) => m,
            Err(e) => {
                let _ = job.reply.send(Err(e));
                continue;
            }
        };
        let mut sorter = match Sorter::new(backend, &model, 0) {
            Ok(s) => s,
            Err(e) => {
                let _ = job.reply.send(Err(e));
                continue;
            }
        };
        let _ = job.reply.send(sorter.sort(&job.question));
        loop {
            match rx.recv_timeout(IDLE) {
                Ok(job) => {
                    let _ = job.reply.send(sorter.sort(&job.question));
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

fn model_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("models").join(MODEL_FILE))
}

pub fn on_disk(path: &Path) -> bool {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) == MODEL_BYTES
}

#[derive(Serialize)]
pub struct Status {
    /// This build can run it (not the phone app).
    pub available: bool,
    /// The model is on this computer.
    pub ready: bool,
    pub bytes: u64,
    pub downloading: bool,
}

#[tauri::command]
pub fn local_ai_status(app: tauri::AppHandle) -> Result<Status, String> {
    Ok(Status { available: true, ready: on_disk(&model_path(&app)?), bytes: MODEL_BYTES, downloading: DOWNLOADING.load(Ordering::SeqCst) })
}

/// The chance that `question` is light work, from the model at `path` (waits for
/// the model thread; vault_cli uses it too).
pub fn sort_at(path: PathBuf, question: String) -> Result<Light, String> {
    if !on_disk(&path) {
        return Err("local-ai-missing".into());
    }
    let (reply, answer) = mpsc::channel();
    worker().send(Job { path, question, reply }).map_err(|_| "local AI: the thread stopped".to_string())?;
    answer.recv().map_err(|_| "local AI: no answer".to_string())?
}

/// The chance that `question` is light work, from the model on this computer.
#[tauri::command]
pub async fn local_ai_sort(app: tauri::AppHandle, question: String) -> Result<Light, String> {
    let path = model_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || sort_at(path, question)).await.map_err(|e| e.to_string())?
}

static DOWNLOADING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Clone)]
struct Progress {
    done: u64,
    total: u64,
}

/// Downloads the model (a fixed revision) and checks its SHA-256 before it's used;
/// progress as `local-ai-progress` events.
#[tauri::command]
pub async fn local_ai_download(app: tauri::AppHandle) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use tauri::Emitter;
    let path = model_path(&app)?;
    if on_disk(&path) {
        return Ok(());
    }
    if DOWNLOADING.swap(true, Ordering::SeqCst) {
        return Err("local-ai-busy".into());
    }
    CANCEL.store(false, Ordering::SeqCst);
    let part = path.with_extension("gguf.part");
    let result = async {
        std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(|e| e.to_string())?;
        let mut res = crate::ai::http_client()?.get(MODEL_URL).send().await.and_then(|r| r.error_for_status()).map_err(|e| format!("network: {e}"))?;
        let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut hash = Sha256::new();
        let (mut done, mut shown) = (0u64, 0u64);
        while let Some(chunk) = res.chunk().await.map_err(|e| format!("network: {e}"))? {
            if CANCEL.load(Ordering::SeqCst) {
                return Err("local-ai-cancelled".to_string());
            }
            hash.update(&chunk);
            file.write_all(&chunk).map_err(|e| e.to_string())?;
            done += chunk.len() as u64;
            if done - shown >= 4 << 20 || done == MODEL_BYTES {
                shown = done;
                let _ = app.emit("local-ai-progress", Progress { done, total: MODEL_BYTES });
            }
        }
        file.sync_all().map_err(|e| e.to_string())?;
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if got != MODEL_SHA256 {
            return Err("local-ai-bad-download".to_string());
        }
        std::fs::rename(&part, &path).map_err(|e| e.to_string())
    }
    .await;
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    DOWNLOADING.store(false, Ordering::SeqCst);
    result
}

#[tauri::command]
pub fn local_ai_cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Takes the model off this computer (the thread lets go of it first).
#[tauri::command]
pub fn local_ai_remove(app: tauri::AppHandle) -> Result<(), String> {
    *WORKER.lock().unwrap() = None;
    let path = model_path(&app)?;
    // On Windows the file can't go while the thread still has it open: a moment.
    for _ in 0..10 {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
            Ok(()) => return Ok(()),
        }
    }
    std::fs::remove_file(&path).map_err(|e| e.to_string())
}

/// How quick the model is on this computer (milliseconds).
#[derive(Serialize, Debug)]
pub struct Speed {
    pub load_ms: u64,
    pub start_ms: u64,
    /// The middle of the sorting times.
    pub sort_ms: u64,
}

/// Measures loading, reading the instructions and sorting a few questions, for the
/// setting to say whether it's quick enough here.
pub fn measure(path: &Path, threads: i32, questions: &[&str]) -> Result<Speed, String> {
    let backend = backend()?;
    let t = Instant::now();
    let model = load(backend, path)?;
    let load_ms = t.elapsed().as_millis() as u64;
    let t = Instant::now();
    let mut sorter = Sorter::new(backend, &model, threads)?;
    let start_ms = t.elapsed().as_millis() as u64;
    let mut times = Vec::new();
    for q in questions {
        let t = Instant::now();
        sorter.sort(q)?;
        times.push(t.elapsed().as_millis() as u64);
    }
    times.sort_unstable();
    Ok(Speed { load_ms, start_ms, sort_ms: times.get(times.len() / 2).copied().unwrap_or(0) })
}

#[tauri::command]
pub async fn local_ai_measure(app: tauri::AppHandle) -> Result<Speed, String> {
    let path = model_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || measure_at(&path)).await.map_err(|e| e.to_string())?
}

/// `measure` with a few questions of both kinds.
pub fn measure_at(path: &Path) -> Result<Speed, String> {
    if !on_disk(path) {
        return Err("local-ai-missing".into());
    }
    const QUESTIONS: [&str; 5] = [
        "Wat doet deze functie?",
        "Bouw een pagina met instellingen voor de telefoon",
        "Rename the variable in main.rs",
        "Find and fix the bug that makes the tests fail",
        "Vertaal deze tekst naar het Engels",
    ];
    measure(path, 0, &QUESTIONS)
}

// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Measures the small local AI (src/localai.rs) on the test questions in
// tools/route-cases.json: how often it sorts them right, and how long it takes.
//   cargo run --release --example route_bench -- <model.gguf> [threads] [out.json]
// threads 0 = all cores; 2 or 4 is like a slower computer.

use mindbench_lib::localai::{load, Sorter};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).expect("model path");
    let threads: i32 = args.get(2).and_then(|t| t.parse().ok()).unwrap_or(0);
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/route-cases.json")).unwrap()).unwrap();
    let mut backend = llama_cpp_2::llama_backend::LlamaBackend::init().unwrap();
    backend.void_logs();
    let t = Instant::now();
    let model = load(&backend, path.as_ref()).unwrap();
    let load_ms = t.elapsed().as_millis();
    let t = Instant::now();
    let mut sorter = Sorter::new(&backend, &model, threads).unwrap();
    let start_ms = t.elapsed().as_millis();
    let mut times = Vec::new();
    let mut out = Vec::new();
    for c in &cases {
        let text = c["text"].as_str().unwrap();
        let t = Instant::now();
        let p = sorter.sort(text).unwrap();
        times.push(t.elapsed().as_secs_f64() * 1000.0);
        out.push(serde_json::json!({ "kind": c["kind"], "light": p }));
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let right = out.iter().filter(|o| (o["light"].as_f64().unwrap() >= 0.5) == (o["kind"] == "light")).count();
    println!(
        "threads {}: load {load_ms} ms, instructions {start_ms} ms, per question median {:.0} ms, slowest {:.0} ms; right at 0.5: {right}/{}",
        if threads > 0 { threads.to_string() } else { "all".into() },
        times[times.len() / 2],
        times[times.len() - 1],
        cases.len()
    );
    if let Some(file) = args.get(3) {
        std::fs::write(file, serde_json::to_string(&out).unwrap()).unwrap();
    }
}

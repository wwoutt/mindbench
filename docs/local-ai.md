# The small AI on this computer

Mindbench routes each question to an AI meant for light or heavy work
(README: *Light and heavy work*). Word rules (`src/lib/tasks.ts`) guess the kind;
they are quick but leave many questions undecided. On the desktop a small local
model can help: **Settings → Small AI on this computer helps split light and heavy
work**. It is off by default and per device (not synced).

## What it is

- **Model:** Qwen3.5-0.8B (Apache-2.0), the `Q4_K_M` GGUF from
  `unsloth/Qwen3.5-0.8B-GGUF` at a fixed revision, 532,517,120 bytes. The download
  is checked against its SHA-256 (`src-tauri/src/localai.rs`) before it's used and
  lands in the app's data folder under `models/`. **Remove** deletes it.
- **Runtime:** llama.cpp through the `llama-cpp-2` crate (MIT OR Apache-2.0;
  llama.cpp is MIT), linked into the app, processor only, no OpenMP. The build
  uses no processor extensions beyond what Rust targets by default, so it runs on
  any 64-bit x86 or ARM computer.
- **Not on the phone:** the commands exist there but say `local-ai-desktop-only`.

## How it sorts

No text is generated. The model reads fixed instructions (with eight examples
that are not in the test set), then the question, and Mindbench compares how
likely the next word is "light" or "heavy". The state after the instructions is
kept, so each question costs only its own tokens (it is cut to 1,000 characters).

The model leans towards "light" on its own, so the lean it shows on an empty
message is taken off every answer (contextual calibration): 0.5 then means "can't
tell". Without that it called 9 of 10 heavy test questions light.

Routing (`src/lib/localAi.ts`, `guessTask`):

1. What the word rules call heavy stays heavy (they are rarely wrong there).
2. Otherwise the small AI decides if it is sure: a chance of light work of at
   least 0.62, or at most 0.38.
3. Otherwise, or when it doesn't answer within 0.8 s (still loading, slow
   computer), the word rules' guess stands.

## Measured

100 labelled questions, half light and half heavy, Dutch and English
(`tools/route-cases.json`); `cargo run --release --example route_bench --
<model.gguf> [threads] [out.json]` in `src-tauri`.

| | right | wrong | undecided |
|---|---|---|---|
| Word rules alone | 56 | 2 (heavy work to a small AI) | 42 |
| Small AI alone (at 0.5) | 86 | 14 | 0 |
| Combined, as above | 83 | 2 (light work to a bigger AI) | 15 |

Speed on an i7-14700K, processor only:

| threads | loading | instructions | per question (median) | slowest |
|---|---|---|---|---|
| 4 (what the app uses) | 0.37 s | 0.5–0.6 s | 60–75 ms | 95 ms |
| 2 (a slow computer) | 0.39 s | 0.9–1.0 s | 118 ms | 152 ms |

The first question after starting (or after five idle minutes) waits for loading
and goes by the word rules; typing in the message box loads the model ahead.
**Test speed** in the settings measures this computer. Memory while loaded: about
850 MB (most of it the model file, mapped from disk), until five minutes after the
last question.

## For developers

Building needs CMake and libclang (see README: *Development*). The dev bridge
(`npm run dev:browser`) uses the model at `$MINDBENCH_MODEL`; it never downloads
or removes it.

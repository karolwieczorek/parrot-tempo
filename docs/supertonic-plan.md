# Supertonic 3 as a second speech engine

Status: planned 2026-12-20, built and merged by 2026-12-29 for version 0.3.0. This is the plan as it was; the code is the reference. Kokoro stays; Supertonic 3 adds 24 languages. ZONOS3-Mini is a candidate for a third engine later.

## The model

- Weights: `supertone-oss-archive/supertonic-3` on Hugging Face (the original `Supertone/supertonic-3` still exists). The project is archived upstream (no more development since July 2026), so pin a commit hash and a SHA-256 per file.
- Files: `onnx/duration_predictor.onnx` (3.7 MB), `onnx/text_encoder.onnx` (36 MB), `onnx/vector_estimator.onnx` (257 MB), `onnx/vocoder.onnx` (101 MB), `onnx/unicode_indexer.json` (278 kB), `onnx/tts.json` (8 kB), `voice_styles/{F1..F5,M1..M5}.json` (about 290 kB each), `LICENSE`.
- Runtime: ONNX Runtime, the same `ort` we use (we are on 2.0.0-rc.15; upstream's Rust example uses rc.7).
- Reference code: <https://github.com/supertone-oss-archive/supertonic/tree/main/rust> (`src/helper.rs` holds the logic). Code is MIT; port it, keep attribution.
- Input is raw text, no phonemizer: NFKD, cleanup, wrap as `<{lang}>text</{lang}>`, map code points through `unicode_indexer.json`.
- Output 44.1 kHz mono. Upstream has a speed parameter and 8 denoising steps by default.
- Voices: 10 presets, each speaks every language. No cloning.
- Languages (31): en, ko, ja, ar, bg, cs, da, de, el, es, et, fi, fr, hi, hr, hu, id, it, lt, lv, nl, pl, pt, ro, ru, sk, sl, sv, tr, uk, vi. No Mandarin (Kokoro keeps it).
- License: BigScience OpenRAIL-M. Commercial use and redistribution allowed; users must get a copy of the license and be bound by its use restrictions (Attachment A).

## Decisions

- The engine is chosen per saved language by the user: each saved language stores an engine and a voice, picked from the installed engines that read it (for example Kokoro for Mandarin, Supertonic for Polish). There is no app-wide default engine. When only one installed engine reads a language, that one is used. Both engines can be loaded at the same time.
- Supertonic renders at 1.0 and other speeds are time-stretched (WSOLA), like Kokoro, so the planned instant speed change works for both.
- Use our own sentence splitter, not upstream's chunker.
- Text in angle brackets that looks like Supertonic's tags (`<laugh>`, `<en>`) must not reach the model as markup.
- License flow: Settings → Models → Supertonic 3 shows the official license (bundled in the app, from the pinned revision) → **Accept & Download** → model files and `LICENSE` download from Hugging Face → model available. The click is the acceptance; no acceptance record is stored. The installed model (with its `LICENSE` file) is the state.
  - The backend refuses to download a model that needs license acceptance unless the call says it was accepted. Onboarding never offers Supertonic.
  - Model files without `LICENSE` count as not installed. Deleting the model deletes `LICENSE`. A fresh download after a delete shows the dialog again; resuming or repairing an existing install does not.
  - The downloaded `LICENSE` is SHA-256 checked, so it matches the bundled text.
  - "View license" on the Models page and a credit line on About.
- Worker A's sample WAVs (for listening and speed checks only): English, Polish, German, Russian.
- Version bump and README update come after a working build.

## Work split

| Worker                 | Owns                                                                                                                                                                                                                      | Depends on                                                                        |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| A: engine              | `src-tauri/src/model_families/supertonic/**`, the language parameter on `SpeechEngine`, the `EngineType::Supertonic` variant and its family registration, engine slots in `managers/tts.rs` so both engines can be loaded | nothing                                                                           |
| B: catalog and license | Supertonic catalog entry in `managers/model.rs` (pinned URLs and SHA-256s), the "needs license" flag and backend refusal, bundled LICENSE, Models page dialog, View license, About credit, onboarding exclusion           | nothing (adds `EngineType::Supertonic` too if A has not landed; a one-line merge) |
| C: languages           | `languages.rs`, settings for saved languages (engine + voice per language), Languages page, tray Language menu, routing each text to its language's engine                                                                | A                                                                                 |

## How workers work

- Each worker runs in its own worktree and branch, commits there, never pushes, never merges.
- Shared build cache: set `CARGO_TARGET_DIR=D:\Projects\parrot-tempo\src-tauri\target` for every cargo command, so dependencies compile once. Cargo locks it; a build that waits for the lock is normal.
- Workers run `cargo check`, `cargo test`, clippy and small test binaries themselves.
- Workers do not run the app (`tauri dev`, `tauri build`): every copy shares one data folder and one dev port. Ask the plan master, who runs it from the branch and reports what it shows.
- Report to the plan master: what changed, test results, what is not done or not verified.

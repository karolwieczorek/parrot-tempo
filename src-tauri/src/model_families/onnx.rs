//! ONNX Runtime setup the model families share.

use std::path::Path;
use std::sync::OnceLock;

use ort::environment::Environment;
use ort::session::builder::{GraphOptimizationLevel, SessionBuilder};
use ort::session::Session;

/// The ONNX Runtime environment, created on first use. ONNX Runtime allows only
/// one per process, even after it's dropped, so it lives as long as the process
/// and every model load of every family reuses it.
pub fn environment() -> Result<&'static Environment, ort::Error> {
    static ENVIRONMENT: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENVIRONMENT
        .get_or_init(|| ort::init().build().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| ort::Error::new(e.clone()))
}

/// Creates a CPU session with ONNX Runtime's full graph optimizations.
pub fn cpu_session(onnx_path: &Path) -> Result<Session, ort::Error> {
    // Session builder methods return their builder inside the error, for
    // recovery; only the error itself is kept.
    Session::builder(environment()?)?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(without_builder)?
        .with_execution_providers([ort::ep::CPU::default().build()])
        .map_err(without_builder)?
        .commit_from_file(onnx_path)
}

fn without_builder(error: ort::Error<SessionBuilder>) -> ort::Error {
    error.into()
}

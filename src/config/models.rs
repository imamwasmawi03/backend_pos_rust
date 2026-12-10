use std::error::Error;
use std::path::PathBuf;

use ort::session::{builder::GraphOptimizationLevel, Session};

use crate::config::paths;
use crate::dtos::dto_spoof::AntiSpoofMeta;

const MODEL_DIR: &str = "public/models";
const SILENT_FACE_FILE: &str = "silent_face.onnx";
const ARCFACE_FILE: &str = "w600k_r50.onnx";
const SCRFD_FILE: &str = "det_10g.onnx";
const ANTI_SPOOF_FILE: &str = "AntiSpoofing_bin_1.5_128.onnx";

/// All ONNX sessions used by the face recognition features.
pub struct LoadedModels {
    pub ort_session: Session,
    pub arcface_session: Session,
    pub scrfd_session: Session,
    pub anti_spoof_session: Session,
    pub anti_spoof_meta: AntiSpoofMeta,
}

/// Path model yang tetap benar meski binary dijalankan dari `target/release`.
fn model_path(file: &str) -> PathBuf {
    paths::resolve(MODEL_DIR).join(file)
}

fn load_session(path: PathBuf) -> Result<Session, Box<dyn Error>> {
    let session = Session::builder()?
        .with_optimization_level(GraphOptimizationLevel::Level3)?
        .with_intra_threads(4)?
        .commit_from_file(&path)
        .map_err(|e| format!("gagal memuat model ONNX di {}: {e}", path.display()))?;

    Ok(session)
}

pub fn load_models() -> Result<LoadedModels, Box<dyn Error>> {
    // 0=verbose, 1=info, 2=warning, 3=error, 4=fatal
    // Consider raising this (e.g. "2") in production.
    std::env::set_var("ORT_LOGGING_LEVEL", "0");

    let anti_spoof_meta = AntiSpoofMeta {
        path: model_path(ANTI_SPOOF_FILE),
        h_input: 128,
        w_input: 128,
        scale: Some(1.5),
    };

    Ok(LoadedModels {
        ort_session: load_session(model_path(SILENT_FACE_FILE))?,
        arcface_session: load_session(model_path(ARCFACE_FILE))?,
        scrfd_session: load_session(model_path(SCRFD_FILE))?,
        anti_spoof_session: load_session(model_path(ANTI_SPOOF_FILE))?,
        anti_spoof_meta,
    })
}

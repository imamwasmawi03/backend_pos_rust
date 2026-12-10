use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AntiSpoofMeta {
    pub path: PathBuf,
    pub h_input: u32,
    pub w_input: u32,
    pub scale: Option<f32>,
}

impl AntiSpoofMeta {
    pub fn parse(path: PathBuf) -> Option<Self> {
        let stem = path.file_stem()?.to_str()?;
        let parts: Vec<&str> = stem.split('_').collect();
        if parts.len() < 3 {
            return None;
        }
        let h_input = parts[0].parse::<u32>().ok()?;
        let w_input = parts[1].parse::<u32>().ok()?;
        let scale = parts
            .iter()
            .find_map(|p| p.strip_prefix("scale").and_then(|s| s.parse::<f32>().ok()));
        Some(AntiSpoofMeta {
            path,
            h_input,
            w_input,
            scale,
        })
    }
}

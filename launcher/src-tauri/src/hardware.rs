use serde::Serialize;

pub(crate) use crate::platform::detect;
pub(crate) use detect as for_diagnostics;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub gpu: Option<String>,
    pub vendor_id: Option<u32>,
    pub vram_bytes: Option<usize>,
    pub logical_cores: usize,
    pub os: String,
    pub driver: Option<String>,
}

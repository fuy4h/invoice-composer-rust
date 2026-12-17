use crate::models::{CompositionMemory, DailyLog, Material};
use anyhow::Result;
use serde::{Deserialize, Serialize};

/// Payload exported from the legacy JS app's localStorage:
/// keys: `hoadon_materials_v2`, `hoadon_inventory_v1`, `hoadon_daily_logs_v1`, `hoadon_composition_memory_v1`
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LegacyBackupPayload {
    #[serde(default, alias = "hoadon_materials_v2")]
    pub materials: Vec<Material>,
    #[serde(default, alias = "hoadon_inventory_v1")]
    pub inventory: Vec<Material>,
    #[serde(default, alias = "hoadon_daily_logs_v1", alias = "dailyLogs")]
    pub daily_logs: Vec<DailyLog>,
    #[serde(default, alias = "hoadon_composition_memory_v1", alias = "compositionMemory")]
    pub composition_memory: Option<CompositionMemory>,
}

pub fn parse_legacy_backup_json(json_str: &str) -> Result<LegacyBackupPayload> {
    // Support either an object with legacy keys OR a plain JSON array of materials
    let trimmed = json_str.trim();
    if trimmed.starts_with('[') {
        let materials: Vec<Material> = serde_json::from_str(trimmed)?;
        return Ok(LegacyBackupPayload {
            materials,
            ..Default::default()
        });
    }
    let mut payload: LegacyBackupPayload = serde_json::from_str(trimmed)?;
    for m in payload.materials.iter_mut().chain(payload.inventory.iter_mut()) {
        if m.price_vnd == 0 && m.price > 0.0 {
            m.price_vnd = (m.price * 1000.0).round() as i64;
        }
        if m.price_vnd2 == 0 && m.price2 > 0.0 {
            m.price_vnd2 = (m.price2 * 1000.0).round() as i64;
        }
    }
    Ok(payload)
}

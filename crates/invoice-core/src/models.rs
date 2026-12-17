use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub id: String,
    #[serde(default)]
    pub code: String,
    pub name: String,
    #[serde(default, alias = "priceVND")]
    pub price_vnd: i64,
    #[serde(default)]
    pub price: f64,
    #[serde(default, alias = "priceVND2")]
    pub price_vnd2: i64,
    #[serde(default)]
    pub price2: f64,
    #[serde(default)]
    pub stock: i64,
    #[serde(default)]
    pub category: String,
    #[serde(default = "default_unit")]
    pub unit: String,
    #[serde(default)]
    pub created_at: i64,
}

fn default_unit() -> String {
    "cái".to_string()
}

impl Material {
    pub fn effective_primary_vnd(&self) -> i64 {
        if self.price_vnd > 0 {
            self.price_vnd
        } else {
            self.price_vnd2
        }
    }

    pub fn infer_category(price_k: f64) -> String {
        if price_k <= 5.0 {
            "tiny".to_string()
        } else if price_k <= 20.0 {
            "small".to_string()
        } else if price_k <= 80.0 {
            "medium".to_string()
        } else {
            "large".to_string()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceSettings {
    #[serde(default = "default_max_qty")]
    pub max_qty_per_item: i64,
    #[serde(default = "default_max_types")]
    pub max_types_per_invoice: i64,
    #[serde(default = "default_stock_warn")]
    pub stock_warn_threshold: i64,
    #[serde(default)]
    pub tolerance: i64,
    #[serde(default = "default_cooldown")]
    pub invoice_cooldown: i64,
    #[serde(default = "default_mode")]
    pub mode: String,
}

fn default_max_qty() -> i64 {
    7
}
fn default_max_types() -> i64 {
    5
}
fn default_stock_warn() -> i64 {
    100
}
fn default_cooldown() -> i64 {
    4
}
fn default_mode() -> String {
    "exact".to_string()
}

impl Default for InvoiceSettings {
    fn default() -> Self {
        Self {
            max_qty_per_item: 7,
            max_types_per_invoice: 5,
            stock_warn_threshold: 100,
            tolerance: 0,
            invoice_cooldown: 4,
            mode: "exact".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatternEntry {
    pub sig: String,
    #[serde(default = "default_one")]
    pub count: i64,
    #[serde(default)]
    pub last_used_at: i64,
}

fn default_one() -> i64 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CompositionMemory {
    #[serde(default)]
    pub patterns_by_target: HashMap<String, Vec<PatternEntry>>,
    #[serde(default)]
    pub reroll_away_counts: HashMap<String, i64>,
    #[serde(default)]
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HistoryContext {
    #[serde(default)]
    pub last_used: HashMap<String, usize>,
    #[serde(default)]
    pub usage_counts: HashMap<String, i64>,
    #[serde(default)]
    pub qty_used_counts: HashMap<String, i64>,
    #[serde(default)]
    pub last_qty_used: HashMap<String, i64>,
    #[serde(default)]
    pub daily_used_counts: HashMap<String, i64>,
    #[serde(default)]
    pub reroll_away_counts: HashMap<String, i64>,
    #[serde(default)]
    pub patterns_by_target: HashMap<String, Vec<PatternEntry>>,
    #[serde(default)]
    pub current_index: usize,
    #[serde(default = "default_cooldown")]
    pub cooldown: i64,
    #[serde(default)]
    pub bulk_single_count: usize,
    #[serde(default)]
    pub last_was_bulk_single: bool,
    #[serde(default)]
    pub multi_combo_count: usize,
    #[serde(default)]
    pub single_item_streak: usize,
    #[serde(default)]
    pub is_gop_don: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceItem {
    pub mat: Material,
    pub qty: i64,
    #[serde(alias = "unitPriceVND")]
    pub unit_price_vnd: i64,
    pub unit_price_k: f64,
    #[serde(alias = "subtotalVND")]
    pub subtotal_vnd: i64,
    pub subtotal_k: f64,
    #[serde(alias = "deltaVND")]
    pub delta_vnd: i64,
    pub is_adjusted: bool,
    pub price_source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockWarning {
    pub level: String,
    pub mat: Material,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplacementSuggestion {
    pub original_id: String,
    pub original_name: String,
    pub replacement: Material,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GopDonLineResult {
    pub sub_target: f64,
    pub result: InvoiceResult,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceResult {
    pub success: bool,
    pub partial: bool,
    pub items: Vec<InvoiceItem>,
    pub total: f64,
    pub diff: f64,
    pub message: String,
    pub warnings: Vec<StockWarning>,
    #[serde(default)]
    pub replacements: Vec<ReplacementSuggestion>,
    #[serde(default)]
    pub exhausted_all_rerolls: bool,
    #[serde(default)]
    pub is_gop_don: bool,
    #[serde(default)]
    pub sub_targets: Vec<f64>,
    #[serde(default)]
    pub line_results: Vec<GopDonLineResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchComposeRequest {
    #[serde(default)]
    pub targets: Vec<f64>,
    #[serde(default)]
    pub is_gop_don: bool,
    #[serde(default)]
    pub gop_don_groups: Vec<Vec<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchComposeResponse {
    pub results: Vec<InvoiceResult>,
    pub updated_materials: Vec<Material>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RerollRequest {
    pub target: f64,
    #[serde(default)]
    pub exclude_mat_ids: Vec<String>,
    #[serde(default)]
    pub exclude_signatures: Vec<String>,
    #[serde(default)]
    pub current_index: usize,
    #[serde(default)]
    pub is_gop_don: bool,
    #[serde(default)]
    pub neighbor_last_used: HashMap<String, usize>,
    #[serde(default)]
    pub neighbor_usage_counts: HashMap<String, i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyLog {
    pub id: Option<i64>,
    pub date: String,
    pub results: Vec<InvoiceResult>,
    pub used_qtys: HashMap<String, i64>,
    pub timestamp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStateSnapshot {
    pub materials: Vec<Material>,
    pub inventory: Vec<Material>,
    pub daily_logs: Vec<DailyLog>,
    pub settings: InvoiceSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrTransactionItem {
    pub time: String,
    pub amount: f64,
    pub raw_amount: i64,
    pub image_name: String,
    pub confidence: f32,
    #[serde(default)]
    pub missing_time: bool,
    #[serde(default)]
    pub anchor_time: String,
    pub warning: bool,
    pub warning_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrResult {
    pub amounts_in_order: Vec<f64>,
    pub warnings: Vec<String>,
    pub total_transactions: usize,
    pub items: Vec<OcrTransactionItem>,
}

/// Format voucher codes with a leading '0' after prefix (e.g. "6000" + idx=0 -> "BH06000").
pub fn format_voucher_code(prefix: &str, raw_input: &str, default_num: i64, idx: usize) -> String {
    let trimmed = raw_input.trim();
    let clean_digits: String = trimmed.chars().skip_while(|c| !c.is_ascii_digit()).collect();
    let base_num = clean_digits
        .parse::<i64>()
        .ok()
        .filter(|&n| n > 0)
        .unwrap_or(default_num);
    let current_num = base_num + idx as i64;
    let num_str = current_num.to_string();
    let zero_padded = if num_str.starts_with('0') {
        num_str.clone()
    } else {
        format!("0{num_str}")
    };
    if clean_digits.starts_with("00") {
        let target_len = clean_digits.len().max(zero_padded.len());
        return format!("{prefix}{num_str:0>width$}", width = target_len);
    }
    format!("{prefix}{zero_padded}")
}

#[cfg(test)]
mod voucher_tests {
    use super::format_voucher_code;

    #[test]
    fn test_format_voucher_code() {
        assert_eq!(format_voucher_code("BH", "6000", 6001, 0), "BH06000");
        assert_eq!(format_voucher_code("BH", "6000", 6001, 1), "BH06001");
        assert_eq!(format_voucher_code("XK", "XK6000", 6001, 0), "XK06000");
        assert_eq!(format_voucher_code("XK", "006000", 6001, 2), "XK006002");
        assert_eq!(format_voucher_code("BH", "", 6001, 0), "BH06001");
    }
}

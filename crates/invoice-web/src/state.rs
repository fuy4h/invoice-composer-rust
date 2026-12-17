use std::collections::{HashMap, HashSet};

use invoice_core::{DailyLog, InvoiceResult, InvoiceSettings, Material, OcrResult};
use leptos::*;
use serde::{Deserialize, Serialize};
use web_sys::{File, Url};

use crate::api;

const DRAFT_STORAGE_KEY: &str = "hoadon_rust_draft_v1";

#[derive(Clone)]
pub struct Toast {
    pub id: u32,
    pub kind: &'static str,
    pub msg: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct InvoiceRowInput {
    pub id: u32,
    pub time: String,
    pub amount: String,
    pub image_name: String,
    #[serde(default)]
    pub missing_time: bool,
    #[serde(default)]
    pub anchor_time: String,
    #[serde(default)]
    pub warning: bool,
    #[serde(default)]
    pub warning_note: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct DraftState {
    pub rows: Vec<InvoiceRowInput>,
    #[serde(default)]
    pub is_gop_don: bool,
    #[serde(default)]
    pub ngay_chung_tu: String,
    #[serde(default)]
    pub so_chung_tu: String,
    #[serde(default)]
    pub so_phieu_xuat: String,
}

pub fn today_ddmmyyyy() -> String {
    let d = js_sys::Date::new_0();
    let day = d.get_date();
    let month = d.get_month() + 1;
    let year = d.get_full_year();
    format!("{day:02}/{month:02}/{year}")
}

pub fn format_amount_k(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        let rounded = (v * 100.0).round() / 100.0;
        format!("{rounded}")
    }
}

pub fn parse_single_amount_k(raw: &str) -> Option<f64> {
    let mut s: String = raw
        .trim()
        .trim_end_matches('k')
        .trim_end_matches('K')
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    if s.is_empty() {
        return None;
    }
    let dot_count = s.matches('.').count();
    let comma_count = s.matches(',').count();
    if dot_count > 1 {
        s = s.replace('.', "");
    }
    if comma_count > 1 {
        s = s.replace(',', "");
    }
    s = s.replace(',', ".");
    let val = s.parse::<f64>().ok()?;
    if val <= 0.0 || val.is_nan() {
        return None;
    }
    if val >= 100_000.0 {
        Some(val / 1000.0)
    } else {
        Some(val)
    }
}

pub fn normalize_amount_str(raw: &str) -> String {
    if let Some(v) = parse_single_amount_k(raw) {
        return format_amount_k(v);
    }
    raw.trim()
        .trim_end_matches('k')
        .trim_end_matches('K')
        .trim()
        .to_string()
}

pub fn parse_amounts_list(raw: &str) -> Vec<f64> {
    raw.split(|c: char| c == ',' || c == '\n' || c == ';' || c.is_whitespace())
        .filter_map(parse_single_amount_k)
        .collect()
}

pub fn parse_gop_don_row(raw: &str) -> Vec<f64> {
    parse_amounts_list(raw)
}

pub fn confirm_action(msg: &str) -> bool {
    web_sys::window()
        .and_then(|w| w.confirm_with_message(msg).ok())
        .unwrap_or(false)
}

pub fn is_ocr_source(image_name: &str) -> bool {
    !image_name.is_empty()
        && image_name != "Mẫu"
        && image_name != "Thủ công"
        && image_name != "Dán nhanh"
}

pub fn sort_invoice_rows(rows: &mut Vec<InvoiceRowInput>) {
    let mut indexed: Vec<(usize, InvoiceRowInput)> =
        std::mem::take(rows).into_iter().enumerate().collect();
    indexed.sort_by(|(idx_a, a), (idx_b, b)| {
        let ta = if !a.anchor_time.trim().is_empty() {
            a.anchor_time.trim()
        } else if !a.time.trim().is_empty() {
            a.time.trim()
        } else {
            "99:99"
        };
        let tb = if !b.anchor_time.trim().is_empty() {
            b.anchor_time.trim()
        } else if !b.time.trim().is_empty() {
            b.time.trim()
        } else {
            "99:99"
        };
        let ma = if a.missing_time || (a.time.trim().is_empty() && is_ocr_source(&a.image_name)) {
            0u8
        } else {
            1u8
        };
        let mb = if b.missing_time || (b.time.trim().is_empty() && is_ocr_source(&b.image_name)) {
            0u8
        } else {
            1u8
        };
        ta.cmp(tb).then(ma.cmp(&mb)).then(idx_a.cmp(idx_b))
    });
    *rows = indexed.into_iter().map(|(_, r)| r).collect();
}

pub fn recheck_row_warnings(rows: &mut [InvoiceRowInput]) -> Vec<String> {
    let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();
    let mut amount_counts: HashMap<String, usize> = HashMap::new();

    for r in rows.iter() {
        let amt = normalize_amount_str(&r.amount);
        let time = r.time.trim().to_string();
        if !amt.is_empty() {
            *amount_counts.entry(amt.clone()).or_insert(0) += 1;
            if !r.missing_time && !time.is_empty() {
                *pair_counts.entry((time, amt)).or_insert(0) += 1;
            }
        }
    }

    let mut warnings: Vec<String> = Vec::new();
    let mut warned_pairs: HashSet<(String, String)> = HashSet::new();
    let mut warned_missing_amounts: HashSet<String> = HashSet::new();

    for r in rows.iter_mut() {
        let amt = normalize_amount_str(&r.amount);
        let time = r.time.trim().to_string();
        let is_missing = r.missing_time || (time.is_empty() && is_ocr_source(&r.image_name));

        if is_missing && !amt.is_empty() {
            let amt_count = amount_counts.get(&amt).copied().unwrap_or(0);
            if amt_count > 1 {
                r.warning = true;
                r.warning_note = format!(
                    "Hóa đơn thiếu giờ ({}k) trùng tiền với {} hóa đơn khác — kiểm tra ảnh trước tránh trùng!",
                    amt,
                    amt_count - 1
                );
                if warned_missing_amounts.insert(amt.clone()) {
                    warnings.push(format!(
                        "Hóa đơn thiếu giờ mệnh giá {}k bị trùng tiền với hóa đơn khác (tổng {} lần)",
                        amt, amt_count
                    ));
                }
            } else {
                r.warning = false;
                r.warning_note.clear();
            }
            continue;
        }

        if !time.is_empty() && !amt.is_empty() {
            let key = (time.clone(), amt.clone());
            let count = pair_counts.get(&key).copied().unwrap_or(0);
            if count > 1 {
                r.warning = true;
                r.warning_note = format!(
                    "Có {} hóa đơn trùng thời gian ({}) và trùng mệnh giá ({}k)",
                    count, time, amt
                );
                if warned_pairs.insert(key) {
                    warnings.push(format!(
                        "Có {} hóa đơn trùng thời gian ({}) và trùng mệnh giá ({}k)",
                        count, time, amt
                    ));
                }
            } else {
                r.warning = false;
                r.warning_note.clear();
            }
        } else {
            r.warning = false;
            r.warning_note.clear();
        }
    }

    warnings
}

pub fn build_neighbor_context(
    all_results: &[InvoiceResult],
    current_idx: usize,
) -> (HashMap<String, usize>, HashMap<String, i64>) {
    let mut last_used: HashMap<String, usize> = HashMap::new();
    let mut usage_counts: HashMap<String, i64> = HashMap::new();

    for (i, res) in all_results.iter().enumerate() {
        if i == current_idx {
            continue;
        }
        for it in &res.items {
            let id = &it.mat.id;
            *usage_counts.entry(id.clone()).or_insert(0) += 1;
            let update_closest = match last_used.get(id) {
                None => true,
                Some(&prev) => {
                    (current_idx as isize - i as isize).abs()
                        < (current_idx as isize - prev as isize).abs()
                }
            };
            if update_closest {
                last_used.insert(id.clone(), i);
            }
        }
    }

    (last_used, usage_counts)
}

pub fn default_seed_rows() -> Vec<InvoiceRowInput> {
    [
        ("06:26", "190"),
        ("07:00", "33"),
        ("07:00", "10"),
        ("07:08", "78"),
        ("07:10", "95"),
        ("07:13", "42"),
        ("07:47", "28"),
    ]
    .iter()
    .enumerate()
    .map(|(idx, (t, a))| InvoiceRowInput {
        id: (idx + 1) as u32,
        time: (*t).to_string(),
        amount: (*a).to_string(),
        image_name: "Mẫu".to_string(),
        missing_time: false,
        anchor_time: (*t).to_string(),
        warning: false,
        warning_note: String::new(),
    })
    .collect()
}

pub fn save_draft_to_storage(draft: &DraftState) {
    if let Ok(Some(storage)) = web_sys::window()
        .ok_or(())
        .and_then(|w| w.local_storage().map_err(|_| ()))
    {
        if let Ok(json) = serde_json::to_string(draft) {
            let _ = storage.set_item(DRAFT_STORAGE_KEY, &json);
        }
    }
}

pub fn load_draft_from_storage() -> Option<DraftState> {
    let storage = web_sys::window()?.local_storage().ok()??;
    let json = storage.get_item(DRAFT_STORAGE_KEY).ok()??;
    serde_json::from_str::<DraftState>(&json).ok()
}

#[derive(Clone, Copy)]
pub struct AppCtx {
    pub active_page: ReadSignal<String>,
    pub set_active_page: WriteSignal<String>,
    pub sidebar_tab: ReadSignal<String>,
    pub set_sidebar_tab: WriteSignal<String>,

    pub materials: ReadSignal<Vec<Material>>,
    pub set_materials: WriteSignal<Vec<Material>>,
    pub inventory: ReadSignal<Vec<Material>>,
    pub set_inventory: WriteSignal<Vec<Material>>,
    pub daily_logs: ReadSignal<Vec<DailyLog>>,
    pub set_daily_logs: WriteSignal<Vec<DailyLog>>,
    pub settings: ReadSignal<InvoiceSettings>,
    pub set_settings: WriteSignal<InvoiceSettings>,
    pub results: ReadSignal<Vec<InvoiceResult>>,
    pub set_results: WriteSignal<Vec<InvoiceResult>>,
    pub composed_targets: ReadSignal<Vec<f64>>,
    pub set_composed_targets: WriteSignal<Vec<f64>>,
    pub composed_times: ReadSignal<Vec<String>>,
    pub set_composed_times: WriteSignal<Vec<String>>,

    pub ngay_chung_tu: ReadSignal<String>,
    pub set_ngay_chung_tu: WriteSignal<String>,
    pub so_chung_tu: ReadSignal<String>,
    pub set_so_chung_tu: WriteSignal<String>,
    pub so_phieu_xuat: ReadSignal<String>,
    pub set_so_phieu_xuat: WriteSignal<String>,

    pub invoice_rows: ReadSignal<Vec<InvoiceRowInput>>,
    pub set_invoice_rows: WriteSignal<Vec<InvoiceRowInput>>,
    pub next_row_id: ReadSignal<u32>,
    pub set_next_row_id: WriteSignal<u32>,
    pub is_gop_don: ReadSignal<bool>,
    pub set_is_gop_don: WriteSignal<bool>,
    pub is_composing: ReadSignal<bool>,
    pub set_is_composing: WriteSignal<bool>,

    pub is_ocr_loading: ReadSignal<bool>,
    pub set_is_ocr_loading: WriteSignal<bool>,
    pub ocr_info: ReadSignal<Option<OcrResult>>,
    pub set_ocr_info: WriteSignal<Option<OcrResult>>,
    pub ocr_warnings: ReadSignal<Vec<String>>,
    pub set_ocr_warnings: WriteSignal<Vec<String>>,
    pub ocr_banner_open: ReadSignal<bool>,
    pub set_ocr_banner_open: WriteSignal<bool>,
    pub ocr_previews: ReadSignal<Vec<(String, String)>>,
    pub set_ocr_previews: WriteSignal<Vec<(String, String)>>,

    pub seen_signatures: ReadSignal<HashMap<String, Vec<String>>>,
    pub set_seen_signatures: WriteSignal<HashMap<String, Vec<String>>>,

    pub toasts: ReadSignal<Vec<Toast>>,
    pub set_toasts: WriteSignal<Vec<Toast>>,
    pub toast_seq: ReadSignal<u32>,
    pub set_toast_seq: WriteSignal<u32>,
}

impl AppCtx {
    pub fn push_toast(&self, kind: &'static str, msg: String) {
        let id = self.toast_seq.get_untracked() + 1;
        self.set_toast_seq.set(id);
        let set_toasts = self.set_toasts;
        set_toasts.update(|list| list.push(Toast { id, kind, msg }));
        set_timeout(
            move || {
                set_toasts.update(|list| list.retain(|t| t.id != id));
            },
            std::time::Duration::from_millis(3800),
        );
    }

    pub fn reload_state(&self) {
        let ctx = *self;
        spawn_local(async move {
            match api::fetch_state().await {
                Ok(snap) => {
                    ctx.set_materials.set(snap.materials);
                    ctx.set_inventory.set(snap.inventory);
                    ctx.set_daily_logs.set(snap.daily_logs);
                    ctx.set_settings.set(snap.settings);
                }
                Err(e) => ctx.push_toast("error", format!("Lỗi tải dữ liệu: {e}")),
            }
        });
    }

    pub fn add_empty_row(&self) {
        let id = self.next_row_id.get_untracked() + 1;
        self.set_next_row_id.set(id);
        self.set_invoice_rows.update(|rows| {
            rows.push(InvoiceRowInput {
                id,
                time: String::new(),
                amount: String::new(),
                image_name: "Thủ công".to_string(),
                missing_time: false,
                anchor_time: String::new(),
                warning: false,
                warning_note: String::new(),
            });
        });
    }

    pub fn move_row_by_delta(&self, row_id: u32, delta: isize) {
        let mut next_warnings = Vec::new();
        self.set_invoice_rows.update(|list| {
            if let Some(idx) = list.iter().position(|r| r.id == row_id) {
                let target = idx as isize + delta;
                if target >= 0 && (target as usize) < list.len() {
                    list.swap(idx, target as usize);
                }
            }
            next_warnings = recheck_row_warnings(list);
        });
        self.set_ocr_warnings.set(next_warnings);
    }

    pub fn process_ocr_files(&self, vec_files: Vec<File>) {
        if vec_files.is_empty() {
            return;
        }
        let ctx = *self;
        let mut new_previews: Vec<(String, String)> = Vec::new();
        for f in &vec_files {
            if let Ok(url) = Url::create_object_url_with_blob(f) {
                new_previews.push((f.name(), url));
            }
        }
        if !new_previews.is_empty() {
            ctx.set_ocr_previews.update(|list| list.extend(new_previews));
        }

        ctx.set_is_ocr_loading.set(true);
        ctx.set_ocr_banner_open.set(true);
        spawn_local(async move {
            match api::ocr_images(vec_files).await {
                Ok(ocr) => {
                    let gop = ctx.is_gop_don.get_untracked();
                    let count = ocr.total_transactions;

                    if ocr.items.is_empty() {
                        ctx.push_toast(
                            "warning",
                            "Không đọc được giao dịch TIỀN VÀO (+... VND) nào trong ảnh đã chọn."
                                .to_string(),
                        );
                    } else if gop {
                        // Ở chế độ Gộp Đơn: điền dãy mệnh giá cách nhau bằng dấu cách vào 1 dòng
                        let line_str = ocr
                            .amounts_in_order
                            .iter()
                            .map(|v| format_amount_k(*v))
                            .collect::<Vec<_>>()
                            .join(" ");
                        let first_time = ocr
                            .items
                            .iter()
                            .find(|it| !it.time.is_empty())
                            .map(|it| it.time.as_str())
                            .unwrap_or("");
                        let last_time = ocr
                            .items
                            .iter()
                            .rev()
                            .find(|it| !it.time.is_empty())
                            .map(|it| it.time.as_str())
                            .unwrap_or("");
                        let time_range = if !first_time.is_empty() && !last_time.is_empty() {
                            format!("{first_time}→{last_time}")
                        } else {
                            String::new()
                        };
                        let id = ctx.next_row_id.get_untracked() + 1;
                        ctx.set_next_row_id.set(id);
                        let row = InvoiceRowInput {
                            id,
                            time: time_range,
                            amount: line_str,
                            image_name: ocr
                                .items
                                .first()
                                .map(|i| i.image_name.clone())
                                .unwrap_or_else(|| "OCR".to_string()),
                            missing_time: false,
                            anchor_time: String::new(),
                            warning: !ocr.warnings.is_empty(),
                            warning_note: ocr.warnings.join("; "),
                        };
                        ctx.set_invoice_rows.update(|rows| {
                            let is_only_seed_or_empty = rows.is_empty()
                                || rows.iter().all(|r| {
                                    r.image_name == "Mẫu"
                                        || (r.amount.trim().is_empty() && r.time.trim().is_empty())
                                });
                            if is_only_seed_or_empty {
                                *rows = vec![row];
                            } else {
                                rows.push(row);
                            }
                        });
                        ctx.set_ocr_warnings.set(ocr.warnings.clone());
                        let has_warns = !ocr.warnings.is_empty();
                        let warn_text = ocr.warnings.join(" | ");
                        ctx.set_ocr_info.set(Some(ocr));
                        if has_warns {
                            ctx.push_toast(
                                "warning",
                                format!("Đã đọc {count} mệnh giá gộp (Có cảnh báo): {warn_text}"),
                            );
                        } else {
                            ctx.push_toast(
                                "success",
                                format!("OCR đọc được {count} mệnh giá vào 1 hóa đơn gộp!"),
                            );
                        }
                    } else {
                        let mut seq = ctx.next_row_id.get_untracked();
                        let incoming: Vec<InvoiceRowInput> = ocr
                            .items
                            .iter()
                            .map(|it| {
                                seq += 1;
                                let is_missing = it.missing_time || it.time.trim().is_empty();
                                InvoiceRowInput {
                                    id: seq,
                                    time: it.time.clone(),
                                    amount: format_amount_k(it.amount),
                                    image_name: it.image_name.clone(),
                                    missing_time: is_missing,
                                    anchor_time: it.anchor_time.clone(),
                                    warning: it.warning,
                                    warning_note: it.warning_note.clone(),
                                }
                            })
                            .collect();
                        ctx.set_next_row_id.set(seq);
                        let incoming_missing = incoming.iter().filter(|r| r.missing_time).count();
                        let mut combined_warnings = Vec::new();
                        ctx.set_invoice_rows.update(|rows| {
                            let is_only_seed_or_empty = rows.is_empty()
                                || rows.iter().all(|r| {
                                    r.image_name == "Mẫu"
                                        || (r.amount.trim().is_empty() && r.time.trim().is_empty())
                                });
                            if is_only_seed_or_empty {
                                *rows = incoming;
                            } else {
                                rows.extend(incoming);
                            }
                            sort_invoice_rows(rows);
                            combined_warnings = recheck_row_warnings(rows);
                        });
                        ctx.set_ocr_warnings.set(combined_warnings.clone());
                        ctx.set_ocr_info.set(Some(ocr));

                        if !combined_warnings.is_empty() {
                            ctx.push_toast(
                                "warning",
                                format!(
                                    "Đã đọc {count} hóa đơn (Có cảnh báo trùng!): {}",
                                    combined_warnings.join(" | ")
                                ),
                            );
                        } else if incoming_missing > 0 {
                            ctx.push_toast(
                                "success",
                                format!(
                                    "OCR đọc được {count} giao dịch (gồm {incoming_missing} giao dịch thiếu giờ)!"
                                ),
                            );
                        } else {
                            ctx.push_toast("success", format!("OCR đọc được {count} giao dịch!"));
                        }
                    }
                }
                Err(e) => ctx.push_toast("error", format!("Lỗi OCR: {e}")),
            }
            ctx.set_is_ocr_loading.set(false);
        });
    }

    pub fn run_compose(&self) {
        let ctx = *self;
        let rows = ctx.invoice_rows.get_untracked();
        let gop = ctx.is_gop_don.get_untracked();

        let mut targets = Vec::new();
        let mut gop_groups: Vec<Vec<f64>> = Vec::new();
        let mut times = Vec::new();

        if gop {
            for r in rows {
                let subs = parse_gop_don_row(&r.amount);
                if !subs.is_empty() {
                    let sum: f64 = subs.iter().sum();
                    targets.push(sum);
                    gop_groups.push(subs);
                    times.push(if r.time.trim().is_empty() && r.missing_time {
                        "Thiếu giờ".to_string()
                    } else {
                        r.time.clone()
                    });
                }
            }
            if gop_groups.is_empty() {
                ctx.push_toast(
                    "warning",
                    "Vui lòng nhập ít nhất 1 dòng mệnh giá gộp (VD: 122 62 20)".to_string(),
                );
                return;
            }
        } else {
            for r in rows {
                if let Some(val) = parse_single_amount_k(&r.amount) {
                    targets.push(val);
                    times.push(if r.time.trim().is_empty() && r.missing_time {
                        "Thiếu giờ".to_string()
                    } else {
                        r.time.clone()
                    });
                }
            }
            if targets.is_empty() {
                ctx.push_toast(
                    "warning",
                    "Vui lòng nhập ít nhất 1 hóa đơn có mệnh giá > 0".to_string(),
                );
                return;
            }
        }

        let stored_targets = targets.clone();
        ctx.set_seen_signatures.set(HashMap::new());
        ctx.set_is_composing.set(true);
        spawn_local(async move {
            match api::compose_batch(targets, gop, gop_groups).await {
                Ok(resp) => {
                    let ok_count = resp.results.iter().filter(|r| r.success).count();
                    let total = resp.results.len();
                    ctx.set_composed_targets.set(stored_targets);
                    ctx.set_composed_times.set(times);
                    ctx.set_results.set(resp.results);
                    ctx.push_toast("success", format!("Đã ghép xong {ok_count}/{total} hóa đơn!"));
                }
                Err(e) => ctx.push_toast("error", format!("Lỗi ghép hóa đơn: {e}")),
            }
            ctx.set_is_composing.set(false);
        });
    }
}

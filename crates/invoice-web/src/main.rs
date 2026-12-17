mod api;

use std::collections::{HashMap, HashSet};
use invoice_core::{
    format_vnd_number, format_voucher_code, get_combo_signature, DailyLog, InvoiceResult,
    InvoiceSettings, Material, OcrResult, RerollRequest,
};
use leptos::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{
    ClipboardEvent, DragEvent, Element, File, HtmlElement, HtmlInputElement, KeyboardEvent,
    MouseEvent, Url,
};

#[derive(Clone)]
struct Toast {
    id: u32,
    kind: &'static str,
    msg: String,
}

#[derive(Clone, PartialEq)]
struct InvoiceRowInput {
    id: u32,
    time: String,
    amount: String,
    image_name: String,
    missing_time: bool,
    anchor_time: String,
    warning: bool,
    warning_note: String,
}

fn is_ocr_source(image_name: &str) -> bool {
    !image_name.is_empty()
        && image_name != "Mẫu"
        && image_name != "Thủ công"
        && image_name != "Dán nhanh"
}

fn today_ddmmyyyy() -> String {
    let d = js_sys::Date::new_0();
    let day = d.get_date();
    let month = d.get_month() + 1;
    let year = d.get_full_year();
    format!("{day:02}/{month:02}/{year}")
}

fn format_amount_k(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v}")
    }
}

fn parse_amounts_list(raw: &str) -> Vec<f64> {
    raw.split(|c: char| c == ',' || c == '\n' || c == ';' || c == ' ')
        .filter_map(|s| {
            let t = s.trim().trim_end_matches('k').trim_end_matches('K');
            if t.is_empty() {
                None
            } else {
                t.parse::<f64>().ok().filter(|&v| v > 0.0)
            }
        })
        .collect()
}

fn confirm_action(msg: &str) -> bool {
    web_sys::window()
        .and_then(|w| w.confirm_with_message(msg).ok())
        .unwrap_or(false)
}

fn normalize_amount_str(raw: &str) -> String {
    let t = raw.trim().trim_end_matches('k').trim_end_matches('K').trim();
    if let Ok(v) = t.parse::<f64>() {
        if v >= 100_000.0 {
            return format_amount_k(v / 1000.0);
        }
        if v > 0.0 {
            return format_amount_k(v);
        }
    }
    t.to_string()
}

fn sort_invoice_rows(rows: &mut Vec<InvoiceRowInput>) {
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

fn recheck_row_warnings(rows: &mut [InvoiceRowInput]) -> Vec<String> {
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

fn default_seed_rows() -> Vec<InvoiceRowInput> {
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

#[component]
fn App() -> impl IntoView {
    let (is_light, set_is_light) = create_signal(false);
    let (active_page, set_active_page) = create_signal("main".to_string());
    let (sidebar_tab, set_sidebar_tab) = create_signal("materials".to_string());

    let (materials, set_materials) = create_signal::<Vec<Material>>(Vec::new());
    let (inventory, set_inventory) = create_signal::<Vec<Material>>(Vec::new());
    let (daily_logs, set_daily_logs) = create_signal::<Vec<DailyLog>>(Vec::new());
    let (settings, set_settings) = create_signal(InvoiceSettings::default());
    let (results, set_results) = create_signal::<Vec<InvoiceResult>>(Vec::new());
    let (composed_times, set_composed_times) = create_signal::<Vec<String>>(Vec::new());

    // Voucher codes & Date
    let (ngay_chung_tu, set_ngay_chung_tu) = create_signal(today_ddmmyyyy());
    let (so_chung_tu, set_so_chung_tu) = create_signal("6001".to_string());
    let (so_phieu_xuat, set_so_phieu_xuat) = create_signal("6001".to_string());

    // Structured Invoice Rows (Giờ + Mệnh giá) + Quick paste
    let (invoice_rows, set_invoice_rows) = create_signal(default_seed_rows());
    let (next_row_id, set_next_row_id) = create_signal(100u32);
    let (quick_paste, set_quick_paste) = create_signal(String::new());

    let (is_gop_don, set_is_gop_don) = create_signal(false);
    let (is_composing, set_is_composing) = create_signal(false);
    let (is_ocr_loading, set_is_ocr_loading) = create_signal(false);
    let (ocr_info, set_ocr_info) = create_signal::<Option<OcrResult>>(None);
    let (ocr_warnings, set_ocr_warnings) = create_signal::<Vec<String>>(Vec::new());
    let (ocr_banner_open, set_ocr_banner_open) = create_signal(false);
    let (ocr_previews, set_ocr_previews) = create_signal::<Vec<(String, String)>>(Vec::new());
    let (dragged_row_id, set_dragged_row_id) = create_signal::<Option<u32>>(None);
    let (drag_over_info, set_drag_over_info) = create_signal::<Option<(u32, bool)>>(None);
    let (seen_signatures, set_seen_signatures) =
        create_signal::<HashMap<usize, Vec<String>>>(HashMap::new());
    let (inv_subtab, set_inv_subtab) = create_signal("stock".to_string());
    let (inv_filter, set_inv_filter) = create_signal(String::new());
    let (inv_sort, set_inv_sort) = create_signal("name".to_string());
    let (expanded_log_ts, set_expanded_log_ts) = create_signal::<Option<i64>>(None);

    let (new_name, set_new_name) = create_signal(String::new());
    let (new_price_k, set_new_price_k) = create_signal(String::new());
    let (new_stock, set_new_stock) = create_signal("100".to_string());
    let (new_unit, set_new_unit) = create_signal("cái".to_string());

    let (mat_filter, set_mat_filter) = create_signal(String::new());
    let (mat_sort, set_mat_sort) = create_signal("price-asc".to_string());

    let (bulk_text, set_bulk_text) = create_signal(String::new());
    let (legacy_json, set_legacy_json) = create_signal(String::new());

    let (toasts, set_toasts) = create_signal::<Vec<Toast>>(Vec::new());
    let (toast_seq, set_toast_seq) = create_signal(0u32);

    let push_toast = move |kind: &'static str, msg: String| {
        let id = toast_seq.get_untracked() + 1;
        set_toast_seq.set(id);
        set_toasts.update(|list| list.push(Toast { id, kind, msg }));
        set_timeout(
            move || {
                set_toasts.update(|list| list.retain(|t| t.id != id));
            },
            std::time::Duration::from_millis(3800),
        );
    };

    let toggle_theme = move |_| {
        let next = !is_light.get_untracked();
        set_is_light.set(next);
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if let Some(el) = doc.document_element() {
                if next {
                    let _ = el.set_attribute("data-theme", "light");
                } else {
                    let _ = el.remove_attribute("data-theme");
                }
            }
        }
    };

    let reload_state = move || {
        spawn_local(async move {
            match api::fetch_state().await {
                Ok(snap) => {
                    set_materials.set(snap.materials);
                    set_inventory.set(snap.inventory);
                    set_daily_logs.set(snap.daily_logs);
                    set_settings.set(snap.settings);
                }
                Err(e) => push_toast("error", format!("Lỗi tải dữ liệu: {e}")),
            }
        });
    };

    create_effect(move |_| {
        reload_state();
    });

    let filtered_materials = create_memo(move |_| {
        let q = mat_filter.get().to_lowercase();
        let sort_by = mat_sort.get();
        let mut list: Vec<Material> = materials
            .get()
            .into_iter()
            .filter(|m| {
                q.is_empty()
                    || m.name.to_lowercase().contains(&q)
                    || m.code.to_lowercase().contains(&q)
            })
            .collect();

        match sort_by.as_str() {
            "price-desc" => list.sort_by(|a, b| b.effective_primary_vnd().cmp(&a.effective_primary_vnd())),
            "stock-desc" => list.sort_by(|a, b| b.stock.cmp(&a.stock)),
            "name-asc" => list.sort_by(|a, b| a.name.cmp(&b.name)),
            _ => list.sort_by(|a, b| a.effective_primary_vnd().cmp(&b.effective_primary_vnd())),
        }
        list
    });

    let low_stock_count = create_memo(move |_| {
        let thr = settings.get().stock_warn_threshold;
        materials.get().iter().filter(|m| m.stock < thr).count()
    });

    let ocr_row_count = create_memo(move |_| {
        invoice_rows
            .get()
            .iter()
            .filter(|r| is_ocr_source(&r.image_name) && !normalize_amount_str(&r.amount).is_empty())
            .count()
    });

    let missing_time_count = create_memo(move |_| {
        invoice_rows
            .get()
            .iter()
            .filter(|r| {
                (r.missing_time || (r.time.trim().is_empty() && is_ocr_source(&r.image_name)))
                    && !normalize_amount_str(&r.amount).is_empty()
            })
            .count()
    });

    let run_compose = move || {
        let rows = invoice_rows.get_untracked();
        let mut targets = Vec::new();
        let mut times = Vec::new();
        for r in rows {
            let norm = normalize_amount_str(&r.amount);
            if let Ok(val) = norm.parse::<f64>() {
                if val > 0.0 {
                    targets.push(val);
                    if r.time.trim().is_empty() && r.missing_time {
                        times.push("Thiếu giờ".to_string());
                    } else {
                        times.push(r.time.clone());
                    }
                }
            }
        }
        if targets.is_empty() {
            push_toast(
                "warning",
                "Vui lòng nhập ít nhất 1 hóa đơn có mệnh giá > 0".to_string(),
            );
            return;
        }
        let gop = is_gop_don.get_untracked();
        set_seen_signatures.set(HashMap::new());
        set_is_composing.set(true);
        spawn_local(async move {
            match api::compose_batch(targets, gop).await {
                Ok(resp) => {
                    let ok_count = resp.results.iter().filter(|r| r.success).count();
                    let total = resp.results.len();
                    set_composed_times.set(times);
                    set_results.set(resp.results);
                    push_toast("success", format!("Đã ghép xong {ok_count}/{total} hóa đơn!"));
                }
                Err(e) => push_toast("error", format!("Lỗi ghép hóa đơn: {e}")),
            }
            set_is_composing.set(false);
        });
    };

    let on_add_material = move |_| {
        let name = new_name.get_untracked().trim().to_string();
        let price_k: f64 = new_price_k.get_untracked().trim().parse().unwrap_or(0.0);
        let stock: i64 = new_stock.get_untracked().trim().parse().unwrap_or(0);
        let unit = new_unit.get_untracked().trim().to_string();
        if name.is_empty() || price_k <= 0.0 {
            push_toast("warning", "Nhập tên vật tư và giá (> 0)".to_string());
            return;
        }
        let price_vnd = (price_k * 1000.0).round() as i64;
        spawn_local(async move {
            match api::add_material(name, price_vnd, stock, unit).await {
                Ok(_) => {
                    set_new_name.set(String::new());
                    set_new_price_k.set(String::new());
                    reload_state();
                    push_toast("success", "Đã thêm vật tư mới".to_string());
                }
                Err(e) => push_toast("error", e),
            }
        });
    };

    let on_excel_change = move |ev: web_sys::Event| {
        let input: HtmlInputElement = ev.target().unwrap().dyn_into().unwrap();
        let Some(files) = input.files() else { return };
        let Some(file) = files.get(0) else { return };
        spawn_local(async move {
            match api::import_excel(file).await {
                Ok(cnt) => {
                    reload_state();
                    push_toast("success", format!("Đã import {cnt} vật tư từ Excel!"));
                }
                Err(e) => push_toast("error", format!("Lỗi Excel: {e}")),
            }
        });
    };

    let process_ocr_files = move |vec_files: Vec<File>| {
        if vec_files.is_empty() {
            return;
        }
        let mut new_previews: Vec<(String, String)> = Vec::new();
        for f in &vec_files {
            if let Ok(url) = Url::create_object_url_with_blob(f) {
                new_previews.push((f.name(), url));
            }
        }
        if !new_previews.is_empty() {
            set_ocr_previews.update(|list| list.extend(new_previews));
        }

        set_is_ocr_loading.set(true);
        set_ocr_banner_open.set(true);
        spawn_local(async move {
            match api::ocr_images(vec_files).await {
                Ok(ocr) => {
                    let mut seq = next_row_id.get_untracked();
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
                    set_next_row_id.set(seq);
                    let incoming_missing = incoming.iter().filter(|r| r.missing_time).count();
                    let count = ocr.total_transactions;

                    if incoming.is_empty() {
                        push_toast(
                            "warning",
                            "Không đọc được giao dịch TIỀN VÀO (+... VND) nào trong ảnh đã chọn."
                                .to_string(),
                        );
                    } else {
                        let mut combined_warnings = Vec::new();
                        set_invoice_rows.update(|rows| {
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
                        set_ocr_warnings.set(combined_warnings.clone());
                        set_ocr_info.set(Some(ocr));

                        if !combined_warnings.is_empty() {
                            push_toast(
                                "warning",
                                format!(
                                    "Đã đọc {count} hóa đơn (Có cảnh báo trùng!): {}",
                                    combined_warnings.join(" | ")
                                ),
                            );
                        } else if incoming_missing > 0 {
                            push_toast(
                                "success",
                                format!(
                                    "OCR đọc được {count} giao dịch (gồm {incoming_missing} giao dịch thiếu giờ)!"
                                ),
                            );
                        } else {
                            push_toast("success", format!("OCR đọc được {count} giao dịch!"));
                        }
                    }
                }
                Err(e) => push_toast("error", format!("Lỗi OCR: {e}")),
            }
            set_is_ocr_loading.set(false);
        });
    };

    let on_ocr_change = move |ev: web_sys::Event| {
        let input: HtmlInputElement = ev.target().unwrap().dyn_into().unwrap();
        let Some(files) = input.files() else { return };
        let mut vec_files: Vec<File> = Vec::new();
        for i in 0..files.length() {
            if let Some(f) = files.get(i) {
                vec_files.push(f);
            }
        }
        process_ocr_files(vec_files);
        input.set_value("");
    };

    let on_add_row = move |_| {
        let id = next_row_id.get_untracked() + 1;
        set_next_row_id.set(id);
        set_invoice_rows.update(|rows| {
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
    };

    // Global keyboard shortcuts (Ctrl+Enter, Ctrl+ArrowDown) & Clipboard image paste (Ctrl+V)
    create_effect(move |_| {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let key_cb = Closure::<dyn FnMut(KeyboardEvent)>::new(move |ev: KeyboardEvent| {
            if !(ev.ctrl_key() || ev.meta_key()) {
                return;
            }
            match ev.key().as_str() {
                "Enter" => {
                    if active_page.get_untracked() == "main" {
                        ev.prevent_default();
                        run_compose();
                    }
                }
                "ArrowDown" => {
                    if active_page.get_untracked() == "main" {
                        ev.prevent_default();
                        let id = next_row_id.get_untracked() + 1;
                        set_next_row_id.set(id);
                        set_invoice_rows.update(|rows| {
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
                }
                _ => {}
            }
        });
        let _ = doc.add_event_listener_with_callback("keydown", key_cb.as_ref().unchecked_ref());
        key_cb.forget();

        let paste_cb = Closure::<dyn FnMut(ClipboardEvent)>::new(move |ev: ClipboardEvent| {
            if active_page.get_untracked() != "main" {
                return;
            }
            let Some(data) = ev.clipboard_data() else {
                return;
            };
            let items = data.items();
            let mut image_files: Vec<File> = Vec::new();
            for i in 0..items.length() {
                if let Some(item) = items.get(i) {
                    if item.type_().starts_with("image/") {
                        if let Ok(Some(file)) = item.get_as_file() {
                            image_files.push(file);
                        }
                    }
                }
            }
            if !image_files.is_empty() {
                ev.prevent_default();
                process_ocr_files(image_files);
            }
        });
        let _ = doc.add_event_listener_with_callback("paste", paste_cb.as_ref().unchecked_ref());
        paste_cb.forget();
    });

    let on_apply_quick_paste = move |_| {
        let vals = parse_amounts_list(&quick_paste.get_untracked());
        if vals.is_empty() {
            push_toast("warning", "Không tìm thấy số tiền hợp lệ".to_string());
            return;
        }
        let mut seq = next_row_id.get_untracked();
        let appended: Vec<InvoiceRowInput> = vals
            .iter()
            .map(|&v| {
                seq += 1;
                InvoiceRowInput {
                    id: seq,
                    time: String::new(),
                    amount: format_amount_k(v),
                    image_name: "Dán nhanh".to_string(),
                    missing_time: false,
                    anchor_time: String::new(),
                    warning: false,
                    warning_note: String::new(),
                }
            })
            .collect();
        set_next_row_id.set(seq);
        let cnt = appended.len();
        set_invoice_rows.set(appended);
        set_ocr_warnings.set(Vec::new());
        set_quick_paste.set(String::new());
        push_toast("info", format!("Đã nạp {cnt} mệnh giá vào danh sách"));
    };

    view! {
        <div id="app">
            <div id="toast-container" aria-live="polite" aria-atomic="true">
                <For
                    each={move || toasts.get()}
                    key={|t| t.id}
                    children={move |t| {
                        let cls = format!("toast toast--{}", t.kind);
                        view! { <div class=cls>{t.msg}</div> }
                    }}
                />
            </div>

            <header class="app-header" role="banner">
                <div class="app-header__brand">
                    <div class="app-header__logo">"🧾"</div>
                    <div class="app-header__title-group">
                        <div class="app-header__title">"HoaDon Composer (Rust)"</div>
                        <div class="app-header__subtitle">"100% Rust · Axum + Leptos WASM + SQLite + ONNX OCR"</div>
                    </div>
                </div>

                <nav class="app-header__nav" style="display:flex;gap:8px;align-items:center">
                    <button
                        class={move || if active_page.get() == "main" { "btn btn--nav btn--sm is-nav-active" } else { "btn btn--nav btn--sm" }}
                        on:click={move |_| set_active_page.set("main".to_string())}
                    >"🧾 Hóa Đơn"</button>
                    <button
                        class={move || if active_page.get() == "inventory" { "btn btn--nav btn--sm is-nav-active" } else { "btn btn--nav btn--sm" }}
                        on:click={move |_| {
                            set_active_page.set("inventory".to_string());
                            reload_state();
                        }}
                    >"📦 Tồn Kho"</button>
                </nav>

                <div class="app-header__stats">
                    <div class="stat-chip">
                        <div class="stat-chip__dot stat-chip__dot--green"></div>
                        <span>{move || format!("{} vật tư", materials.get().len())}</span>
                    </div>
                    <div class="stat-chip">
                        <div class="stat-chip__dot stat-chip__dot--yellow"></div>
                        <span>{move || format!("{} cảnh báo", low_stock_count.get())}</span>
                    </div>
                    <div class="stat-chip">
                        <div class="stat-chip__dot stat-chip__dot--blue"></div>
                        <span>{move || {
                            let r = results.get();
                            if r.is_empty() { "Chưa chạy".to_string() } else { format!("{} hóa đơn", r.len()) }
                        }}</span>
                    </div>
                </div>

                <div class="app-header__actions">
                    <button class="btn btn--theme btn--sm" id="btn-toggle-theme" on:click={toggle_theme}>
                        {move || if is_light.get() { "🌙 Tối" } else { "☀️ Sáng" }}
                    </button>
                    <button class="btn btn--danger btn--sm" on:click={move |_| set_results.set(Vec::new())}>
                        "🗑️ Xóa KQ"
                    </button>
                </div>
            </header>

            <Show when={move || active_page.get() == "main"} fallback=|| ()>
                <div class="app-body">
                    <aside class="app-sidebar">
                        <nav class="sidebar-tabs">
                            <button
                                class={move || if sidebar_tab.get() == "materials" { "sidebar-tab is-active" } else { "sidebar-tab" }}
                                on:click={move |_| set_sidebar_tab.set("materials".to_string())}
                            >"📦 Vật Tư"</button>
                            <button
                                class={move || if sidebar_tab.get() == "import" { "sidebar-tab is-active" } else { "sidebar-tab" }}
                                on:click={move |_| set_sidebar_tab.set("import".to_string())}
                            >"📥 Import"</button>
                            <button
                                class={move || if sidebar_tab.get() == "settings" { "sidebar-tab is-active" } else { "sidebar-tab" }}
                                on:click={move |_| set_sidebar_tab.set("settings".to_string())}
                            >"⚙️ Cài Đặt"</button>
                        </nav>

                        <Show when={move || sidebar_tab.get() == "materials"} fallback=|| ()>
                            <div class="sidebar-panel is-active">
                                <div class="sidebar-panel__scroll">
                                    <div class="card card--subtle" style="padding:var(--space-3);margin-bottom:var(--space-4);background:var(--bg-tertiary);border:1.5px solid var(--border-muted);border-radius:var(--radius-md)">
                                        <div style="font-size:var(--text-xs);font-weight:700;text-transform:uppercase;color:var(--text-secondary);margin-bottom:var(--space-2)">
                                            "➕ Thêm Nhanh 1 Vật Tư"
                                        </div>
                                        <div style="display:flex;flex-direction:column;gap:var(--space-2)">
                                            <input type="text" class="form-input" placeholder="Tên vật tư"
                                                prop:value={new_name}
                                                on:input={move |ev| set_new_name.set(event_target_value(&ev))}
                                            />
                                            <div style="display:grid;grid-template-columns:1fr 1fr 65px;gap:var(--space-2)">
                                                <input type="number" class="form-input" placeholder="Giá (k)"
                                                    prop:value={new_price_k}
                                                    on:input={move |ev| set_new_price_k.set(event_target_value(&ev))}
                                                />
                                                <input type="number" class="form-input" placeholder="Tồn"
                                                    prop:value={new_stock}
                                                    on:input={move |ev| set_new_stock.set(event_target_value(&ev))}
                                                />
                                                <input type="text" class="form-input" placeholder="ĐVT"
                                                    prop:value={new_unit}
                                                    on:input={move |ev| set_new_unit.set(event_target_value(&ev))}
                                                />
                                            </div>
                                            <button class="btn btn--primary btn--sm" on:click={on_add_material}>
                                                "➕ Thêm Vào Danh Sách"
                                            </button>
                                        </div>
                                    </div>

                                    <div class="section-header" style="margin-bottom:var(--space-3)">
                                        <span class="section-title">
                                            "📋 Danh Sách "
                                            <span class="count-badge">{move || filtered_materials.get().len()}</span>
                                        </span>
                                        <div style="display:flex;gap:6px">
                                            <button class="btn btn--info btn--xs" on:click={move |_| {
                                                spawn_local(async move {
                                                    if let Ok(cnt) = api::seed_sample().await {
                                                        reload_state();
                                                        push_toast("success", format!("Đã nạp {cnt} vật tư mẫu"));
                                                    }
                                                });
                                            }}>"🎲 Mẫu"</button>
                                            <button class="btn btn--danger btn--xs" on:click={move |_| {
                                                if !confirm_action("Bạn có chắc chắn muốn xóa toàn bộ danh sách vật tư không?") {
                                                    return;
                                                }
                                                spawn_local(async move {
                                                    if api::clear_materials().await.is_ok() {
                                                        reload_state();
                                                        push_toast("info", "Đã xóa danh sách vật tư".to_string());
                                                    }
                                                });
                                            }}>"Xóa hết"</button>
                                        </div>
                                    </div>

                                    <div class="form-row" style="margin-bottom:var(--space-3)">
                                        <input type="text" class="form-input" placeholder="🔍 Lọc theo tên..."
                                            prop:value={mat_filter}
                                            on:input={move |ev| set_mat_filter.set(event_target_value(&ev))}
                                        />
                                        <select class="form-select" on:change={move |ev| set_mat_sort.set(event_target_value(&ev))}>
                                            <option value="price-asc">"Giá tăng dần"</option>
                                            <option value="price-desc">"Giá giảm dần"</option>
                                            <option value="stock-desc">"Tồn kho nhiều"</option>
                                            <option value="name-asc">"Tên A-Z"</option>
                                        </select>
                                    </div>

                                    <div style="display:flex;flex-direction:column;gap:6px">
                                        <For
                                            each={move || filtered_materials.get().into_iter().take(150).collect::<Vec<_>>()}
                                            key={|m| m.id.clone()}
                                            children={move |m| {
                                                let id = m.id.clone();
                                                let price_str = format_vnd_number(m.effective_primary_vnd());
                                                view! {
                                                    <div class="material-item" style="display:flex;justify-content:space-between;align-items:center;padding:8px 10px;border:1px solid var(--border-default);border-radius:var(--radius-sm);background:var(--bg-tertiary)">
                                                        <div style="min-width:0;flex:1">
                                                            <div style="font-weight:600;font-size:13px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">{m.name}</div>
                                                            <div style="font-size:11px;color:var(--text-secondary)">
                                                                {format!("{price_str}đ · Tồn: {} {}", m.stock, m.unit)}
                                                            </div>
                                                        </div>
                                                        <button class="btn btn--danger btn--xs" on:click={move |_| {
                                                            let del_id = id.clone();
                                                            spawn_local(async move {
                                                                if api::delete_material(&del_id).await.is_ok() {
                                                                    reload_state();
                                                                }
                                                            });
                                                        }}>"✕"</button>
                                                    </div>
                                                }
                                            }}
                                        />
                                    </div>
                                </div>
                            </div>
                        </Show>

                        <Show when={move || sidebar_tab.get() == "import"} fallback=|| ()>
                            <div class="sidebar-panel is-active">
                                <div class="sidebar-panel__scroll" style="display:flex;flex-direction:column;gap:14px">
                                    <div class="card" style="padding:12px">
                                        <div style="font-weight:700;margin-bottom:6px">"📊 Import Excel (.xlsx / .xls)"</div>
                                        <div style="font-size:12px;color:var(--text-secondary);margin-bottom:8px">
                                            "Chuẩn MISA: Chỉ lấy Giá bán 1 (Cột I) & Giá bán 2 (Cột H)"
                                        </div>
                                        <input type="file" accept=".xlsx,.xls" on:change={on_excel_change} />
                                    </div>

                                    <div class="card" style="padding:12px">
                                        <div style="font-weight:700;margin-bottom:6px">"📝 Import Hàng Loạt (Text)"</div>
                                        <textarea class="form-input" rows="4" placeholder="Tên | giá(k) | tồn | đơn vị"
                                            prop:value={bulk_text}
                                            on:input={move |ev| set_bulk_text.set(event_target_value(&ev))}
                                        ></textarea>
                                        <button class="btn btn--primary btn--sm" style="margin-top:8px" on:click={move |_| {
                                            let txt = bulk_text.get_untracked();
                                            spawn_local(async move {
                                                match api::import_bulk(txt).await {
                                                    Ok(cnt) => {
                                                        set_bulk_text.set(String::new());
                                                        reload_state();
                                                        push_toast("success", format!("Đã thêm {cnt} vật tư"));
                                                    }
                                                    Err(e) => push_toast("error", e),
                                                }
                                            });
                                        }}>"📥 Import Text"</button>
                                    </div>

                                    <div class="card" style="padding:12px">
                                        <div style="font-weight:700;margin-bottom:6px">"🔄 Di Trú Dữ Liệu Từ Bản Cũ"</div>
                                        <div style="font-size:11px;color:var(--text-secondary);margin-bottom:6px">
                                            "Dán JSON export từ localStorage bản JS cũ để chuyển toàn bộ vật tư, tồn kho & lịch sử sang SQLite:"
                                        </div>
                                        <textarea class="form-input" rows="4" placeholder=r#"{"hoadon_materials_v2": [...]}"#
                                            prop:value={legacy_json}
                                            on:input={move |ev| set_legacy_json.set(event_target_value(&ev))}
                                        ></textarea>
                                        <button class="btn btn--ocr btn--sm" style="margin-top:8px" on:click={move |_| {
                                            let j = legacy_json.get_untracked();
                                            spawn_local(async move {
                                                match api::migrate_legacy(j).await {
                                                    Ok(cnt) => {
                                                        set_legacy_json.set(String::new());
                                                        reload_state();
                                                        push_toast("success", format!("Đã di trú {cnt} vật tư từ bản cũ!"));
                                                    }
                                                    Err(e) => push_toast("error", e),
                                                }
                                            });
                                        }}>"🚀 Khôi Phục Dữ Liệu Cũ"</button>
                                    </div>
                                </div>
                            </div>
                        </Show>

                        <Show when={move || sidebar_tab.get() == "settings"} fallback=|| ()>
                            <div class="sidebar-panel is-active">
                                <div class="sidebar-panel__scroll" style="display:flex;flex-direction:column;gap:12px">
                                    <label>
                                        <div style="font-size:12px;font-weight:600">"SL tối đa / vật tư"</div>
                                        <input type="number" class="form-input"
                                            prop:value={move || settings.get().max_qty_per_item.to_string()}
                                            on:input={move |ev| {
                                                if let Ok(v) = event_target_value(&ev).parse::<i64>() {
                                                    set_settings.update(|s| s.max_qty_per_item = v.max(1));
                                                }
                                            }}
                                        />
                                    </label>
                                    <label>
                                        <div style="font-size:12px;font-weight:600">"Ngưỡng cảnh báo tồn kho"</div>
                                        <input type="number" class="form-input"
                                            prop:value={move || settings.get().stock_warn_threshold.to_string()}
                                            on:input={move |ev| {
                                                if let Ok(v) = event_target_value(&ev).parse::<i64>() {
                                                    set_settings.update(|s| s.stock_warn_threshold = v.max(0));
                                                }
                                            }}
                                        />
                                    </label>
                                    <label>
                                        <div style="font-size:12px;font-weight:600">"Khoảng cách chống lặp (Cooldown)"</div>
                                        <input type="number" class="form-input"
                                            prop:value={move || settings.get().invoice_cooldown.to_string()}
                                            on:input={move |ev| {
                                                if let Ok(v) = event_target_value(&ev).parse::<i64>() {
                                                    set_settings.update(|s| s.invoice_cooldown = v.max(1));
                                                }
                                            }}
                                        />
                                    </label>
                                    <button class="btn btn--primary btn--sm" on:click={move |_| {
                                        let s = settings.get_untracked();
                                        spawn_local(async move {
                                            match api::save_settings(&s).await {
                                                Ok(_) => push_toast("success", "Đã lưu cài đặt".to_string()),
                                                Err(e) => push_toast("error", e),
                                            }
                                        });
                                    }}>"💾 Lưu Cài Đặt"</button>
                                </div>
                            </div>
                        </Show>
                    </aside>

                    <main class="app-main" style="padding:var(--space-4);overflow-y:auto;flex:1">
                        <div class="card" style="padding:var(--space-4);margin-bottom:var(--space-4)">
                            <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:12px;flex-wrap:wrap;gap:8px">
                                <h2 style="margin:0;font-size:16px">
                                    {move || format!("⚡ Danh Sách Hóa Đơn Cần Ghép ({} dòng)", invoice_rows.get().len())}
                                </h2>
                                <div style="display:flex;gap:8px;flex-wrap:wrap">
                                    <label class="btn btn--ocr btn--sm" style="cursor:pointer">
                                        {move || if is_ocr_loading.get() { "⏳ Đang đọc OCR..." } else { "📷 Chọn Ảnh Chuyển Khoản" }}
                                        <input type="file" accept="image/*" multiple=true style="display:none" on:change={on_ocr_change} />
                                    </label>
                                    <button class="btn btn--info btn--sm" on:click={on_add_row}>"➕ Thêm dòng"</button>
                                    <button class="btn btn--danger btn--sm" on:click={move |_| {
                                        if invoice_rows.get_untracked().is_empty() {
                                            return;
                                        }
                                        if !confirm_action("Xóa toàn bộ danh sách hóa đơn đang nhập?") {
                                            return;
                                        }
                                        set_invoice_rows.set(Vec::new());
                                        set_ocr_info.set(None);
                                        set_ocr_warnings.set(Vec::new());
                                        set_ocr_banner_open.set(false);
                                        for (_, url) in ocr_previews.get_untracked() {
                                            let _ = Url::revoke_object_url(&url);
                                        }
                                        set_ocr_previews.set(Vec::new());
                                    }}>
                                        "🗑️ Xóa DS"
                                    </button>
                                </div>
                            </div>

                            // Voucher & Date Bar
                            <div class="voucher-bar">
                                <div class="form-field">
                                    <label class="form-label" for="input-ngay-chung-tu">"Ngày chứng từ (dd/mm/yyyy)"</label>
                                    <input id="input-ngay-chung-tu" type="text" class="form-input" style="padding:6px 10px;font-size:13px"
                                        prop:value={ngay_chung_tu}
                                        on:input={move |ev| set_ngay_chung_tu.set(event_target_value(&ev))}
                                    />
                                </div>
                                <div class="form-field">
                                    <label class="form-label" for="input-so-chung-tu">
                                        "Số chứng từ đầu (BH0...) "
                                        <span class="badge--bh">{move || format_voucher_code("BH", &so_chung_tu.get(), 6001, 0)}</span>
                                    </label>
                                    <input id="input-so-chung-tu" type="text" class="form-input" style="padding:6px 10px;font-size:13px"
                                        placeholder="VD: 6001"
                                        prop:value={so_chung_tu}
                                        on:input={move |ev| set_so_chung_tu.set(event_target_value(&ev))}
                                    />
                                </div>
                                <div class="form-field">
                                    <label class="form-label" for="input-so-phieu-xuat">
                                        "Số phiếu xuất đầu (XK0...) "
                                        <span class="badge--xk">{move || format_voucher_code("XK", &so_phieu_xuat.get(), 6001, 0)}</span>
                                    </label>
                                    <input id="input-so-phieu-xuat" type="text" class="form-input" style="padding:6px 10px;font-size:13px"
                                        placeholder="VD: 6001"
                                        prop:value={so_phieu_xuat}
                                        on:input={move |ev| set_so_phieu_xuat.set(event_target_value(&ev))}
                                    />
                                </div>
                            </div>

                            <Show when={move || ocr_banner_open.get() && (is_ocr_loading.get() || ocr_info.get().is_some() || !ocr_previews.get().is_empty() || !ocr_warnings.get().is_empty())} fallback=|| ()>
                                <div id="ocr-result-banner" style="padding:10px 12px;margin-bottom:10px;border-radius:var(--radius-sm);background:var(--bg-tertiary);border:1px solid var(--border-muted);font-size:12px">
                                    <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;margin-bottom:6px;flex-wrap:wrap">
                                        <div>
                                            {move || if is_ocr_loading.get() {
                                                view! {
                                                    <strong>{format!("⏳ Đang đọc {} ảnh chuyển khoản...", ocr_previews.get().len().max(1))}</strong>
                                                }.into_view()
                                            } else {
                                                let cnt = ocr_row_count.get();
                                                let imgs = ocr_previews.get().len();
                                                let miss = missing_time_count.get();
                                                let suffix = if miss > 0 {
                                                    format!(" (trong đó có {miss} giao dịch thiếu giờ)")
                                                } else {
                                                    String::new()
                                                };
                                                view! {
                                                    <strong>{format!("📷 Đã nạp {cnt} hóa đơn từ {imgs} ảnh chuyển khoản{suffix} — hỗ trợ Ctrl+V & kéo thả ⋮⋮ đổi vị trí")}</strong>
                                                }.into_view()
                                            }}
                                        </div>
                                        <button class="btn btn--ghost btn--xs" on:click={move |_| {
                                            set_ocr_banner_open.set(false);
                                        }}>"✕ Đóng"</button>
                                    </div>
                                    <Show when={move || !is_ocr_loading.get() && !ocr_warnings.get().is_empty()} fallback=|| ()>
                                        <div class="alert alert--warning" style="margin-top:6px;padding:8px 10px;font-size:12px">
                                            <span class="alert__icon">"⚠️"</span>
                                            <div class="alert__body">
                                                <div class="alert__title">"Cảnh báo hóa đơn trùng Thời gian / Số tiền:"</div>
                                                <ul style="margin:4px 0 0 16px;padding:0">
                                                    <For
                                                        each={move || ocr_warnings.get()}
                                                        key={|w| w.clone()}
                                                        children={move |w| view! { <li>{w}</li> }}
                                                    />
                                                </ul>
                                            </div>
                                        </div>
                                    </Show>
                                    <Show when={move || !is_ocr_loading.get() && ocr_warnings.get().is_empty() && ocr_row_count.get() > 0} fallback=|| ()>
                                        <div style="font-size:12px;color:var(--green-300);margin-top:2px">
                                            "✅ Không có hóa đơn nào bị trùng thời gian và mệnh giá. (Bấm vào ảnh bên dưới để phóng to đối chiếu)"
                                        </div>
                                    </Show>
                                    <Show when={move || !ocr_previews.get().is_empty()} fallback=|| ()>
                                        <div style="display:flex;gap:8px;overflow-x:auto;padding-top:6px">
                                            <For
                                                each={move || ocr_previews.get()}
                                                key={|(_, url)| url.clone()}
                                                children={move |(name, url)| view! {
                                                    <a href={url.clone()} target="_blank" title={name.clone()}
                                                       style="display:inline-flex;flex-direction:column;align-items:center;gap:2px;text-decoration:none;color:var(--text-secondary)">
                                                        <img src={url} alt={name.clone()}
                                                             style="height:56px;width:auto;border-radius:4px;border:1px solid var(--border-default);object-fit:cover" />
                                                        <span style="font-size:10px;max-width:72px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">{name}</span>
                                                    </a>
                                                }}
                                            />
                                        </div>
                                    </Show>
                                </div>
                            </Show>

                            // Structured Invoice Table (Kéo thả | STT | Giờ HH:MM | Mệnh giá k | Nguồn/Cảnh báo | Xóa)
                            <div class="invoice-table-wrap">
                                <table class="invoice-input-table">
                                    <thead>
                                        <tr>
                                            <th style="width:32px;text-align:center" title="Kéo thả để sắp xếp thứ tự">"⋮⋮"</th>
                                            <th style="width:46px">"STT"</th>
                                            <th style="width:128px">"Thời gian (HH:MM)"</th>
                                            <th style="width:146px">"Mệnh giá (k VND)"</th>
                                            <th>"Nguồn / Trạng thái"</th>
                                            <th style="width:58px;text-align:center">"Xóa"</th>
                                        </tr>
                                    </thead>
                                    <tbody
                                        on:dragover={move |ev: DragEvent| {
                                            ev.prevent_default();
                                        }}
                                    >
                                        <For
                                            each={move || invoice_rows.get()}
                                            key={|row| row.id}
                                            children={move |row| {
                                                let row_id = row.id;
                                                let row_memo = create_memo(move |_| {
                                                    invoice_rows.get().into_iter().find(|r| r.id == row_id)
                                                });
                                                let tr_class = move || {
                                                    let mut classes: Vec<&'static str> = Vec::new();
                                                    if dragged_row_id.get() == Some(row_id) {
                                                        classes.push("is-dragging");
                                                    }
                                                    if let Some((over_id, insert_after)) = drag_over_info.get() {
                                                        if over_id == row_id && dragged_row_id.get() != Some(row_id) {
                                                            if insert_after {
                                                                classes.push("is-drag-over-bottom");
                                                            } else {
                                                                classes.push("is-drag-over-top");
                                                            }
                                                        }
                                                    }
                                                    if let Some(r) = row_memo.get() {
                                                        if r.warning {
                                                            classes.push("is-row-warn");
                                                        }
                                                        if r.missing_time || (r.time.trim().is_empty() && is_ocr_source(&r.image_name)) {
                                                            classes.push("is-row-missing-time");
                                                        }
                                                    }
                                                    classes.join(" ")
                                                };
                                                view! {
                                                    <tr
                                                        class={tr_class}
                                                        on:mousedown={move |ev: MouseEvent| {
                                                            let allow_drag = ev
                                                                .target()
                                                                .and_then(|t| t.dyn_into::<Element>().ok())
                                                                .map(|el| el.closest("input, button, select, textarea").ok().flatten().is_none())
                                                                .unwrap_or(false);
                                                            if let Some(tr) = ev.current_target().and_then(|t| t.dyn_into::<HtmlElement>().ok()) {
                                                                tr.set_draggable(allow_drag);
                                                            }
                                                        }}
                                                        on:mouseup={move |ev: MouseEvent| {
                                                            if let Some(tr) = ev.current_target().and_then(|t| t.dyn_into::<HtmlElement>().ok()) {
                                                                tr.set_draggable(false);
                                                            }
                                                        }}
                                                        on:dragstart={move |ev: DragEvent| {
                                                            set_dragged_row_id.set(Some(row_id));
                                                            if let Some(dt) = ev.data_transfer() {
                                                                dt.set_effect_allowed("move");
                                                                let _ = dt.set_data("text/plain", &row_id.to_string());
                                                            }
                                                        }}
                                                        on:dragover={move |ev: DragEvent| {
                                                            ev.prevent_default();
                                                            if let Some(dt) = ev.data_transfer() {
                                                                dt.set_drop_effect("move");
                                                            }
                                                            if dragged_row_id.get_untracked() == Some(row_id) {
                                                                set_drag_over_info.set(None);
                                                                return;
                                                            }
                                                            let insert_after = ev
                                                                .current_target()
                                                                .and_then(|t| t.dyn_into::<Element>().ok())
                                                                .map(|el| {
                                                                    let rect = el.get_bounding_client_rect();
                                                                    (ev.client_y() as f64 - rect.top()) > (rect.height() / 2.0)
                                                                })
                                                                .unwrap_or(false);
                                                            set_drag_over_info.set(Some((row_id, insert_after)));
                                                        }}
                                                        on:drop={move |ev: DragEvent| {
                                                            ev.prevent_default();
                                                            let from_id = dragged_row_id.get_untracked();
                                                            let insert_after = drag_over_info
                                                                .get_untracked()
                                                                .and_then(|(oid, after)| if oid == row_id { Some(after) } else { None })
                                                                .unwrap_or_else(|| {
                                                                    ev.current_target()
                                                                        .and_then(|t| t.dyn_into::<Element>().ok())
                                                                        .map(|el| {
                                                                            let rect = el.get_bounding_client_rect();
                                                                            (ev.client_y() as f64 - rect.top()) > (rect.height() / 2.0)
                                                                        })
                                                                        .unwrap_or(false)
                                                                });
                                                            if let Some(from_id) = from_id {
                                                                if from_id != row_id {
                                                                    let mut next_warnings = Vec::new();
                                                                    set_invoice_rows.update(|list| {
                                                                        if let Some(from_idx) = list.iter().position(|r| r.id == from_id) {
                                                                            let item = list.remove(from_idx);
                                                                            if let Some(to_idx) = list.iter().position(|r| r.id == row_id) {
                                                                                let insert_idx = if insert_after { to_idx + 1 } else { to_idx };
                                                                                list.insert(insert_idx, item);
                                                                            } else {
                                                                                list.push(item);
                                                                            }
                                                                            next_warnings = recheck_row_warnings(list);
                                                                        }
                                                                    });
                                                                    set_ocr_warnings.set(next_warnings);
                                                                }
                                                            }
                                                            set_dragged_row_id.set(None);
                                                            set_drag_over_info.set(None);
                                                        }}
                                                        on:dragend={move |ev: DragEvent| {
                                                            if let Some(tr) = ev.current_target().and_then(|t| t.dyn_into::<HtmlElement>().ok()) {
                                                                tr.set_draggable(false);
                                                            }
                                                            set_dragged_row_id.set(None);
                                                            set_drag_over_info.set(None);
                                                        }}
                                                    >
                                                        <td style="text-align:center;padding:4px">
                                                            <span class="target-row__drag" title="Kéo thả để sắp xếp thứ tự" aria-label="Kéo thả sắp xếp">"⋮⋮"</span>
                                                        </td>
                                                        <td style="font-weight:700;color:var(--text-secondary)">
                                                            {move || invoice_rows.get().iter().position(|r| r.id == row_id).map(|i| i + 1).unwrap_or(0)}
                                                        </td>
                                                        <td>
                                                            <input type="text" class="form-input" style="padding:4px 8px;font-size:12px"
                                                                placeholder={move || {
                                                                    let is_miss = row_memo.get().map(|r| r.missing_time).unwrap_or(false);
                                                                    if is_miss { "Thiếu giờ" } else { "HH:MM" }
                                                                }}
                                                                prop:value={move || row_memo.get().map(|r| r.time).unwrap_or_default()}
                                                                on:input={move |ev| {
                                                                    let val = event_target_value(&ev);
                                                                    let mut next_warnings = Vec::new();
                                                                    set_invoice_rows.update(|list| {
                                                                        if let Some(r) = list.iter_mut().find(|x| x.id == row_id) {
                                                                            let trimmed = val.trim().to_string();
                                                                            r.time = val;
                                                                            if !trimmed.is_empty() {
                                                                                r.missing_time = false;
                                                                                r.anchor_time = trimmed;
                                                                            } else if is_ocr_source(&r.image_name) {
                                                                                r.missing_time = true;
                                                                            }
                                                                        }
                                                                        next_warnings = recheck_row_warnings(list);
                                                                    });
                                                                    set_ocr_warnings.set(next_warnings);
                                                                }}
                                                            />
                                                        </td>
                                                        <td>
                                                            <input type="text" class="form-input" style="padding:4px 8px;font-size:13px;font-weight:700"
                                                                placeholder="VD: 140"
                                                                prop:value={move || row_memo.get().map(|r| r.amount).unwrap_or_default()}
                                                                on:input={move |ev| {
                                                                    let val = event_target_value(&ev);
                                                                    let mut next_warnings = Vec::new();
                                                                    set_invoice_rows.update(|list| {
                                                                        if let Some(r) = list.iter_mut().find(|x| x.id == row_id) {
                                                                            r.amount = val;
                                                                        }
                                                                        next_warnings = recheck_row_warnings(list);
                                                                    });
                                                                    set_ocr_warnings.set(next_warnings);
                                                                }}
                                                                on:blur={move |_| {
                                                                    let mut next_warnings = Vec::new();
                                                                    set_invoice_rows.update(|list| {
                                                                        if let Some(r) = list.iter_mut().find(|x| x.id == row_id) {
                                                                            let norm = normalize_amount_str(&r.amount);
                                                                            if !norm.is_empty() {
                                                                                r.amount = norm;
                                                                            }
                                                                        }
                                                                        next_warnings = recheck_row_warnings(list);
                                                                    });
                                                                    set_ocr_warnings.set(next_warnings);
                                                                }}
                                                                on:keydown={move |ev| {
                                                                    if ev.key() == "Enter" && !ev.ctrl_key() && !ev.meta_key() {
                                                                        ev.prevent_default();
                                                                        let id = next_row_id.get_untracked() + 1;
                                                                        set_next_row_id.set(id);
                                                                        set_invoice_rows.update(|rows| {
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
                                                                }}
                                                            />
                                                        </td>
                                                        <td>
                                                            {move || {
                                                                let Some(r) = row_memo.get() else {
                                                                    return view! { <div></div> }.into_view();
                                                                };
                                                                let is_missing = r.missing_time || (r.time.trim().is_empty() && is_ocr_source(&r.image_name));
                                                                let warn_label = if is_missing {
                                                                    "⚠️ Trùng tiền (thiếu giờ)"
                                                                } else {
                                                                    "⚠️ Trùng giờ + tiền"
                                                                };
                                                                view! {
                                                                    <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
                                                                        {if is_missing {
                                                                            view! {
                                                                                <span class="badge--missing-time" title={format!("Không đọc được giờ trên ảnh ({}) — có thể nhập giờ hoặc kéo thả vị trí", r.image_name)}>
                                                                                    "🕒 Thiếu giờ"
                                                                                </span>
                                                                            }.into_view()
                                                                        } else {
                                                                            view! { <span></span> }.into_view()
                                                                        }}
                                                                        <span style="font-size:12px;color:var(--text-secondary)">{r.image_name}</span>
                                                                        {if r.warning {
                                                                            view! {
                                                                                <span class="badge--warn" title={r.warning_note.clone()}>{warn_label}</span>
                                                                            }.into_view()
                                                                        } else {
                                                                            view! { <span></span> }.into_view()
                                                                        }}
                                                                    </div>
                                                                }.into_view()
                                                            }}
                                                        </td>
                                                        <td style="text-align:center">
                                                            <button class="btn btn--danger btn--xs" on:click={move |_| {
                                                                let mut next_warnings = Vec::new();
                                                                set_invoice_rows.update(|list| {
                                                                    list.retain(|x| x.id != row_id);
                                                                    next_warnings = recheck_row_warnings(list);
                                                                });
                                                                set_ocr_warnings.set(next_warnings);
                                                            }}>"✕"</button>
                                                        </td>
                                                    </tr>
                                                }
                                            }}
                                        />
                                    </tbody>
                                </table>
                            </div>

                            // Quick paste bar + Run Compose
                            <div style="display:flex;gap:8px;margin-top:10px;align-items:center;flex-wrap:wrap">
                                <input type="text" class="form-input" style="flex:1;min-width:220px;padding:7px 10px;font-size:12px"
                                    placeholder="📋 Dán nhanh nhiều mệnh giá (VD: 140, 48, 15, 303)..."
                                    prop:value={quick_paste}
                                    on:input={move |ev| set_quick_paste.set(event_target_value(&ev))}
                                />
                                <button class="btn btn--ghost btn--sm" on:click={on_apply_quick_paste}>"📥 Nạp nhanh"</button>
                                <label style="display:flex;align-items:center;gap:6px;font-size:13px;cursor:pointer;margin-left:auto">
                                    <input type="checkbox"
                                        prop:checked={is_gop_don}
                                        on:change={move |ev| set_is_gop_don.set(event_target_checked(&ev))}
                                    />
                                    <span>"Gộp đơn (1 vật tư / HĐ)"</span>
                                </label>
                                <button class="btn btn--primary" disabled={is_composing} on:click={move |_| run_compose()}>
                                    {move || if is_composing.get() { "⏳ Đang lắp ghép..." } else { "⚡ Lắp Ghép Hóa Đơn" }}
                                </button>
                            </div>
                        </div>

                        <Show when={move || !results.get().is_empty()} fallback=|| ()>
                            <div class="card" style="padding:var(--space-4)">
                                <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:12px;flex-wrap:wrap;gap:8px">
                                    <h3 style="margin:0;font-size:15px">{move || format!("📋 Kết Quả ({} hóa đơn)", results.get().len())}</h3>
                                    <div style="display:flex;gap:8px;flex-wrap:wrap">
                                        <button class="btn btn--success btn--sm" on:click={move |_| {
                                            if !confirm_action("Chốt hóa đơn hôm nay, trừ tồn kho và tự động xuất file MISA + Tồn kho?") {
                                                return;
                                            }
                                            let r = results.get_untracked();
                                            let bh = so_chung_tu.get_untracked();
                                            let xk = so_phieu_xuat.get_untracked();
                                            let dt = ngay_chung_tu.get_untracked();
                                            spawn_local(async move {
                                                match api::commit_results(r.clone()).await {
                                                    Ok(_) => {
                                                        reload_state();
                                                        push_toast("success", "Đã chốt hóa đơn & trừ tồn kho!".to_string());
                                                        if let Err(e) = api::download_export("xlsx", r, bh, xk, dt).await {
                                                            push_toast("error", format!("Lỗi xuất MISA: {e}"));
                                                        }
                                                        if let Err(e) = api::download_inventory_export("xlsx").await {
                                                            push_toast("error", format!("Lỗi xuất tồn kho: {e}"));
                                                        }
                                                    }
                                                    Err(e) => push_toast("error", e),
                                                }
                                            });
                                        }}>"✅ Chốt Kho"</button>
                                        <button class="btn btn--success btn--sm" on:click={move |_| {
                                            let r = results.get_untracked();
                                            let bh = so_chung_tu.get_untracked();
                                            let xk = so_phieu_xuat.get_untracked();
                                            let dt = ngay_chung_tu.get_untracked();
                                            spawn_local(async move {
                                                if let Err(e) = api::download_export("xlsx", r, bh, xk, dt).await {
                                                    push_toast("error", e);
                                                }
                                            });
                                        }}>"📊 .XLSX (MISA)"</button>
                                        <button class="btn btn--info btn--sm" on:click={move |_| {
                                            let r = results.get_untracked();
                                            let bh = so_chung_tu.get_untracked();
                                            let xk = so_phieu_xuat.get_untracked();
                                            let dt = ngay_chung_tu.get_untracked();
                                            spawn_local(async move {
                                                if let Err(e) = api::download_export("csv", r, bh, xk, dt).await {
                                                    push_toast("error", e);
                                                }
                                            });
                                        }}>"📄 .CSV"</button>
                                        <button class="btn btn--warning btn--sm" on:click={move |_| {
                                            let r = results.get_untracked();
                                            let bh = so_chung_tu.get_untracked();
                                            let xk = so_phieu_xuat.get_untracked();
                                            let dt = ngay_chung_tu.get_untracked();
                                            spawn_local(async move {
                                                if let Err(e) = api::download_export("txt", r, bh, xk, dt).await {
                                                    push_toast("error", e);
                                                }
                                            });
                                        }}>"📝 .TXT"</button>
                                        <button class="btn btn--ocr btn--sm" on:click={move |_| {
                                            let r = results.get_untracked();
                                            let bh = so_chung_tu.get_untracked();
                                            let xk = so_phieu_xuat.get_untracked();
                                            let dt = ngay_chung_tu.get_untracked();
                                            spawn_local(async move {
                                                if let Err(e) = api::download_export("json", r, bh, xk, dt).await {
                                                    push_toast("error", e);
                                                }
                                            });
                                        }}>"{} .JSON"</button>
                                    </div>
                                </div>

                                <div style="display:flex;flex-direction:column;gap:12px">
                                    <For
                                        each={move || results.get().into_iter().enumerate().collect::<Vec<_>>()}
                                        key={|(idx, res)| format!("{idx}_{}", get_combo_signature(&res.items))}
                                        children={move |(idx, res)| {
                                            let target_val = res.total + res.diff;
                                            let exclude_ids: Vec<String> = res.items.iter().map(|i| i.mat.id.clone()).collect();
                                            let sig = get_combo_signature(&res.items);
                                            let gop = is_gop_don.get_untracked();
                                            let res_items = res.items.clone();
                                            let time_badge = composed_times
                                                .get()
                                                .get(idx)
                                                .cloned()
                                                .unwrap_or_default();
                                            let res_warnings = res.warnings.clone();
                                            let exhausted = res.exhausted_all_rerolls;
                                            let accuracy = if target_val > 0.0 {
                                                ((1.0 - (res.diff.abs() / target_val)) * 100.0).clamp(0.0, 100.0)
                                            } else {
                                                100.0
                                            };
                                            let code_bh = format_voucher_code("BH", &so_chung_tu.get(), 6001, idx);
                                            let code_xk = format_voucher_code("XK", &so_phieu_xuat.get(), 6001, idx);
                                            view! {
                                                <div style="border:1.5px solid var(--border-muted);border-radius:var(--radius-md);padding:12px;background:var(--bg-tertiary)">
                                                    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px;flex-wrap:wrap;gap:6px">
                                                        <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
                                                            <strong>{format!("HĐ #{} — {}k VND", idx + 1, res.total)}</strong>
                                                            <span class="badge--bh">{code_bh}</span>
                                                            <span class="badge--xk">{code_xk}</span>
                                                            {if !time_badge.trim().is_empty() {
                                                                view! { <span class="badge--time">{format!("🕒 {time_badge}")}</span> }.into_view()
                                                            } else {
                                                                view! { <span></span> }.into_view()
                                                            }}
                                                            <span style="font-size:11px;padding:2px 6px;border-radius:4px;background:var(--bg-secondary);color:var(--text-secondary)">
                                                                {format!("Khớp {:.1}% · Chênh {}k", accuracy, format_amount_k(res.diff))}
                                                            </span>
                                                            <span style="margin-left:4px;font-size:12px;color:var(--text-secondary)">{res.message.clone()}</span>
                                                        </div>
                                                        <button class="btn btn--warning btn--xs" on:click={move |_| {
                                                            let mut excl = seen_signatures.get_untracked().get(&idx).cloned().unwrap_or_default();
                                                            if !sig.is_empty() && !excl.contains(&sig) {
                                                                excl.push(sig.clone());
                                                            }
                                                            set_seen_signatures.update(|m| {
                                                                m.insert(idx, excl.clone());
                                                            });
                                                            let req = RerollRequest {
                                                                target: target_val,
                                                                exclude_mat_ids: exclude_ids.clone(),
                                                                exclude_signatures: excl,
                                                                current_index: idx,
                                                                is_gop_don: gop,
                                                            };
                                                            spawn_local(async move {
                                                                match api::reroll(req).await {
                                                                    Ok(new_res) => {
                                                                        if new_res.exhausted_all_rerolls {
                                                                            push_toast("warning", format!("HĐ #{}: Đã duyệt hết các tổ hợp khả dĩ", idx + 1));
                                                                        }
                                                                        set_results.update(|list| {
                                                                            if let Some(slot) = list.get_mut(idx) {
                                                                                *slot = new_res;
                                                                            }
                                                                        });
                                                                    }
                                                                    Err(e) => push_toast("error", e),
                                                                }
                                                            });
                                                        }}>"🎲 Đổi"</button>
                                                    </div>

                                                    {if exhausted {
                                                        view! {
                                                            <div style="font-size:11px;color:var(--color-warning);margin-bottom:6px">
                                                                "ℹ️ Đã hết tổ hợp mới, quay lại tổ hợp tối ưu khả dụng."
                                                            </div>
                                                        }.into_view()
                                                    } else {
                                                        view! { <span></span> }.into_view()
                                                    }}

                                                    {if !res_warnings.is_empty() {
                                                        view! {
                                                            <div style="display:flex;flex-wrap:wrap;gap:6px;margin-bottom:6px">
                                                                {res_warnings.into_iter().map(|w| {
                                                                    let level_label = if w.level == "critical" { "hết hàng" } else { "sắp hết" };
                                                                    view! {
                                                                        <span class="badge--warn" style="font-size:11px">
                                                                            {format!("⚠️ {} ({}: còn {} {})", w.mat.name, level_label, w.mat.stock, w.mat.unit)}
                                                                        </span>
                                                                    }
                                                                }).collect_view()}
                                                            </div>
                                                        }.into_view()
                                                    } else {
                                                        view! { <span></span> }.into_view()
                                                    }}

                                                    <table style="width:100%;border-collapse:collapse;font-size:13px">
                                                        <thead>
                                                            <tr style="text-align:left;border-bottom:1px solid var(--border-muted);color:var(--text-secondary)">
                                                                <th style="padding:4px">"Vật Tư"</th>
                                                                <th style="padding:4px">"SL"</th>
                                                                <th style="padding:4px">"ĐVT"</th>
                                                                <th style="padding:4px">"Đơn Giá"</th>
                                                                <th style="padding:4px">"Thành Tiền"</th>
                                                            </tr>
                                                        </thead>
                                                        <tbody>
                                                            <For
                                                                each={move || res_items.clone()}
                                                                key={|it| format!("{}_{}", it.mat.id, it.unit_price_vnd)}
                                                                children={move |it| view! {
                                                                    <tr>
                                                                        <td style="padding:4px">{it.mat.name}</td>
                                                                        <td style="padding:4px">{it.qty}</td>
                                                                        <td style="padding:4px">{it.mat.unit}</td>
                                                                        <td style="padding:4px">{format!("{}đ", format_vnd_number(it.unit_price_vnd))}</td>
                                                                        <td style="padding:4px">{format!("{}đ", format_vnd_number(it.subtotal_vnd))}</td>
                                                                    </tr>
                                                                }}
                                                            />
                                                        </tbody>
                                                    </table>
                                                </div>
                                            }
                                        }}
                                    />
                                </div>
                            </div>
                        </Show>
                    </main>
                </div>
            </Show>

            <Show when={move || active_page.get() == "inventory"} fallback=|| ()>
                <main style="padding:var(--space-5);overflow-y:auto;height:calc(100vh - 60px)">
                    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:16px;flex-wrap:wrap;gap:10px">
                        <h2 style="margin:0">"📦 Tồn Kho Thực Tế & Lịch Sử Chốt"</h2>
                        <div style="display:flex;gap:8px;flex-wrap:wrap">
                            <button class="btn btn--success btn--sm" on:click={move |_| {
                                spawn_local(async move {
                                    if let Err(e) = api::download_inventory_export("xlsx").await {
                                        push_toast("error", e);
                                    }
                                });
                            }}>"📊 Xuất XLSX"</button>
                            <button class="btn btn--ocr btn--sm" on:click={move |_| {
                                spawn_local(async move {
                                    if let Err(e) = api::download_inventory_export("json").await {
                                        push_toast("error", e);
                                    }
                                });
                            }}>"📄 Xuất JSON"</button>
                            <button class="btn btn--info btn--sm" on:click={move |_| {
                                if !confirm_action("Đồng bộ lại toàn bộ tồn kho về danh mục gốc?") {
                                    return;
                                }
                                spawn_local(async move {
                                    match api::reset_inventory().await {
                                        Ok(_) => {
                                            reload_state();
                                            push_toast("info", "Đã đồng bộ tồn kho về danh mục gốc".to_string());
                                        }
                                        Err(e) => push_toast("error", e),
                                    }
                                });
                            }}>"🔄 Reset Tồn Kho"</button>
                        </div>
                    </div>

                    // Sub-tabs
                    <div style="display:flex;gap:8px;margin-bottom:16px;flex-wrap:wrap">
                        <button
                            class=move || if inv_subtab.get() == "stock" { "btn btn--primary btn--sm" } else { "btn btn--ghost btn--sm" }
                            on:click={move |_| set_inv_subtab.set("stock".to_string())}
                        >"📦 Tồn Kho"</button>
                        <button
                            class=move || if inv_subtab.get() == "add" { "btn btn--primary btn--sm" } else { "btn btn--ghost btn--sm" }
                            on:click={move |_| set_inv_subtab.set("add".to_string())}
                        >"➕ Thêm Vật Tư"</button>
                        <button
                            class=move || if inv_subtab.get() == "logs" { "btn btn--primary btn--sm" } else { "btn btn--ghost btn--sm" }
                            on:click={move |_| set_inv_subtab.set("logs".to_string())}
                        >{move || format!("📋 Lịch Sử Chốt ({})", daily_logs.get().len())}</button>
                    </div>

                    <Show when={move || inv_subtab.get() == "stock"} fallback=|| ()>
                        <div class="card" style="padding:16px">
                            // Stats & Filter bar
                            <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:12px;flex-wrap:wrap;gap:10px">
                                <div style="display:flex;gap:10px;flex-wrap:wrap;font-size:12px">
                                    {move || {
                                        let list = inventory.get();
                                        let thr = settings.get().stock_warn_threshold;
                                        let total = list.len();
                                        let out = list.iter().filter(|m| m.stock <= 0).count();
                                        let low = list.iter().filter(|m| m.stock > 0 && m.stock < thr).count();
                                        view! {
                                            <span class="stat-chip">{format!("Tổng: {total} mã")}</span>
                                            <span class="stat-chip">{format!("⚠️ Sắp hết: {low}")}</span>
                                            <span class="stat-chip">{format!("🚫 Hết hàng: {out}")}</span>
                                        }
                                    }}
                                </div>
                                <div style="display:flex;gap:8px;flex-wrap:wrap">
                                    <input type="text" class="form-input" style="min-width:200px;padding:6px 10px;font-size:13px"
                                        placeholder="🔍 Lọc tên hoặc mã..."
                                        prop:value={inv_filter}
                                        on:input={move |ev| set_inv_filter.set(event_target_value(&ev))}
                                    />
                                    <select class="form-select" style="padding:6px 10px;font-size:13px"
                                        on:change={move |ev| set_inv_sort.set(event_target_value(&ev))}
                                    >
                                        <option value="name">"Tên A-Z"</option>
                                        <option value="stock-asc">"Tồn ít → nhiều"</option>
                                        <option value="stock-desc">"Tồn nhiều → ít"</option>
                                        <option value="price-asc">"Giá tăng dần"</option>
                                        <option value="price-desc">"Giá giảm dần"</option>
                                    </select>
                                </div>
                            </div>

                            <div style="overflow-x:auto">
                                <table style="width:100%;border-collapse:collapse;font-size:13px">
                                    <thead>
                                        <tr style="text-align:left;border-bottom:1px solid var(--border-muted)">
                                            <th style="padding:8px">"Tên Vật Tư"</th>
                                            <th style="padding:8px">"ĐVT"</th>
                                            <th style="padding:8px">"Giá Bán 1"</th>
                                            <th style="padding:8px;width:220px">"Điều Chỉnh Tồn Kho"</th>
                                            <th style="padding:8px;width:60px;text-align:center">"Xóa"</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        <For
                                            each={move || {
                                                let q = inv_filter.get().to_lowercase();
                                                let sort_by = inv_sort.get();
                                                let mut list: Vec<Material> = inventory
                                                    .get()
                                                    .into_iter()
                                                    .filter(|m| {
                                                        q.is_empty()
                                                            || m.name.to_lowercase().contains(&q)
                                                            || m.code.to_lowercase().contains(&q)
                                                    })
                                                    .collect();
                                                match sort_by.as_str() {
                                                    "stock-asc" => list.sort_by(|a, b| a.stock.cmp(&b.stock)),
                                                    "stock-desc" => list.sort_by(|a, b| b.stock.cmp(&a.stock)),
                                                    "price-asc" => list.sort_by(|a, b| a.effective_primary_vnd().cmp(&b.effective_primary_vnd())),
                                                    "price-desc" => list.sort_by(|a, b| b.effective_primary_vnd().cmp(&a.effective_primary_vnd())),
                                                    _ => list.sort_by(|a, b| a.name.cmp(&b.name)),
                                                }
                                                list
                                            }}
                                            key={|m| format!("{}_{}", m.id, m.stock)}
                                            children={move |m| {
                                                let price_vnd = m.effective_primary_vnd();
                                                let id_minus = m.id.clone();
                                                let id_input = m.id.clone();
                                                let id_plus = m.id.clone();
                                                let id_del = m.id.clone();
                                                let cur_stock = m.stock;
                                                view! {
                                                    <tr style="border-bottom:1px solid var(--border-subtle)">
                                                        <td style="padding:8px;font-weight:500">{m.name}</td>
                                                        <td style="padding:8px">{m.unit}</td>
                                                        <td style="padding:8px">{format!("{}đ", format_vnd_number(price_vnd))}</td>
                                                        <td style="padding:8px">
                                                            <div style="display:flex;align-items:center;gap:4px">
                                                                <button class="btn btn--ghost btn--xs" on:click={move |_| {
                                                                    let id = id_minus.clone();
                                                                    let next = (cur_stock - 1).max(0);
                                                                    spawn_local(async move {
                                                                        match api::update_inventory_stock(&id, next).await {
                                                                            Ok(_) => reload_state(),
                                                                            Err(e) => push_toast("error", e),
                                                                        }
                                                                    });
                                                                }}>"−"</button>
                                                                <input type="number" min="0" class="form-input"
                                                                    style="width:76px;padding:3px 6px;font-size:12px;text-align:center"
                                                                    prop:value={cur_stock.to_string()}
                                                                    on:change={move |ev| {
                                                                        let id = id_input.clone();
                                                                        if let Ok(val) = event_target_value(&ev).trim().parse::<i64>() {
                                                                            let next = val.max(0);
                                                                            spawn_local(async move {
                                                                                match api::update_inventory_stock(&id, next).await {
                                                                                    Ok(_) => {
                                                                                        reload_state();
                                                                                        push_toast("info", format!("Đã cập nhật tồn kho = {next}"));
                                                                                    }
                                                                                    Err(e) => push_toast("error", e),
                                                                                }
                                                                            });
                                                                        }
                                                                    }}
                                                                />
                                                                <button class="btn btn--ghost btn--xs" on:click={move |_| {
                                                                    let id = id_plus.clone();
                                                                    let next = cur_stock + 1;
                                                                    spawn_local(async move {
                                                                        match api::update_inventory_stock(&id, next).await {
                                                                            Ok(_) => reload_state(),
                                                                            Err(e) => push_toast("error", e),
                                                                        }
                                                                    });
                                                                }}>"+"</button>
                                                            </div>
                                                        </td>
                                                        <td style="padding:8px;text-align:center">
                                                            <button class="btn btn--danger btn--xs" on:click={move |_| {
                                                                if !confirm_action("Xóa vật tư này khỏi tồn kho và danh mục?") {
                                                                    return;
                                                                }
                                                                let id = id_del.clone();
                                                                spawn_local(async move {
                                                                    match api::delete_inventory_item(&id).await {
                                                                        Ok(_) => {
                                                                            reload_state();
                                                                            push_toast("info", "Đã xóa vật tư".to_string());
                                                                        }
                                                                        Err(e) => push_toast("error", e),
                                                                    }
                                                                });
                                                            }}>"🗑"</button>
                                                        </td>
                                                    </tr>
                                                }
                                            }}
                                        />
                                    </tbody>
                                </table>
                            </div>
                        </div>
                    </Show>

                    <Show when={move || inv_subtab.get() == "add"} fallback=|| ()>
                        <div class="card" style="padding:16px;max-width:520px">
                            <h3 style="margin-top:0">"➕ Thêm Vật Tư Vào Kho & Danh Mục"</h3>
                            <div style="display:flex;flex-direction:column;gap:10px">
                                <input type="text" class="form-input" placeholder="Tên vật tư"
                                    prop:value={new_name}
                                    on:input={move |ev| set_new_name.set(event_target_value(&ev))}
                                />
                                <div class="form-row">
                                    <input type="number" class="form-input" placeholder="Giá (k)"
                                        prop:value={new_price_k}
                                        on:input={move |ev| set_new_price_k.set(event_target_value(&ev))}
                                    />
                                    <input type="number" class="form-input" placeholder="Tồn kho"
                                        prop:value={new_stock}
                                        on:input={move |ev| set_new_stock.set(event_target_value(&ev))}
                                    />
                                    <input type="text" class="form-input" placeholder="ĐVT"
                                        prop:value={new_unit}
                                        on:input={move |ev| set_new_unit.set(event_target_value(&ev))}
                                    />
                                </div>
                                <button class="btn btn--primary" on:click={on_add_material}>
                                    "➕ Thêm Vào Tồn Kho & Danh Sách"
                                </button>
                            </div>
                        </div>
                    </Show>

                    <Show when={move || inv_subtab.get() == "logs"} fallback=|| ()>
                        <div class="card" style="padding:16px">
                            <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:12px">
                                <h3 style="margin:0">{move || format!("Lịch sử chốt ({} đợt)", daily_logs.get().len())}</h3>
                                <Show when={move || !daily_logs.get().is_empty()} fallback=|| ()>
                                    <button class="btn btn--danger btn--xs" on:click={move |_| {
                                        if !confirm_action("Xóa toàn bộ lịch sử chốt kho?") {
                                            return;
                                        }
                                        spawn_local(async move {
                                            match api::clear_daily_logs().await {
                                                Ok(_) => {
                                                    reload_state();
                                                    push_toast("warning", "Đã xóa lịch sử chốt".to_string());
                                                }
                                                Err(e) => push_toast("error", e),
                                            }
                                        });
                                    }}>"🗑 Xóa lịch sử"</button>
                                </Show>
                            </div>
                            <For
                                each={move || daily_logs.get()}
                                key={|l| l.timestamp}
                                children={move |l| {
                                    let ts = l.timestamp;
                                    let used = l.used_qtys.clone();
                                    let mat_map: HashMap<String, String> = materials
                                        .get_untracked()
                                        .into_iter()
                                        .map(|m| (m.id, m.name))
                                        .collect();
                                    view! {
                                        <div style="padding:10px;border:1px solid var(--border-subtle);border-radius:var(--radius-sm);margin-bottom:8px;font-size:13px">
                                            <div style="display:flex;justify-content:space-between;align-items:center;cursor:pointer"
                                                 on:click={move |_| {
                                                     set_expanded_log_ts.update(|cur| {
                                                         if *cur == Some(ts) { *cur = None; } else { *cur = Some(ts); }
                                                     });
                                                 }}>
                                                <strong>{format!("📅 {} — {} hóa đơn đã chốt ({} loại VT)", l.date, l.results.len(), used.len())}</strong>
                                                <span style="font-size:11px;color:var(--text-secondary)">
                                                    {move || if expanded_log_ts.get() == Some(ts) { "▲ Thu gọn" } else { "▼ Xem chi tiết" }}
                                                </span>
                                            </div>
                                            <Show when={move || expanded_log_ts.get() == Some(ts)} fallback=|| ()>
                                                <div style="display:flex;flex-wrap:wrap;gap:6px;margin-top:8px;padding-top:8px;border-top:1px dashed var(--border-subtle)">
                                                    {used.iter().map(|(id, qty)| {
                                                        let name = mat_map.get(id).cloned().unwrap_or_else(|| id.clone());
                                                        view! {
                                                            <span style="font-size:12px;padding:2px 8px;border-radius:4px;background:var(--bg-tertiary);border:1px solid var(--border-default)">
                                                                {format!("{name}: -{qty}")}
                                                            </span>
                                                        }
                                                    }).collect_view()}
                                                </div>
                                            </Show>
                                        </div>
                                    }
                                }}
                            />
                        </div>
                    </Show>
                </main>
            </Show>
        </div>
    }
}

fn main() {
    leptos::mount_to_body(|| view! { <App /> });
}

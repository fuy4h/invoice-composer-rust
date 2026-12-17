use axum::{
    extract::{DefaultBodyLimit, Multipart, Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Json},
    routing::{delete, get, patch, post, put},
    Router,
};
use invoice_core::{
    compose_batch, compose_gop_don_batch, get_combo_signature, load_sample_materials,
    parse_legacy_backup_json, reroll_invoice, BatchComposeRequest, DailyLog, InvoiceResult,
    InvoiceSettings, Material, PatternEntry, RerollRequest,
};
use invoice_excel::{
    export_csv, export_inventory_xlsx, export_json, export_txt, export_xlsx,
    parse_catalog_csv_bytes, parse_excel_bytes, parse_materials_json,
};
use invoice_ocr::OcrEngine;
use invoice_storage::Storage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
struct AppState {
    storage: Storage,
    ocr: Option<Arc<OcrEngine>>,
}

#[derive(Serialize)]
struct ApiError {
    error: String,
}

fn err_resp(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<ApiError>) {
    (status, Json(ApiError { error: msg.into() }))
}

async fn health(State(st): State<AppState>) -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "engine": "Rust-Axum-ORT",
        "ocr_ready": st.ocr.is_some()
    }))
}

async fn get_state(State(st): State<AppState>) -> impl IntoResponse {
    match st.storage.get_snapshot() {
        Ok(snap) => Json(snap).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddMaterialReq {
    name: String,
    price_vnd: i64,
    #[serde(default)]
    price_vnd2: i64,
    stock: i64,
    #[serde(default = "default_unit")]
    unit: String,
}

fn default_unit() -> String {
    "cái".to_string()
}

async fn add_material(
    State(st): State<AppState>,
    Json(req): Json<AddMaterialReq>,
) -> impl IntoResponse {
    let now = chrono::Utc::now().timestamp_millis();
    let primary = if req.price_vnd > 0 {
        req.price_vnd
    } else {
        req.price_vnd2
    };
    let mat = Material {
        id: format!("mat_{now}"),
        code: req.name.clone(),
        name: req.name,
        price_vnd: req.price_vnd,
        price: req.price_vnd as f64 / 1000.0,
        price_vnd2: req.price_vnd2,
        price2: req.price_vnd2 as f64 / 1000.0,
        stock: req.stock.max(0),
        category: Material::infer_category(primary as f64 / 1000.0),
        unit: if req.unit.trim().is_empty() {
            "cái".to_string()
        } else {
            req.unit
        },
        created_at: now,
    };
    match st.storage.upsert_material(&mat) {
        Ok(_) => {
            let _ = st.storage.upsert_inventory_item(&mat);
            (StatusCode::CREATED, Json(mat)).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn delete_material(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match st.storage.delete_material(&id) {
        Ok(_) => {
            let _ = st.storage.delete_inventory_item(&id);
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateMaterialReq {
    name: String,
    #[serde(default)]
    code: String,
    price_vnd: i64,
    #[serde(default)]
    price_vnd2: i64,
    stock: i64,
    #[serde(default = "default_unit")]
    unit: String,
}

async fn update_material_handler(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateMaterialReq>,
) -> impl IntoResponse {
    let name = req.name.trim().to_string();
    if name.is_empty() || (req.price_vnd <= 0 && req.price_vnd2 <= 0) {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Tên vật tư không được trống và phải có ít nhất 1 mức giá > 0",
        )
        .into_response();
    }
    let primary = if req.price_vnd > 0 {
        req.price_vnd
    } else {
        req.price_vnd2
    };
    let code = if req.code.trim().is_empty() {
        name.clone()
    } else {
        req.code.trim().to_string()
    };
    let unit = if req.unit.trim().is_empty() {
        "cái".to_string()
    } else {
        req.unit.trim().to_string()
    };
    let mat = Material {
        id,
        code,
        name,
        price_vnd: req.price_vnd.max(0),
        price: req.price_vnd.max(0) as f64 / 1000.0,
        price_vnd2: req.price_vnd2.max(0),
        price2: req.price_vnd2.max(0) as f64 / 1000.0,
        stock: req.stock.max(0),
        category: Material::infer_category(primary as f64 / 1000.0),
        unit,
        created_at: 0,
    };
    match st.storage.update_material(&mat) {
        Ok(true) => Json(mat).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Không tìm thấy vật tư").into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn export_materials_json_handler(State(st): State<AppState>) -> impl IntoResponse {
    let mats = match st.storage.get_materials() {
        Ok(v) => v,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    let date_tag = chrono::Local::now().format("%Y%m%d").to_string();
    match serde_json::to_string_pretty(&mats) {
        Ok(json) => {
            let disp = format!("attachment; filename=\"vat_tu_{date_tag}.json\"");
            (
                [
                    (header::CONTENT_TYPE, "application/json; charset=utf-8".to_string()),
                    (header::CONTENT_DISPOSITION, disp),
                ],
                json.into_bytes(),
            )
                .into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn import_csv(State(st): State<AppState>, mut multipart: Multipart) -> impl IntoResponse {
    let mut file_bytes: Option<Vec<u8>> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if let Ok(bytes) = field.bytes().await {
            if !bytes.is_empty() {
                file_bytes = Some(bytes.to_vec());
                break;
            }
        }
    }
    let Some(bytes) = file_bytes else {
        return err_resp(StatusCode::BAD_REQUEST, "Không nhận được file CSV").into_response();
    };
    match parse_catalog_csv_bytes(&bytes) {
        Ok(mats) => {
            let mut added = 0usize;
            for m in &mats {
                if st.storage.upsert_material(m).is_ok() {
                    let _ = st.storage.upsert_inventory_item(m);
                    added += 1;
                }
            }
            Json(serde_json::json!({ "ok": true, "count": added })).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct ImportJsonReq {
    json: String,
}

async fn import_json_materials(
    State(st): State<AppState>,
    Json(req): Json<ImportJsonReq>,
) -> impl IntoResponse {
    match parse_materials_json(&req.json) {
        Ok(mats) => {
            let mut added = 0usize;
            for m in &mats {
                if st.storage.upsert_material(m).is_ok() {
                    let _ = st.storage.upsert_inventory_item(m);
                    added += 1;
                }
            }
            Json(serde_json::json!({ "ok": true, "count": added })).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

async fn clear_materials(State(st): State<AppState>) -> impl IntoResponse {
    match st.storage.clear_materials() {
        Ok(_) => {
            let _ = st.storage.clear_inventory();
            Json(serde_json::json!({ "ok": true })).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn seed_sample(State(st): State<AppState>) -> impl IntoResponse {
    let samples = load_sample_materials();
    if let Err(e) = st.storage.replace_materials(&samples) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    if let Err(e) = st.storage.replace_inventory(&samples) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    Json(serde_json::json!({ "ok": true, "count": samples.len() })).into_response()
}

async fn update_settings(
    State(st): State<AppState>,
    Json(settings): Json<InvoiceSettings>,
) -> impl IntoResponse {
    match st.storage.save_settings(&settings) {
        Ok(_) => Json(settings).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn import_excel(State(st): State<AppState>, mut multipart: Multipart) -> impl IntoResponse {
    let mut file_bytes: Option<Vec<u8>> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if let Ok(bytes) = field.bytes().await {
            if !bytes.is_empty() {
                file_bytes = Some(bytes.to_vec());
                break;
            }
        }
    }
    let Some(bytes) = file_bytes else {
        return err_resp(StatusCode::BAD_REQUEST, "Không nhận được file Excel").into_response();
    };
    match parse_excel_bytes(&bytes) {
        Ok(mats) => {
            if let Err(e) = st.storage.replace_materials(&mats) {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
            }
            if let Err(e) = st.storage.replace_inventory(&mats) {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
            }
            Json(serde_json::json!({ "ok": true, "count": mats.len(), "materials": mats }))
                .into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct BulkImportReq {
    text: String,
}

async fn import_bulk(
    State(st): State<AppState>,
    Json(req): Json<BulkImportReq>,
) -> impl IntoResponse {
    let now = chrono::Utc::now().timestamp_millis();
    let mut added = 0usize;
    for (i, line) in req.text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split('|').map(|s| s.trim()).collect();
        if parts.len() < 2 {
            continue;
        }
        let name = parts[0].to_string();
        let price_k: f64 = parts[1].parse().unwrap_or(0.0);
        let price_vnd = if price_k >= 1000.0 {
            price_k.round() as i64
        } else {
            (price_k * 1000.0).round() as i64
        };
        if price_vnd <= 0 {
            continue;
        }
        let stock: i64 = parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(100);
        let unit = parts
            .get(3)
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "cái".to_string());

        let mat = Material {
            id: format!("bulk_{now}_{i}"),
            code: name.clone(),
            name,
            price_vnd,
            price: price_vnd as f64 / 1000.0,
            price_vnd2: 0,
            price2: 0.0,
            stock: stock.max(0),
            category: Material::infer_category(price_vnd as f64 / 1000.0),
            unit,
            created_at: now + i as i64,
        };
        if st.storage.upsert_material(&mat).is_ok() {
            let _ = st.storage.upsert_inventory_item(&mat);
            added += 1;
        }
    }
    Json(serde_json::json!({ "ok": true, "added": added })).into_response()
}

#[derive(Deserialize)]
struct MigrateReq {
    json: String,
}

async fn migrate_legacy(
    State(st): State<AppState>,
    Json(req): Json<MigrateReq>,
) -> impl IntoResponse {
    match parse_legacy_backup_json(&req.json) {
        Ok(payload) => match st.storage.import_legacy_backup(payload) {
            Ok(count) => Json(serde_json::json!({ "ok": true, "imported_materials": count }))
                .into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        },
        Err(e) => err_resp(StatusCode::BAD_REQUEST, format!("JSON không hợp lệ: {e}")).into_response(),
    }
}

async fn compose_handler(
    State(st): State<AppState>,
    Json(req): Json<BatchComposeRequest>,
) -> impl IntoResponse {
    let has_groups = req.is_gop_don && !req.gop_don_groups.is_empty();
    if !has_groups && req.targets.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "Danh sách mệnh giá trống").into_response();
    }
    let materials = match st.storage.get_materials() {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    let settings = st.storage.get_settings().unwrap_or_default();
    let today = chrono::Local::now().format("%d/%m/%Y").to_string();
    let daily_used = st.storage.get_daily_material_usage_map(&today).unwrap_or_default();
    let memory = st.storage.get_composition_memory().unwrap_or_default();

    let resp = tokio::task::spawn_blocking(move || {
        if has_groups {
            compose_gop_don_batch(
                &req.gop_don_groups,
                &materials,
                &settings,
                daily_used,
                memory.reroll_away_counts,
                memory.patterns_by_target,
            )
        } else {
            compose_batch(
                &req.targets,
                &materials,
                &settings,
                daily_used,
                memory.reroll_away_counts,
                memory.patterns_by_target,
                req.is_gop_don,
            )
        }
    })
    .await;

    match resp {
        Ok(r) => Json(r).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn reroll_handler(
    State(st): State<AppState>,
    Json(req): Json<RerollRequest>,
) -> impl IntoResponse {
    let materials = match st.storage.get_materials() {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    let settings = st.storage.get_settings().unwrap_or_default();
    let today = chrono::Local::now().format("%d/%m/%Y").to_string();
    let daily_used = st.storage.get_daily_material_usage_map(&today).unwrap_or_default();
    let mut memory = st.storage.get_composition_memory().unwrap_or_default();

    for mat_id in &req.exclude_mat_ids {
        *memory.reroll_away_counts.entry(mat_id.clone()).or_insert(0) += 1;
    }
    let _ = st.storage.save_composition_memory(&memory);

    let target_vnd = (req.target * 1000.0).round() as i64;
    let patterns = memory
        .patterns_by_target
        .get(&target_vnd.to_string())
        .cloned()
        .unwrap_or_default();

    let mut ctx = invoice_core::HistoryContext::default();
    ctx.current_index = req.current_index;
    ctx.last_used = req.neighbor_last_used;
    ctx.usage_counts = req.neighbor_usage_counts;
    ctx.daily_used_counts = daily_used;
    ctx.reroll_away_counts = memory.reroll_away_counts;
    ctx.is_gop_don = req.is_gop_don;

    let res = tokio::task::spawn_blocking(move || {
        reroll_invoice(
            req.target,
            &materials,
            &settings,
            &req.exclude_mat_ids,
            &req.exclude_signatures,
            Some(&ctx),
            &patterns,
        )
    })
    .await;

    match res {
        Ok(r) => Json(r).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
struct CommitReq {
    results: Vec<InvoiceResult>,
}

async fn commit_handler(State(st): State<AppState>, Json(req): Json<CommitReq>) -> impl IntoResponse {
    let mut inventory = st.storage.get_inventory().unwrap_or_default();
    let mut used_qtys: HashMap<String, i64> = HashMap::new();
    let mut memory = st.storage.get_composition_memory().unwrap_or_default();
    let now = chrono::Utc::now().timestamp_millis();

    for res in &req.results {
        if !res.items.is_empty() {
            let target_vnd = (res.total * 1000.0).round() as i64;
            let sig = get_combo_signature(&res.items);
            if !sig.is_empty() {
                let list = memory
                    .patterns_by_target
                    .entry(target_vnd.to_string())
                    .or_default();
                if let Some(existing) = list.iter_mut().find(|p| p.sig == sig) {
                    existing.count += 1;
                    existing.last_used_at = now;
                } else {
                    list.push(PatternEntry {
                        sig,
                        count: 1,
                        last_used_at: now,
                    });
                }
            }
        }
        for item in &res.items {
            *used_qtys.entry(item.mat.id.clone()).or_insert(0) += item.qty;
            if let Some(inv) = inventory.iter_mut().find(|m| m.id == item.mat.id) {
                inv.stock = (inv.stock - item.qty).max(0);
            }
        }
    }

    let today = chrono::Local::now().format("%d/%m/%Y").to_string();
    let log = DailyLog {
        id: None,
        date: today,
        results: req.results,
        used_qtys,
        timestamp: now,
    };

    if let Err(e) = st.storage.replace_inventory(&inventory) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    // Đồng bộ tồn kho đã trừ về bảng materials để lần ghép tiếp theo nhận biết tồn kho mới
    if let Ok(mut mats) = st.storage.get_materials() {
        for m in &mut mats {
            if let Some(inv) = inventory.iter().find(|i| i.id == m.id) {
                m.stock = inv.stock;
            }
        }
        let _ = st.storage.replace_materials(&mats);
    }
    if let Err(e) = st.storage.append_daily_log(&log) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    memory.updated_at = Some(now);
    let _ = st.storage.save_composition_memory(&memory);

    Json(serde_json::json!({ "ok": true, "inventory": inventory })).into_response()
}

async fn reset_inventory(State(st): State<AppState>) -> impl IntoResponse {
    let mats = match st.storage.get_materials() {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    if let Err(e) = st.storage.replace_inventory(&mats) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    Json(serde_json::json!({ "ok": true, "inventory": mats })).into_response()
}

#[derive(Deserialize)]
struct UpdateStockReq {
    stock: i64,
}

async fn update_inventory_handler(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateStockReq>,
) -> impl IntoResponse {
    match st.storage.update_inventory_stock(&id, req.stock) {
        Ok(true) => Json(serde_json::json!({ "ok": true, "stock": req.stock.max(0) })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Không tìm thấy vật tư trong kho").into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn delete_inventory_handler(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match st.storage.delete_inventory_item(&id) {
        Ok(_) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn clear_daily_logs_handler(State(st): State<AppState>) -> impl IntoResponse {
    match st.storage.clear_daily_logs() {
        Ok(_) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn export_inventory_handler(
    State(st): State<AppState>,
    Path(fmt): Path<String>,
) -> impl IntoResponse {
    let items = match st.storage.get_inventory() {
        Ok(v) => v,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    let settings = st.storage.get_settings().unwrap_or_default();
    let date_tag = chrono::Local::now().format("%Y%m%d").to_string();

    match fmt.as_str() {
        "xlsx" => match export_inventory_xlsx(&items, settings.stock_warn_threshold) {
            Ok(bytes) => {
                let disp = format!("attachment; filename=\"ton_kho_{date_tag}.xlsx\"");
                (
                    [
                        (
                            header::CONTENT_TYPE,
                            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
                        ),
                        (header::CONTENT_DISPOSITION, disp),
                    ],
                    bytes,
                )
                    .into_response()
            }
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        },
        "json" => match serde_json::to_string_pretty(&items) {
            Ok(json) => {
                let disp = format!("attachment; filename=\"ton_kho_{date_tag}.json\"");
                (
                    [
                        (header::CONTENT_TYPE, "application/json; charset=utf-8".to_string()),
                        (header::CONTENT_DISPOSITION, disp),
                    ],
                    json.into_bytes(),
                )
                    .into_response()
            }
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        },
        _ => err_resp(StatusCode::BAD_REQUEST, "Định dạng export tồn kho không hỗ trợ").into_response(),
    }
}

async fn ocr_handler(State(st): State<AppState>, mut multipart: Multipart) -> impl IntoResponse {
    let Some(engine) = st.ocr.clone() else {
        return err_resp(
            StatusCode::SERVICE_UNAVAILABLE,
            "OCR engine chưa sẵn sàng (thiếu file model ONNX)",
        )
        .into_response();
    };

    let mut images: Vec<(String, Vec<u8>)> = Vec::new();
    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.file_name().unwrap_or("upload.png").to_string();
        if let Ok(bytes) = field.bytes().await {
            if !bytes.is_empty() {
                images.push((name, bytes.to_vec()));
            }
        }
    }

    if images.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "Danh sách ảnh trống").into_response();
    }

    let res = tokio::task::spawn_blocking(move || engine.process_bytes_batch(images)).await;
    match res {
        Ok(Ok(ocr_res)) => Json(ocr_res).into_response(),
        Ok(Err(e)) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportReq {
    results: Vec<InvoiceResult>,
    #[serde(default)]
    so_chung_tu: String,
    #[serde(default)]
    so_phieu_xuat: String,
    #[serde(default)]
    ngay_chung_tu: String,
}

async fn export_handler(
    Path(fmt): Path<String>,
    Json(req): Json<ExportReq>,
) -> impl IntoResponse {
    let raw_bh = if req.so_chung_tu.trim().is_empty() {
        "6001".to_string()
    } else {
        req.so_chung_tu
    };
    let raw_xk = if req.so_phieu_xuat.trim().is_empty() {
        "6001".to_string()
    } else {
        req.so_phieu_xuat
    };
    let date_str = if req.ngay_chung_tu.trim().is_empty() {
        chrono::Local::now().format("%d/%m/%Y").to_string()
    } else {
        req.ngay_chung_tu
    };

    match fmt.as_str() {
        "txt" => {
            let txt = export_txt(&req.results, &raw_bh, &raw_xk, &date_str);
            (
                [
                    (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
                    (header::CONTENT_DISPOSITION, "attachment; filename=\"hoadon.txt\""),
                ],
                txt.into_bytes(),
            )
                .into_response()
        }
        "csv" => match export_csv(&req.results, &raw_bh, &raw_xk, &date_str) {
            Ok(bytes) => (
                [
                    (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                    (header::CONTENT_DISPOSITION, "attachment; filename=\"hoadon.csv\""),
                ],
                bytes,
            )
                .into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        },
        "json" => match export_json(&req.results) {
            Ok(json) => (
                [
                    (header::CONTENT_TYPE, "application/json; charset=utf-8"),
                    (header::CONTENT_DISPOSITION, "attachment; filename=\"hoadon.json\""),
                ],
                json.into_bytes(),
            )
                .into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        },
        "xlsx" => match export_xlsx(&req.results, &raw_bh, &raw_xk, &date_str) {
            Ok(bytes) => (
                [
                    (
                        header::CONTENT_TYPE,
                        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                    ),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"mau_ban_hang.xlsx\"",
                    ),
                ],
                bytes,
            )
                .into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        },
        _ => err_resp(StatusCode::BAD_REQUEST, "Định dạng export không hỗ trợ").into_response(),
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let db_path = std::env::var("DB_PATH").unwrap_or_else(|_| "data/hoadon.db".to_string());
    let models_dir = PathBuf::from(std::env::var("MODELS_DIR").unwrap_or_else(|_| "models".to_string()));
    let dist_dir = PathBuf::from(std::env::var("DIST_DIR").unwrap_or_else(|_| "dist".to_string()));
    let public_dir = PathBuf::from(std::env::var("PUBLIC_DIR").unwrap_or_else(|_| "public".to_string()));
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8000);

    let storage = Storage::open(&db_path).expect("Không thể khởi tạo SQLite DB");
    let ocr = match OcrEngine::load(&models_dir) {
        Ok(engine) => {
            tracing::info!("✅ Đã nạp mô hình PaddleOCR ONNX từ {:?}", models_dir);
            Some(Arc::new(engine))
        }
        Err(e) => {
            tracing::warn!("⚠️ Không thể nạp OCR engine: {}", e);
            None
        }
    };

    let state = AppState { storage, ocr };

    let api = Router::new()
        .route("/health", get(health))
        .route("/state", get(get_state))
        .route("/materials", post(add_material).delete(clear_materials))
        .route("/materials/:id", put(update_material_handler).delete(delete_material))
        .route("/materials/seed-sample", post(seed_sample))
        .route("/settings", put(update_settings))
        .route("/import-excel", post(import_excel))
        .route("/import-csv", post(import_csv))
        .route("/import-json", post(import_json_materials))
        .route("/import-bulk", post(import_bulk))
        .route("/migrate-legacy", post(migrate_legacy))
        .route("/compose", post(compose_handler))
        .route("/reroll", post(reroll_handler))
        .route("/commit", post(commit_handler))
        .route("/inventory/reset", post(reset_inventory))
        .route("/inventory/:id", patch(update_inventory_handler).delete(delete_inventory_handler))
        .route("/daily-logs", delete(clear_daily_logs_handler))
        .route("/export/materials/json", get(export_materials_json_handler))
        .route("/export/inventory/:format", get(export_inventory_handler))
        .route("/ocr", post(ocr_handler))
        .route("/export/:format", post(export_handler));

    let index_html = dist_dir.join("index.html");
    let app = Router::new()
        .nest("/api", api)
        .nest_service("/public", ServeDir::new(&public_dir))
        .fallback_service(ServeDir::new(&dist_dir).not_found_service(ServeFile::new(index_html)))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .layer(CorsLayer::permissive())
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!("🚀 HoaDon Composer (Rust) đang chạy tại http://0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

use gloo_net::http::Request;
use invoice_core::{
    AppStateSnapshot, BatchComposeRequest, BatchComposeResponse, InvoiceResult, InvoiceSettings,
    Material, OcrResult, RerollRequest,
};
use serde::{Deserialize, Serialize};
use wasm_bindgen::JsCast;
use web_sys::{Blob, BlobPropertyBag, File, FormData, HtmlAnchorElement, Url};

#[derive(Deserialize)]
struct ErrBody {
    error: String,
}

async fn parse_err(resp: gloo_net::http::Response) -> String {
    let status = resp.status();
    if let Ok(eb) = resp.json::<ErrBody>().await {
        eb.error
    } else {
        format!("HTTP {status}")
    }
}

fn trigger_download(bytes: &[u8], filename: &str) -> Result<(), String> {
    let u8_arr = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::new();
    parts.push(&u8_arr);
    let bag = BlobPropertyBag::new();
    let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &bag)
        .map_err(|e| format!("{e:?}"))?;
    let url = Url::create_object_url_with_blob(&blob).map_err(|e| format!("{e:?}"))?;
    let doc = web_sys::window().unwrap().document().unwrap();
    let a = doc
        .create_element("a")
        .unwrap()
        .dyn_into::<HtmlAnchorElement>()
        .unwrap();
    a.set_href(&url);
    a.set_download(filename);
    a.click();
    let _ = Url::revoke_object_url(&url);
    Ok(())
}

pub async fn fetch_state() -> Result<AppStateSnapshot, String> {
    let resp = Request::get("/api/state")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<AppStateSnapshot>()
        .await
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MaterialPayload {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    price_vnd: i64,
    price_vnd2: i64,
    stock: i64,
    unit: String,
}

pub async fn add_material(
    name: String,
    price_vnd: i64,
    price_vnd2: i64,
    stock: i64,
    unit: String,
) -> Result<Material, String> {
    let resp = Request::post("/api/materials")
        .json(&MaterialPayload {
            name,
            code: None,
            price_vnd,
            price_vnd2,
            stock,
            unit,
        })
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<Material>().await.map_err(|e| e.to_string())
}

pub async fn update_material(
    id: &str,
    name: String,
    code: String,
    price_vnd: i64,
    price_vnd2: i64,
    stock: i64,
    unit: String,
) -> Result<Material, String> {
    let resp = Request::put(&format!("/api/materials/{id}"))
        .json(&MaterialPayload {
            name,
            code: Some(code),
            price_vnd,
            price_vnd2,
            stock,
            unit,
        })
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<Material>().await.map_err(|e| e.to_string())
}

pub async fn delete_material(id: &str) -> Result<(), String> {
    let resp = Request::delete(&format!("/api/materials/{id}"))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    Ok(())
}

pub async fn clear_materials() -> Result<(), String> {
    let resp = Request::delete("/api/materials")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    Ok(())
}

pub async fn seed_sample() -> Result<usize, String> {
    #[derive(Deserialize)]
    struct SeedResp {
        count: usize,
    }
    let resp = Request::post("/api/materials/seed-sample")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<SeedResp>()
        .await
        .map(|r| r.count)
        .map_err(|e| e.to_string())
}

pub async fn save_settings(settings: &InvoiceSettings) -> Result<(), String> {
    let resp = Request::put("/api/settings")
        .json(settings)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    Ok(())
}

pub async fn import_excel(file: File) -> Result<usize, String> {
    #[derive(Deserialize)]
    struct Resp {
        count: usize,
    }
    let form = FormData::new().map_err(|e| format!("{e:?}"))?;
    form.append_with_blob("file", &file)
        .map_err(|e| format!("{e:?}"))?;
    let resp = Request::post("/api/import-excel")
        .body(form)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<Resp>()
        .await
        .map(|r| r.count)
        .map_err(|e| e.to_string())
}

pub async fn import_csv(file: File) -> Result<usize, String> {
    #[derive(Deserialize)]
    struct Resp {
        count: usize,
    }
    let form = FormData::new().map_err(|e| format!("{e:?}"))?;
    form.append_with_blob("file", &file)
        .map_err(|e| format!("{e:?}"))?;
    let resp = Request::post("/api/import-csv")
        .body(form)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<Resp>()
        .await
        .map(|r| r.count)
        .map_err(|e| e.to_string())
}

pub async fn import_json_materials(json: String) -> Result<usize, String> {
    #[derive(Serialize)]
    struct Req {
        json: String,
    }
    #[derive(Deserialize)]
    struct Resp {
        count: usize,
    }
    let resp = Request::post("/api/import-json")
        .json(&Req { json })
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<Resp>()
        .await
        .map(|r| r.count)
        .map_err(|e| e.to_string())
}

pub async fn import_bulk(text: String) -> Result<usize, String> {
    #[derive(Serialize)]
    struct Req {
        text: String,
    }
    #[derive(Deserialize)]
    struct Resp {
        added: usize,
    }
    let resp = Request::post("/api/import-bulk")
        .json(&Req { text })
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<Resp>()
        .await
        .map(|r| r.added)
        .map_err(|e| e.to_string())
}

pub async fn migrate_legacy(json: String) -> Result<usize, String> {
    #[derive(Serialize)]
    struct Req {
        json: String,
    }
    #[derive(Deserialize)]
    struct Resp {
        imported_materials: usize,
    }
    let resp = Request::post("/api/migrate-legacy")
        .json(&Req { json })
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<Resp>()
        .await
        .map(|r| r.imported_materials)
        .map_err(|e| e.to_string())
}

pub async fn compose_batch(
    targets: Vec<f64>,
    is_gop_don: bool,
    gop_don_groups: Vec<Vec<f64>>,
) -> Result<BatchComposeResponse, String> {
    let resp = Request::post("/api/compose")
        .json(&BatchComposeRequest {
            targets,
            is_gop_don,
            gop_don_groups,
        })
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<BatchComposeResponse>()
        .await
        .map_err(|e| e.to_string())
}

pub async fn reroll(req: RerollRequest) -> Result<InvoiceResult, String> {
    let resp = Request::post("/api/reroll")
        .json(&req)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<InvoiceResult>()
        .await
        .map_err(|e| e.to_string())
}

pub async fn commit_results(results: Vec<InvoiceResult>) -> Result<(), String> {
    #[derive(Serialize)]
    struct Req {
        results: Vec<InvoiceResult>,
    }
    let resp = Request::post("/api/commit")
        .json(&Req { results })
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    Ok(())
}

pub async fn reset_inventory() -> Result<(), String> {
    let resp = Request::post("/api/inventory/reset")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    Ok(())
}

pub async fn update_inventory_stock(id: &str, stock: i64) -> Result<(), String> {
    #[derive(Serialize)]
    struct Req {
        stock: i64,
    }
    let resp = Request::patch(&format!("/api/inventory/{id}"))
        .json(&Req { stock })
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    Ok(())
}

pub async fn delete_inventory_item(id: &str) -> Result<(), String> {
    let resp = Request::delete(&format!("/api/inventory/{id}"))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    Ok(())
}

pub async fn clear_daily_logs() -> Result<(), String> {
    let resp = Request::delete("/api/daily-logs")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    Ok(())
}

pub async fn download_materials_json() -> Result<(), String> {
    let resp = Request::get("/api/export/materials/json")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    let bytes = resp.binary().await.map_err(|e| e.to_string())?;
    trigger_download(&bytes, "vat_tu.json")
}

pub async fn download_inventory_export(fmt: &str) -> Result<(), String> {
    let resp = Request::get(&format!("/api/export/inventory/{fmt}"))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    let bytes = resp.binary().await.map_err(|e| e.to_string())?;
    trigger_download(&bytes, &format!("ton_kho.{fmt}"))
}

pub async fn ocr_images(files: Vec<File>) -> Result<OcrResult, String> {
    let form = FormData::new().map_err(|e| format!("{e:?}"))?;
    for f in files {
        form.append_with_blob("images", &f)
            .map_err(|e| format!("{e:?}"))?;
    }
    let resp = Request::post("/api/ocr")
        .body(form)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    resp.json::<OcrResult>().await.map_err(|e| e.to_string())
}

pub async fn download_export(
    fmt: &str,
    results: Vec<InvoiceResult>,
    so_chung_tu: String,
    so_phieu_xuat: String,
    ngay_chung_tu: String,
) -> Result<(), String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        results: Vec<InvoiceResult>,
        so_chung_tu: String,
        so_phieu_xuat: String,
        ngay_chung_tu: String,
    }
    let resp = Request::post(&format!("/api/export/{fmt}"))
        .json(&Req {
            results,
            so_chung_tu,
            so_phieu_xuat,
            ngay_chung_tu,
        })
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(parse_err(resp).await);
    }
    let bytes = resp.binary().await.map_err(|e| e.to_string())?;
    let filename = if fmt == "xlsx" {
        "mau_ban_hang.xlsx".to_string()
    } else {
        format!("hoadon.{fmt}")
    };
    trigger_download(&bytes, &filename)
}

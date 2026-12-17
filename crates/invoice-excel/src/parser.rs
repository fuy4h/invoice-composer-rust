use anyhow::{anyhow, Result};
use calamine::{open_workbook_auto_from_rs, Data, Reader};
use invoice_core::Material;
use std::io::Cursor;

fn cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) => {
            if (*f - f.round()).abs() < 1e-6 {
                format!("{}", f.round() as i64)
            } else {
                format!("{f}")
            }
        }
        Data::Int(i) => format!("{i}"),
        Data::Bool(b) => format!("{b}"),
        Data::DateTime(dt) => format!("{dt}"),
        Data::DateTimeIso(s) => s.clone(),
        Data::DurationIso(s) => s.clone(),
        Data::Error(_) => String::new(),
    }
}

pub fn parse_price_str_vnd(raw: &str) -> i64 {
    let mut s: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    if s.is_empty() {
        return 0;
    }

    let dot_count = s.matches('.').count();
    let comma_count = s.matches(',').count();

    if dot_count > 1 {
        s = s.replace('.', "");
    } else if dot_count == 1 {
        if let Some((_, frac)) = s.split_once('.') {
            if frac.len() == 3 && frac.chars().all(|c| c.is_ascii_digit()) {
                s = s.replace('.', "");
            }
        }
    }

    if comma_count > 1 {
        s = s.replace(',', "");
    } else if comma_count == 1 {
        if let Some((_, frac)) = s.split_once(',') {
            if frac.len() == 3 && frac.chars().all(|c| c.is_ascii_digit()) {
                s = s.replace(',', "");
            } else {
                s = s.replace(',', ".");
            }
        }
    }

    let Ok(val) = s.parse::<f64>() else {
        return 0;
    };
    if val <= 0.0 || val.is_nan() {
        return 0;
    }
    if val >= 1000.0 {
        val.round() as i64
    } else {
        (val * 1000.0).round() as i64
    }
}

fn parse_price_vnd(cell: &Data) -> i64 {
    match cell {
        Data::Float(f) => {
            if *f <= 0.0 || f.is_nan() {
                0
            } else if *f >= 1000.0 {
                f.round() as i64
            } else {
                (f * 1000.0).round() as i64
            }
        }
        Data::Int(i) => {
            if *i <= 0 {
                0
            } else if *i >= 1000 {
                *i
            } else {
                *i * 1000
            }
        }
        Data::String(s) => parse_price_str_vnd(s),
        _ => 0,
    }
}

fn parse_stock(cell: &Data) -> i64 {
    match cell {
        Data::Float(f) => (*f).max(0.0).floor() as i64,
        Data::Int(i) => (*i).max(0),
        Data::String(s) => {
            let cleaned: String = s
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                .collect();
            cleaned
                .parse::<f64>()
                .unwrap_or(0.0)
                .max(0.0)
                .floor() as i64
        }
        _ => 0,
    }
}

/// Parse an Excel file (.xlsx, .xls) into Material records.
/// Strict price rule:
/// - Giá bán 1 = Column I (index 8) -> price_vnd
/// - Giá bán 2 = Column H (index 7) -> price_vnd2
pub fn parse_excel_bytes(bytes: &[u8]) -> Result<Vec<Material>> {
    let cursor = Cursor::new(bytes);
    let mut workbook = open_workbook_auto_from_rs(cursor)
        .map_err(|e| anyhow!("Không thể đọc file Excel: {e}"))?;

    let sheet_names = workbook.sheet_names().to_vec();
    if sheet_names.is_empty() {
        return Err(anyhow!("File Excel không chứa bất kỳ sheet nào"));
    }

    let range = workbook
        .worksheet_range(&sheet_names[0])
        .map_err(|e| anyhow!("Lỗi đọc sheet đầu tiên: {e}"))?;

    let rows: Vec<Vec<Data>> = range.rows().map(|r| r.to_vec()).collect();
    if rows.is_empty() {
        return Err(anyhow!("Sheet Excel trống"));
    }

    let mut name_col: Option<usize> = None;
    let mut code_col: Option<usize> = None;
    let mut stock_col: Option<usize> = None;
    let mut unit_col: Option<usize> = None;
    let mut header_row_idx: Option<usize> = None;

    for (r, row) in rows.iter().take(15).enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let val = cell_to_string(cell).to_lowercase();
            if val.is_empty() {
                continue;
            }
            if name_col.is_none()
                && (val == "tên"
                    || val == "tên vật tư"
                    || val == "tên hàng hóa"
                    || val == "diễn giải"
                    || val.contains("tên vthh"))
            {
                name_col = Some(c);
                header_row_idx = Some(r);
            } else if code_col.is_none()
                && (val == "mã"
                    || val == "mã vật tư"
                    || val == "mã hàng"
                    || val.contains("mã vthh"))
            {
                code_col = Some(c);
            } else if stock_col.is_none()
                && (val.contains("tồn") || val.contains("số lượng") || val == "sl")
            {
                stock_col = Some(c);
            } else if unit_col.is_none()
                && (val.contains("đơn vị") || val.contains("đvt") || val == "đvt chính")
            {
                unit_col = Some(c);
            }
        }
        if name_col.is_some() && stock_col.is_some() {
            break;
        }
    }

    let name_col = name_col.unwrap_or(2);
    let code_col = code_col.unwrap_or(1);
    let unit_col = unit_col.unwrap_or(5);
    let stock_col = stock_col.unwrap_or(6);

    const PRICE1_COL: usize = 8; // Column I
    const PRICE2_COL: usize = 7; // Column H
    let start_row = header_row_idx.map(|r| r + 1).unwrap_or(0);

    let mut materials = Vec::new();
    let now = chrono::Utc::now().timestamp_millis();

    for (i, row) in rows.iter().enumerate().skip(start_row) {
        if row.is_empty() {
            continue;
        }
        let raw_name = row
            .get(name_col)
            .map(cell_to_string)
            .filter(|s| !s.is_empty())
            .or_else(|| row.get(code_col).map(cell_to_string))
            .unwrap_or_default();
        if raw_name.is_empty() {
            continue;
        }

        let lower = raw_name.to_lowercase();
        if lower == "tên"
            || lower.contains("vật tư hàng hóa")
            || lower == "stt"
            || lower == "mã"
            || lower.contains("hướng dẫn")
        {
            continue;
        }

        let code = row
            .get(code_col)
            .map(cell_to_string)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| raw_name.clone());
        let unit = row
            .get(unit_col)
            .map(cell_to_string)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "cái".to_string());
        let stock = row.get(stock_col).map(parse_stock).unwrap_or(0);

        let price1_vnd = row.get(PRICE1_COL).map(parse_price_vnd).unwrap_or(0);
        let price2_vnd = row.get(PRICE2_COL).map(parse_price_vnd).unwrap_or(0);

        if price1_vnd <= 0 && price2_vnd <= 0 {
            continue;
        }

        let primary_vnd = if price1_vnd > 0 { price1_vnd } else { price2_vnd };
        let primary_k = (primary_vnd as f64) / 1000.0;

        materials.push(Material {
            id: format!("xls_{now}_{i}"),
            code,
            name: raw_name,
            price_vnd: price1_vnd,
            price: (price1_vnd as f64) / 1000.0,
            price_vnd2: price2_vnd,
            price2: (price2_vnd as f64) / 1000.0,
            stock,
            category: Material::infer_category(primary_k),
            unit,
            created_at: now + (i as i64),
        });
    }

    Ok(materials)
}

/// Parse a CSV catalog file (.csv) into Material records.
/// Supports both MISA catalog format (Name, Code, Unit, Stock, Price1/Price2) and simple CSVs.
pub fn parse_catalog_csv_bytes(bytes: &[u8]) -> Result<Vec<Material>> {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.trim_start_matches('\u{feff}');
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(trimmed.as_bytes());

    let mut rows: Vec<Vec<String>> = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| anyhow!("Lỗi đọc CSV: {e}"))?;
        rows.push(rec.iter().map(|s| s.trim().to_string()).collect());
    }
    if rows.is_empty() {
        return Err(anyhow!("File CSV trống"));
    }

    let mut name_col: Option<usize> = None;
    let mut code_col: Option<usize> = None;
    let mut stock_col: Option<usize> = None;
    let mut unit_col: Option<usize> = None;
    let mut price1_col: Option<usize> = None;
    let mut price2_col: Option<usize> = None;
    let mut header_row_idx: Option<usize> = None;

    for (r, row) in rows.iter().take(15).enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let val = cell.to_lowercase();
            if val.is_empty() {
                continue;
            }
            if name_col.is_none()
                && (val == "tên"
                    || val == "tên vật tư"
                    || val == "tên hàng hóa"
                    || val == "diễn giải"
                    || val.contains("tên vthh"))
            {
                name_col = Some(c);
                header_row_idx = Some(r);
            } else if code_col.is_none()
                && (val == "mã" || val == "mã vật tư" || val == "mã hàng" || val.contains("mã vthh"))
            {
                code_col = Some(c);
            } else if stock_col.is_none()
                && (val.contains("tồn") || val.contains("số lượng") || val == "sl")
            {
                stock_col = Some(c);
            } else if unit_col.is_none()
                && (val.contains("đơn vị") || val.contains("đvt") || val == "đvt chính")
            {
                unit_col = Some(c);
            } else if price1_col.is_none()
                && (val.contains("giá bán 1") || val == "giá bán" || val == "đơn giá" || val == "giá")
            {
                price1_col = Some(c);
            } else if price2_col.is_none() && val.contains("giá bán 2") {
                price2_col = Some(c);
            }
        }
        if name_col.is_some() && (price1_col.is_some() || stock_col.is_some()) {
            break;
        }
    }

    let name_col = name_col.unwrap_or(2);
    let code_col = code_col.unwrap_or(1);
    let unit_col = unit_col.unwrap_or(5);
    let stock_col = stock_col.unwrap_or(6);
    let price1_col = price1_col.unwrap_or(8);
    let price2_col = price2_col.unwrap_or(7);
    let start_row = header_row_idx.map(|r| r + 1).unwrap_or(0);

    let now = chrono::Utc::now().timestamp_millis();
    let mut materials = Vec::new();

    for (i, row) in rows.iter().enumerate().skip(start_row) {
        if row.is_empty() {
            continue;
        }
        let raw_name = row
            .get(name_col)
            .filter(|s| !s.is_empty())
            .or_else(|| row.get(code_col).filter(|s| !s.is_empty()))
            .cloned()
            .unwrap_or_default();
        if raw_name.is_empty() {
            continue;
        }
        let lower = raw_name.to_lowercase();
        if lower == "tên"
            || lower.contains("vật tư hàng hóa")
            || lower == "stt"
            || lower == "mã"
            || lower.contains("hướng dẫn")
        {
            continue;
        }

        let code = row
            .get(code_col)
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| raw_name.clone());
        let unit = row
            .get(unit_col)
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| "cái".to_string());
        let stock = row
            .get(stock_col)
            .map(|s| {
                let cleaned: String = s
                    .chars()
                    .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
                    .collect();
                cleaned.parse::<f64>().unwrap_or(0.0).max(0.0).floor() as i64
            })
            .unwrap_or(0);

        let price1_vnd = row
            .get(price1_col)
            .map(|s| parse_price_str_vnd(s))
            .unwrap_or(0);
        let price2_vnd = if price2_col != price1_col {
            row.get(price2_col)
                .map(|s| parse_price_str_vnd(s))
                .unwrap_or(0)
        } else {
            0
        };

        if price1_vnd <= 0 && price2_vnd <= 0 {
            continue;
        }
        let primary_vnd = if price1_vnd > 0 { price1_vnd } else { price2_vnd };
        let primary_k = (primary_vnd as f64) / 1000.0;

        materials.push(Material {
            id: format!("csv_{now}_{i}"),
            code,
            name: raw_name,
            price_vnd: price1_vnd,
            price: (price1_vnd as f64) / 1000.0,
            price_vnd2: price2_vnd,
            price2: (price2_vnd as f64) / 1000.0,
            stock,
            category: Material::infer_category(primary_k),
            unit,
            created_at: now + (i as i64),
        });
    }

    if materials.is_empty() {
        return Err(anyhow!("Không tìm thấy vật tư hợp lệ (có giá > 0) trong file CSV"));
    }
    Ok(materials)
}

/// Parse a JSON array of materials (supports both Rust & legacy JS formats).
pub fn parse_materials_json(raw: &str) -> Result<Vec<Material>> {
    let val: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| anyhow!("JSON không hợp lệ: {e}"))?;
    let arr = val
        .as_array()
        .ok_or_else(|| anyhow!("File JSON cần là một mảng vật tư ([...])"))?;

    let now = chrono::Utc::now().timestamp_millis();
    let mut materials = Vec::new();

    for (i, item) in arr.iter().enumerate() {
        let Some(name) = item.get("name").and_then(|v| v.as_str()).map(str::trim) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let price1_vnd = item
            .get("priceVND")
            .or_else(|| item.get("priceVnd"))
            .or_else(|| item.get("price_vnd"))
            .and_then(|v| v.as_f64())
            .map(|f| f.round() as i64)
            .unwrap_or_else(|| {
                let p = item.get("price").and_then(|v| v.as_f64()).unwrap_or(0.0);
                if p >= 1000.0 {
                    p.round() as i64
                } else {
                    (p * 1000.0).round() as i64
                }
            });
        let price2_vnd = item
            .get("priceVND2")
            .or_else(|| item.get("priceVnd2"))
            .or_else(|| item.get("price_vnd2"))
            .and_then(|v| v.as_f64())
            .map(|f| f.round() as i64)
            .unwrap_or_else(|| {
                let p = item.get("price2").and_then(|v| v.as_f64()).unwrap_or(0.0);
                if p >= 1000.0 {
                    p.round() as i64
                } else {
                    (p * 1000.0).round() as i64
                }
            });
        if price1_vnd <= 0 && price2_vnd <= 0 {
            continue;
        }
        let primary_vnd = if price1_vnd > 0 { price1_vnd } else { price2_vnd };
        let id = item
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("json_{now}_{i}"));
        let code = item
            .get("code")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(name)
            .to_string();
        let unit = item
            .get("unit")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("cái")
            .to_string();
        let stock = item
            .get("stock")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .max(0);
        let created_at = item
            .get("createdAt")
            .or_else(|| item.get("created_at"))
            .and_then(|v| v.as_i64())
            .unwrap_or(now + i as i64);

        materials.push(Material {
            id,
            code,
            name: name.to_string(),
            price_vnd: price1_vnd,
            price: price1_vnd as f64 / 1000.0,
            price_vnd2: price2_vnd,
            price2: price2_vnd as f64 / 1000.0,
            stock,
            category: Material::infer_category(primary_vnd as f64 / 1000.0),
            unit,
            created_at,
        });
    }

    if materials.is_empty() {
        return Err(anyhow!("Không tìm thấy vật tư hợp lệ trong file JSON"));
    }
    Ok(materials)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_price_str_vnd_formats() {
        assert_eq!(parse_price_str_vnd("1.250.000"), 1_250_000);
        assert_eq!(parse_price_str_vnd("1,250,000"), 1_250_000);
        assert_eq!(parse_price_str_vnd("68.000"), 68_000);
        assert_eq!(parse_price_str_vnd("68,000"), 68_000);
        assert_eq!(parse_price_str_vnd("68.5"), 68_500);
        assert_eq!(parse_price_str_vnd("68,5"), 68_500);
        assert_eq!(parse_price_str_vnd("68"), 68_000);
        assert_eq!(parse_price_str_vnd("0"), 0);
    }

    #[test]
    fn test_parse_catalog_csv_and_json() {
        let csv_data = "Mã,Tên vật tư,ĐVT,Tồn,Giá bán 1,Giá bán 2\nVT01,Ống nhựa PVC,cái,120,\"1.250.000\",\"1.200.000\"\nVT02,Keo dán,lọ,50,25.000,0\n";
        let mats = parse_catalog_csv_bytes(csv_data.as_bytes()).unwrap();
        assert_eq!(mats.len(), 2);
        assert_eq!(mats[0].price_vnd, 1_250_000);
        assert_eq!(mats[0].price_vnd2, 1_200_000);
        assert_eq!(mats[1].price_vnd, 25_000);

        let json_data = r#"[{"name":"Băng keo","price":15,"price2":12,"stock":200,"unit":"cuộn"}]"#;
        let jmats = parse_materials_json(json_data).unwrap();
        assert_eq!(jmats.len(), 1);
        assert_eq!(jmats[0].price_vnd, 15_000);
        assert_eq!(jmats[0].price_vnd2, 12_000);
    }
}

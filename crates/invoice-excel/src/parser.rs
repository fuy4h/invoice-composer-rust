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

fn parse_price_vnd(cell: &Data) -> i64 {
    let raw_f = match cell {
        Data::Float(f) => Some(*f),
        Data::Int(i) => Some(*i as f64),
        Data::String(s) => {
            let cleaned: String = s.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
            cleaned.parse::<f64>().ok()
        }
        _ => None,
    };
    let Some(val) = raw_f else {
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

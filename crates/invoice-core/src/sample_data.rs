use crate::models::Material;

pub const RAW_CATALOG_CSV: &str = include_str!("../../../data/sample_catalog.csv");

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    current.push('"');
                    chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                fields.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(c),
        }
    }
    fields.push(current.trim().to_string());
    fields
}

fn parse_num_vnd(raw: &str) -> i64 {
    let cleaned: String = raw.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    if cleaned.is_empty() {
        return 0;
    }
    cleaned.parse::<f64>().unwrap_or(0.0).round() as i64
}

/// Parses `RAW_CATALOG_CSV` (format MISA: col 1=code, 2=name, 5=unit, 6=stock, 7=price2(H), 8=price1(I))
pub fn load_sample_materials() -> Vec<Material> {
    let mut materials = Vec::new();
    let mut idx = 0usize;

    for (line_no, line) in RAW_CATALOG_CSV.lines().enumerate() {
        if line_no <= 3 || line.trim().is_empty() {
            continue;
        }
        let cols = parse_csv_line(line);
        if cols.len() < 9 {
            continue;
        }
        let code = cols[1].trim();
        let name = cols[2].trim();
        if name.is_empty() {
            continue;
        }

        let unit = if cols[5].trim().is_empty() {
            "cái".to_string()
        } else {
            cols[5].trim().to_string()
        };
        let stock = parse_num_vnd(&cols[6]).max(0);
        let price2_vnd = parse_num_vnd(&cols[7]);
        let price1_vnd = parse_num_vnd(&cols[8]);

        if price1_vnd <= 0 && price2_vnd <= 0 {
            continue;
        }

        let primary_vnd = if price1_vnd > 0 { price1_vnd } else { price2_vnd };
        let primary_k = (primary_vnd as f64) / 1000.0;
        idx += 1;

        materials.push(Material {
            id: format!("sample_{idx}"),
            code: if code.is_empty() { name.to_string() } else { code.to_string() },
            name: name.to_string(),
            price_vnd: price1_vnd,
            price: (price1_vnd as f64) / 1000.0,
            price_vnd2: price2_vnd,
            price2: (price2_vnd as f64) / 1000.0,
            stock,
            category: Material::infer_category(primary_k),
            unit,
            created_at: 1700000000000 + (idx as i64),
        });
    }

    materials
}

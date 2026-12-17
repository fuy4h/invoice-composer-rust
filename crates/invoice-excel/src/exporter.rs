use anyhow::Result;
use invoice_core::{format_vnd_number, format_voucher_code, InvoiceResult, Material};
use rust_xlsxwriter::{Format, Workbook};

pub fn export_txt(results: &[InvoiceResult], raw_bh: &str, raw_xk: &str, date_str: &str) -> String {
    let mut out = String::new();
    out.push_str("=== BÁO CÁO LẮP GHÉP HÓA ĐƠN ===\n");
    out.push_str(&format!("Ngày chứng từ: {date_str}\n\n"));
    for (idx, res) in results.iter().enumerate() {
        let code_bh = format_voucher_code("BH", raw_bh, 6001, idx);
        let code_xk = format_voucher_code("XK", raw_xk, 6001, idx);
        out.push_str(&format!(
            "Hóa đơn #{} [{code_bh} / {code_xk}]: Tổng {}k VND | {}\n",
            idx + 1,
            res.total,
            res.message
        ));
        for it in &res.items {
            out.push_str(&format!(
                "  - {} ({}) × {} @ {}đ = {}đ\n",
                it.mat.name,
                it.mat.unit,
                it.qty,
                format_vnd_number(it.unit_price_vnd),
                format_vnd_number(it.subtotal_vnd)
            ));
        }
        out.push('\n');
    }
    out
}

pub fn export_csv(results: &[InvoiceResult], raw_bh: &str, raw_xk: &str, date_str: &str) -> Result<Vec<u8>> {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record([
        "Hóa Đơn",
        "Ngày CT",
        "Số chứng từ",
        "Số phiếu xuất",
        "Mã VT",
        "Tên Vật Tư",
        "ĐVT",
        "SL",
        "Đơn Giá (VND)",
        "Thành Tiền (VND)",
    ])?;
    for (idx, res) in results.iter().enumerate() {
        let hd = format!("HĐ #{}", idx + 1);
        let code_bh = format_voucher_code("BH", raw_bh, 6001, idx);
        let code_xk = format_voucher_code("XK", raw_xk, 6001, idx);
        for it in &res.items {
            wtr.write_record([
                hd.as_str(),
                date_str,
                code_bh.as_str(),
                code_xk.as_str(),
                it.mat.code.as_str(),
                it.mat.name.as_str(),
                it.mat.unit.as_str(),
                &it.qty.to_string(),
                &it.unit_price_vnd.to_string(),
                &it.subtotal_vnd.to_string(),
            ])?;
        }
    }
    Ok(wtr.into_inner()?)
}

pub fn export_json(results: &[InvoiceResult]) -> Result<String> {
    Ok(serde_json::to_string_pretty(results)?)
}

/// Export results matching the exact MISA AMIS "mau_ban_hang" format as XLSX (53 columns, 8 header rows).
pub fn export_xlsx(
    results: &[InvoiceResult],
    raw_bh: &str,
    raw_xk: &str,
    date_str: &str,
) -> Result<Vec<u8>> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("mau_ban_hang")?;

    sheet.write_string(
        0,
        0,
        "FILE MẪU CHỨNG TỪ BÁN HÀNG ĐỂ NHẬP VÀO PHẦN MỀM AMIS ACCOUNTING",
    )?;
    sheet.write_string(1, 0, "Hướng dẫn:")?;
    sheet.write_string(2, 0, "- Điền dữ liệu vào các cột tương ứng trên file này")?;
    sheet.write_string(3, 0, "- Các cột có dấu (*) là những cột bắt buộc")?;
    sheet.write_string(
        4,
        0,
        "- Nếu muốn nhập nhiều thông tin hơn người dùng có thể tải mẫu đầy đủ/hoặc tự thêm cột trên mẫu cơ bản",
    )?;
    sheet.write_string(5, 0, "- Các dòng dữ liệu phía dưới chỉ là ví dụ minh họa")?;

    sheet.write_string(6, 32, "Chi tiết hàng tiền")?;
    sheet.write_string(6, 50, "Chi tiết giá vốn")?;

    let headers = [
        "Hình thức bán hàng",
        "Phương thức thanh toán",
        "Kiêm phiếu xuất kho",
        "Lập kèm hóa đơn",
        "Là hóa đơn từ máy tính tiền",
        "Đã lập hóa đơn",
        "Ngày hạch toán (*)",
        "Ngày chứng từ (*)",
        "Số chứng từ (*)",
        "Số phiếu xuất",
        "Mẫu số HĐ",
        "Ký hiệu HĐ",
        "Số hóa đơn",
        "Ngày hóa đơn",
        "Mã khách hàng",
        "Tên khách hàng",
        "Địa chỉ",
        "Mã số thuế",
        "Đơn vị giao đại lý",
        "Người nộp",
        "Nộp vào TK",
        "Diễn giải/Lý do nộp",
        "Lý do xuất",
        "Mã nhân viên bán hàng",
        "Số đơn hàng Online",
        "Mã gian hàng Online",
        "Tên gian hàng Online",
        "Sàn/Kênh bán hàng Online",
        "Số chứng từ kèm theo (Phiếu thu)",
        "Số chứng từ kèm theo (Phiếu xuất)",
        "Hạn thanh toán",
        " Có phát sinh giảm 20% thuế GTGT",
        "Mã hàng (*)",
        "Tên hàng",
        "Là dòng ghi chú",
        "Hàng khuyến mại",
        "ĐVT",
        "Số lượng",
        "Đơn giá",
        "Thành tiền",
        "Tỷ lệ CK (%)",
        "Tiền chiết khấu",
        "Nhóm ngành nghề",
        "Biển kiểm soát",
        "Mã khoản mục chi phí",
        "Mã đơn vị",
        "Số đơn đặt hàng",
        "Mã thống kê",
        "CP không hợp lý",
        "Mã kho",
        "Đơn giá vốn",
        "Tiền vốn",
        "Không cập nhật giá xuất",
    ];
    for (col, title) in headers.iter().enumerate() {
        sheet.write_string(7, col as u16, *title)?;
    }

    let mut row: u32 = 8;
    for (idx, res) in results.iter().enumerate() {
        let code_bh = format_voucher_code("BH", raw_bh, 6001, idx);
        let code_xk = format_voucher_code("XK", raw_xk, 6001, idx);

        let mut write_misa_row = |row_idx: u32,
                                  code: &str,
                                  name: &str,
                                  unit: &str,
                                  qty: i64,
                                  price_vnd: i64,
                                  subtotal_vnd: i64|
         -> Result<()> {
            let cols: [(u16, &str); 21] = [
                (0, "Bán hàng hóa trong nước"),
                (1, "Chưa thu tiền"),
                (2, "Có"),
                (3, "Có"),
                (4, "Có"),
                (5, "Đã lập"),
                (6, date_str),
                (7, date_str),
                (8, &code_bh),
                (9, &code_xk),
                (13, date_str),
                (14, "KL"),
                (15, "Bán cho người tiêu dùng"),
                (21, "Bán hàng Bán cho người tiêu dùng"),
                (22, "Xuất kho bán hàng Bán cho người tiêu dùng"),
                (32, code),
                (33, name),
                (36, unit),
                (40, "0"),
                (41, "0"),
                (49, "Kho HH"),
            ];
            for (c, v) in cols {
                sheet.write_string(row_idx, c, v)?;
            }
            sheet.write_number(row_idx, 37, qty as f64)?;
            sheet.write_number(row_idx, 38, price_vnd as f64)?;
            sheet.write_number(row_idx, 39, subtotal_vnd as f64)?;
            sheet.write_string(row_idx, 50, "0")?;
            sheet.write_string(row_idx, 51, "0")?;
            Ok(())
        };

        if res.items.is_empty() {
            write_misa_row(row, "", "", "", 0, 0, 0)?;
            row += 1;
        } else {
            for it in &res.items {
                let code = if it.mat.code.is_empty() {
                    it.mat.name.as_str()
                } else {
                    it.mat.code.as_str()
                };
                let unit = if it.mat.unit.is_empty() {
                    "Chiếc"
                } else {
                    it.mat.unit.as_str()
                };
                write_misa_row(
                    row,
                    code,
                    &it.mat.name,
                    unit,
                    it.qty,
                    it.unit_price_vnd,
                    it.subtotal_vnd,
                )?;
                row += 1;
            }
        }
    }

    Ok(workbook.save_to_buffer()?)
}

/// Xuất bảng tồn kho ra file Excel (.xlsx)
pub fn export_inventory_xlsx(items: &[Material], stock_warn_threshold: i64) -> Result<Vec<u8>> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("TonKho")?;

    let header_fmt = Format::new().set_bold();
    let headers = [
        "STT",
        "Mã VT",
        "Tên Vật Tư",
        "ĐVT",
        "Giá Bán 1 (VND)",
        "Giá Bán 2 (VND)",
        "Tồn Kho",
        "Trạng Thái",
    ];
    for (col, h) in headers.iter().enumerate() {
        sheet.write_string_with_format(0, col as u16, *h, &header_fmt)?;
    }

    for (idx, m) in items.iter().enumerate() {
        let row = (idx + 1) as u32;
        let code = if m.code.is_empty() {
            m.name.as_str()
        } else {
            m.code.as_str()
        };
        let unit = if m.unit.is_empty() {
            "cái"
        } else {
            m.unit.as_str()
        };
        let status = if m.stock <= 0 {
            "Hết hàng"
        } else if m.stock < stock_warn_threshold {
            "Sắp hết"
        } else {
            "Đủ"
        };
        sheet.write_number(row, 0, (idx + 1) as f64)?;
        sheet.write_string(row, 1, code)?;
        sheet.write_string(row, 2, &m.name)?;
        sheet.write_string(row, 3, unit)?;
        sheet.write_number(row, 4, m.effective_primary_vnd() as f64)?;
        sheet.write_number(row, 5, m.price_vnd2 as f64)?;
        sheet.write_number(row, 6, m.stock as f64)?;
        sheet.write_string(row, 7, status)?;
    }

    Ok(workbook.save_to_buffer()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use invoice_core::{InvoiceItem, Material};

    #[test]
    fn test_export_misa_xlsx_non_empty() {
        let mat = Material {
            id: "1".into(),
            code: "VT01".into(),
            name: "Bóng LED".into(),
            price_vnd: 25_000,
            price: 25.0,
            price_vnd2: 0,
            price2: 0.0,
            stock: 100,
            category: "medium".into(),
            unit: "Cái".into(),
            created_at: 0,
        };
        let res = InvoiceResult {
            success: true,
            partial: false,
            items: vec![InvoiceItem {
                mat,
                qty: 2,
                unit_price_vnd: 25_000,
                unit_price_k: 25.0,
                subtotal_vnd: 50_000,
                subtotal_k: 50.0,
                delta_vnd: 0,
                is_adjusted: false,
                price_source: "I".into(),
            }],
            total: 50.0,
            diff: 0.0,
            message: "OK".into(),
            warnings: vec![],
            replacements: vec![],
            exhausted_all_rerolls: false,
            is_gop_don: false,
            sub_targets: vec![],
            line_results: vec![],
        };
        let bytes = export_xlsx(&[res], "6000", "6000", "05/12/2026").unwrap();
        assert!(bytes.len() > 1000);
        // ZIP/XLSX magic header "PK"
        assert_eq!(&bytes[0..2], b"PK");
    }
}

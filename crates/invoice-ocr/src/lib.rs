use anyhow::{anyhow, Result};
use image::{imageops::FilterType, DynamicImage, RgbImage};
use invoice_core::{OcrResult, OcrTransactionItem};
use ndarray::Array4;
use ort::session::{builder::GraphOptimizationLevel, Session};
use ort::value::Tensor;
use rayon::prelude::*;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone)]
struct TextBox {
    x1: u32,
    y1: u32,
    x2: u32,
    y2: u32,
}

impl TextBox {
    fn center_y(&self) -> f32 {
        (self.y1 as f32 + self.y2 as f32) / 2.0
    }
    fn height(&self) -> f32 {
        (self.y2.saturating_sub(self.y1)) as f32
    }
}

pub struct OcrEngine {
    det_session: Mutex<Session>,
    rec_session: Mutex<Session>,
    keys: Vec<String>,
    crop_right_ratio: f32,
}

static PLUS_AMOUNT_RE: OnceLock<Regex> = OnceLock::new();
static SINGLE_AMOUNT_RE: OnceLock<Regex> = OnceLock::new();
static TIME_RE: OnceLock<Regex> = OnceLock::new();

fn plus_amount_re() -> &'static Regex {
    PLUS_AMOUNT_RE.get_or_init(|| {
        Regex::new(r"(?i)\+\s*([\d.,]+)\s*(?:VND|VNĐ|Đ|D|đ|d)?\b").unwrap()
    })
}

fn single_amount_re() -> &'static Regex {
    SINGLE_AMOUNT_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(\d{1,3}(?:[.,]\d{3})+)\s*(?:VND|VNĐ|đ)\b").unwrap()
    })
}

fn time_re() -> &'static Regex {
    TIME_RE.get_or_init(|| Regex::new(r"\b([01]?\d|2[0-3]):([0-5]\d)\b").unwrap())
}

impl OcrEngine {
    pub fn load<P: AsRef<Path>>(models_dir: P) -> Result<Self> {
        let dir = models_dir.as_ref();
        let det_path = dir.join("ch_PP-OCRv3_det_infer.onnx");
        let rec_path = dir.join("ch_PP-OCRv3_rec_infer.onnx");
        let keys_path = dir.join("ppocr_keys_v1.txt");

        if !det_path.exists() || !rec_path.exists() || !keys_path.exists() {
            return Err(anyhow!(
                "Thiếu file model OCR trong {:?} (cần ch_PP-OCRv3_det_infer.onnx, ch_PP-OCRv3_rec_infer.onnx, ppocr_keys_v1.txt)",
                dir
            ));
        }

        let env = ort::init()
            .with_name("hoadon-ocr")
            .build()
            .map_err(|e| anyhow!("{e}"))?;

        let det_session = Session::builder(&env)
            .map_err(|e| anyhow!("{e}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| anyhow!("{e}"))?
            .with_intra_threads(2)
            .map_err(|e| anyhow!("{e}"))?
            .commit_from_file(&det_path)
            .map_err(|e| anyhow!("{e}"))?;

        let rec_session = Session::builder(&env)
            .map_err(|e| anyhow!("{e}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| anyhow!("{e}"))?
            .with_intra_threads(2)
            .map_err(|e| anyhow!("{e}"))?
            .commit_from_file(&rec_path)
            .map_err(|e| anyhow!("{e}"))?;

        let keys_content = std::fs::read_to_string(&keys_path)?;
        let keys: Vec<String> = keys_content.lines().map(|l| l.to_string()).collect();

        Ok(Self {
            det_session: Mutex::new(det_session),
            rec_session: Mutex::new(rec_session),
            keys,
            crop_right_ratio: 0.55,
        })
    }

    fn detect_boxes(&self, roi: &RgbImage) -> Result<Vec<TextBox>> {
        let (orig_w, orig_h) = roi.dimensions();
        if orig_w == 0 || orig_h == 0 {
            return Ok(Vec::new());
        }

        let limit_side = 960.0_f32;
        let max_side = orig_w.max(orig_h) as f32;
        let ratio = if max_side > limit_side {
            limit_side / max_side
        } else {
            1.0
        };

        let mut resize_w = ((orig_w as f32 * ratio) / 32.0).round() as u32 * 32;
        let mut resize_h = ((orig_h as f32 * ratio) / 32.0).round() as u32 * 32;
        resize_w = resize_w.max(32);
        resize_h = resize_h.max(32);

        let resized = image::imageops::resize(roi, resize_w, resize_h, FilterType::Triangle);

        // PaddleOCR DBNet normalization: BGR or RGB with ImageNet mean/std
        let mean = [0.485_f32, 0.456, 0.406];
        let std_dev = [0.229_f32, 0.224, 0.225];
        let mut input = Array4::<f32>::zeros((1, 3, resize_h as usize, resize_w as usize));
        for y in 0..resize_h {
            for x in 0..resize_w {
                let p = resized.get_pixel(x, y);
                input[[0, 0, y as usize, x as usize]] = (p[2] as f32 / 255.0 - mean[0]) / std_dev[0];
                input[[0, 1, y as usize, x as usize]] = (p[1] as f32 / 255.0 - mean[1]) / std_dev[1];
                input[[0, 2, y as usize, x as usize]] = (p[0] as f32 / 255.0 - mean[2]) / std_dev[2];
            }
        }

        let input_tensor = Tensor::from_array(input).map_err(|e| anyhow!("{e}"))?;
        let prob_map: Vec<f32>;
        let out_h = resize_h as usize;
        let out_w = resize_w as usize;

        {
            let mut session = self.det_session.lock().unwrap();
            let outputs = session
                .run(ort::inputs![input_tensor])
                .map_err(|e| anyhow!("{e}"))?;
            let (_, extracted) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| anyhow!("{e}"))?;
            prob_map = extracted.to_vec();
        }

        // Binary mask + simple BFS connected components
        let threshold = 0.3_f32;
        let mut visited = vec![false; out_h * out_w];
        let mut boxes = Vec::new();
        let scale_x = orig_w as f32 / resize_w as f32;
        let scale_y = orig_h as f32 / resize_h as f32;

        let mut stack = Vec::with_capacity(256);
        for y in 0..out_h {
            for x in 0..out_w {
                let idx = y * out_w + x;
                if visited[idx] || prob_map[idx] <= threshold {
                    continue;
                }
                visited[idx] = true;
                stack.clear();
                stack.push((x, y));

                let mut min_x = x;
                let mut max_x = x;
                let mut min_y = y;
                let mut max_y = y;
                let mut area = 0usize;

                while let Some((cx, cy)) = stack.pop() {
                    area += 1;
                    min_x = min_x.min(cx);
                    max_x = max_x.max(cx);
                    min_y = min_y.min(cy);
                    max_y = max_y.max(cy);

                    let neighbors = [
                        (cx.wrapping_sub(1), cy),
                        (cx + 1, cy),
                        (cx, cy.wrapping_sub(1)),
                        (cx, cy + 1),
                    ];
                    for (nx, ny) in neighbors {
                        if nx < out_w && ny < out_h {
                            let n_idx = ny * out_w + nx;
                            if !visited[n_idx] && prob_map[n_idx] > threshold {
                                visited[n_idx] = true;
                                stack.push((nx, ny));
                            }
                        }
                    }
                }

                if area < 12 {
                    continue;
                }

                let bw = (max_x - min_x + 1) as f32 * scale_x;
                let bh = (max_y - min_y + 1) as f32 * scale_y;
                if bw < 4.0 || bh < 4.0 {
                    continue;
                }

                // Unclip padding around detected text core
                let pad_y = (bh * 0.45).max(3.0);
                let pad_x = (bh * 0.55).max(4.0);

                let x1 = ((min_x as f32 * scale_x) - pad_x).max(0.0) as u32;
                let y1 = ((min_y as f32 * scale_y) - pad_y).max(0.0) as u32;
                let x2 = (((max_x + 1) as f32 * scale_x) + pad_x).min(orig_w as f32) as u32;
                let y2 = (((max_y + 1) as f32 * scale_y) + pad_y).min(orig_h as f32) as u32;

                if x2 > x1 + 2 && y2 > y1 + 2 {
                    boxes.push(TextBox { x1, y1, x2, y2 });
                }
            }
        }

        boxes.sort_by(|a, b| a.y1.cmp(&b.y1).then(a.x1.cmp(&b.x1)));
        Ok(boxes)
    }

    fn recognize_box(&self, roi: &RgbImage, tb: &TextBox) -> Result<(String, f32)> {
        let cw = tb.x2 - tb.x1;
        let ch = tb.y2 - tb.y1;
        let crop = image::imageops::crop_imm(roi, tb.x1, tb.y1, cw, ch).to_image();

        let target_h = 48_u32;
        let target_w = ((cw as f32 / ch as f32) * target_h as f32)
            .ceil()
            .clamp(16.0, 640.0) as u32;

        let resized = image::imageops::resize(&crop, target_w, target_h, FilterType::Triangle);

        let mut input = Array4::<f32>::zeros((1, 3, target_h as usize, target_w as usize));
        for y in 0..target_h {
            for x in 0..target_w {
                let p = resized.get_pixel(x, y);
                input[[0, 0, y as usize, x as usize]] = (p[2] as f32 / 255.0 - 0.5) / 0.5;
                input[[0, 1, y as usize, x as usize]] = (p[1] as f32 / 255.0 - 0.5) / 0.5;
                input[[0, 2, y as usize, x as usize]] = (p[0] as f32 / 255.0 - 0.5) / 0.5;
            }
        }

        let input_tensor = Tensor::from_array(input).map_err(|e| anyhow!("{e}"))?;
        let (shape, raw_probs): (Vec<usize>, Vec<f32>) = {
            let mut session = self.rec_session.lock().unwrap();
            let outputs = session
                .run(ort::inputs![input_tensor])
                .map_err(|e| anyhow!("{e}"))?;
            let (s, d) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| anyhow!("{e}"))?;
            (s.iter().map(|&v| v as usize).collect(), d.to_vec())
        };

        if shape.len() != 3 || shape[1] == 0 || shape[2] == 0 {
            return Ok((String::new(), 0.0));
        }

        let timesteps = shape[1];
        let num_classes = shape[2];
        let mut text = String::new();
        let mut last_idx = 0usize;
        let mut conf_sum = 0.0_f32;
        let mut conf_cnt = 0usize;

        for t in 0..timesteps {
            let offset = t * num_classes;
            let slice = &raw_probs[offset..offset + num_classes];
            let mut best_idx = 0usize;
            let mut best_val = f32::NEG_INFINITY;
            for (c, &val) in slice.iter().enumerate() {
                if val > best_val {
                    best_val = val;
                    best_idx = c;
                }
            }

            if best_idx > 0 && best_idx != last_idx {
                if let Some(ch_str) = self.keys.get(best_idx) {
                    if ch_str != "blank" {
                        text.push_str(ch_str);
                        conf_sum += best_val;
                        conf_cnt += 1;
                    }
                }
            }
            last_idx = best_idx;
        }

        let avg_conf = if conf_cnt > 0 {
            (conf_sum / conf_cnt as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Ok((text, avg_conf))
    }

    fn parse_amount_vnd(raw_digits: &str) -> Option<i64> {
        let cleaned: String = raw_digits.chars().filter(|c| c.is_ascii_digit()).collect();
        if cleaned.is_empty() {
            return None;
        }
        let val = cleaned.parse::<i64>().ok()?;
        if val >= 1000 {
            Some(val)
        } else {
            None
        }
    }

    fn to_thousand_unit(amount_vnd: i64) -> f64 {
        if amount_vnd % 1000 == 0 {
            (amount_vnd / 1000) as f64
        } else {
            ((amount_vnd as f64 / 1000.0) * 100.0).round() / 100.0
        }
    }

    fn format_amount_k(amount: f64) -> String {
        if (amount - amount.round()).abs() < 1e-6 {
            format!("{}", amount.round() as i64)
        } else {
            format!("{amount}")
        }
    }

    fn assign_anchor_times(ordered_items: &mut [OcrTransactionItem]) {
        // Gắn anchor_time cho các giao dịch thiếu giờ bằng giờ của hóa đơn ngay sau nó trong ảnh
        // để khi gộp & sắp xếp vẫn đứng đúng ngay trước hóa đơn đó.
        let mut next_time = String::new();
        for item in ordered_items.iter_mut().rev() {
            if !item.missing_time && !item.time.is_empty() {
                item.anchor_time = item.time.clone();
                next_time = item.time.clone();
            } else {
                item.anchor_time = next_time.clone();
            }
        }
    }

    pub fn extract_from_image(
        &self,
        img: &DynamicImage,
        image_name: &str,
        use_right_crop: bool,
    ) -> Result<Vec<OcrTransactionItem>> {
        let rgb = img.to_rgb8();
        let (w, h) = rgb.dimensions();

        let roi = if use_right_crop && self.crop_right_ratio > 0.0 && self.crop_right_ratio < 1.0 {
            let x_start = (w as f32 * (1.0 - self.crop_right_ratio)) as u32;
            image::imageops::crop_imm(&rgb, x_start, 0, w - x_start, h).to_image()
        } else {
            rgb
        };

        let boxes = self.detect_boxes(&roi)?;
        if boxes.is_empty() {
            if use_right_crop {
                return self.extract_from_image(img, image_name, false);
            }
            return Ok(Vec::new());
        }

        let mut amounts_found: Vec<(f32, i64, f32)> = Vec::new();
        let mut times_found: Vec<(f32, String, f32)> = Vec::new();
        let mut box_heights: Vec<f32> = Vec::with_capacity(boxes.len());
        let mut recognized_all: Vec<(f32, String, f32)> = Vec::with_capacity(boxes.len());

        for tb in &boxes {
            let (text, score) = self.recognize_box(&roi, tb)?;
            let y_center = tb.center_y();
            box_heights.push(tb.height());
            let norm = text.trim().to_string();
            if norm.is_empty() {
                continue;
            }
            recognized_all.push((y_center, norm.clone(), score));

            if let Some(cap) = plus_amount_re().captures(&norm) {
                if let Some(raw_amt) = Self::parse_amount_vnd(&cap[1]) {
                    amounts_found.push((y_center, raw_amt, score));
                    continue;
                }
            }
            if let Some(cap) = time_re().captures(&norm) {
                let hh: u32 = cap[1].parse().unwrap_or(0);
                let mm: u32 = cap[2].parse().unwrap_or(0);
                times_found.push((y_center, format!("{hh:02}:{mm:02}"), score));
            }
        }

        if use_right_crop && amounts_found.is_empty() {
            return self.extract_from_image(img, image_name, false);
        }

        if amounts_found.is_empty() && !use_right_crop {
            for (y_center, norm, score) in &recognized_all {
                if let Some(cap) = single_amount_re().captures(norm) {
                    if let Some(raw_amt) = Self::parse_amount_vnd(&cap[1]) {
                        amounts_found.push((*y_center, raw_amt, *score));
                    }
                }
            }
        }

        if amounts_found.is_empty() {
            return Ok(Vec::new());
        }

        amounts_found.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        times_found.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        box_heights.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let median_h = if box_heights.is_empty() {
            24.0
        } else {
            box_heights[box_heights.len() / 2]
        };
        let max_vertical_gap = (median_h * 5.5).max(h as f32 * 0.12);

        let mut matched_with_y: Vec<(f32, OcrTransactionItem)> = Vec::new();
        let mut used_time_indices: HashSet<usize> = HashSet::new();

        for (i, &(y_amt, raw_amt, score_amt)) in amounts_found.iter().enumerate() {
            let next_y_amt = amounts_found.get(i + 1).map(|x| x.0);
            let mut best_idx: Option<usize> = None;
            let mut best_dist = f32::INFINITY;

            for (idx, (y_time, _, _)) in times_found.iter().enumerate() {
                if used_time_indices.contains(&idx) {
                    continue;
                }
                if let Some(ny) = next_y_amt {
                    if *y_time >= ny {
                        continue;
                    }
                }
                let dy = *y_time - y_amt;
                if dy >= -median_h && dy <= max_vertical_gap && dy.abs() < best_dist {
                    best_dist = dy.abs();
                    best_idx = Some(idx);
                }
            }

            if best_idx.is_none() && amounts_found.len() == 1 && !times_found.is_empty() {
                best_idx = Some(0);
            }

            if let Some(idx) = best_idx {
                used_time_indices.insert(idx);
                let (_, matched_time, score_time) = &times_found[idx];
                let avg_conf = (((score_amt + score_time) / 2.0) * 10000.0).round() / 10000.0;
                matched_with_y.push((
                    y_amt,
                    OcrTransactionItem {
                        time: matched_time.clone(),
                        amount: Self::to_thousand_unit(raw_amt),
                        raw_amount: raw_amt,
                        image_name: image_name.to_string(),
                        confidence: avg_conf,
                        missing_time: false,
                        anchor_time: String::new(),
                        warning: false,
                        warning_note: String::new(),
                    },
                ));
            } else {
                // Vẫn giữ lại giao dịch thiếu giờ (thường nằm ở đầu/cuối ảnh bị cắt) để đưa vào lắp ghép
                let conf = (score_amt * 10000.0).round() / 10000.0;
                matched_with_y.push((
                    y_amt,
                    OcrTransactionItem {
                        time: String::new(),
                        amount: Self::to_thousand_unit(raw_amt),
                        raw_amount: raw_amt,
                        image_name: image_name.to_string(),
                        confidence: conf,
                        missing_time: true,
                        anchor_time: String::new(),
                        warning: false,
                        warning_note: String::new(),
                    },
                ));
            }
        }

        // Trong 1 ảnh lịch sử ngân hàng, giao dịch ở dưới (y lớn) cũ hơn giao dịch ở trên (y nhỏ).
        matched_with_y.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut ordered_items: Vec<OcrTransactionItem> =
            matched_with_y.into_iter().map(|(_, item)| item).collect();
        Self::assign_anchor_times(&mut ordered_items);
        Ok(ordered_items)
    }

    pub fn finalize_items(all_items: Vec<OcrTransactionItem>) -> OcrResult {
        // Sắp xếp tăng dần theo thời gian (HH:MM); giao dịch thiếu giờ đứng ngay trước hóa đơn có giờ ngay sau nó (anchor_time)
        let mut indexed: Vec<(usize, OcrTransactionItem)> =
            all_items.into_iter().enumerate().collect();
        indexed.sort_by(|(idx_a, a), (idx_b, b)| {
            let ta = if !a.anchor_time.is_empty() {
                a.anchor_time.as_str()
            } else if !a.time.is_empty() {
                a.time.as_str()
            } else {
                "99:99"
            };
            let tb = if !b.anchor_time.is_empty() {
                b.anchor_time.as_str()
            } else if !b.time.is_empty() {
                b.time.as_str()
            } else {
                "99:99"
            };
            let ma = if a.missing_time || a.time.is_empty() {
                0u8
            } else {
                1u8
            };
            let mb = if b.missing_time || b.time.is_empty() {
                0u8
            } else {
                1u8
            };
            ta.cmp(tb).then(ma.cmp(&mb)).then(idx_a.cmp(idx_b))
        });
        let mut all_items: Vec<OcrTransactionItem> =
            indexed.into_iter().map(|(_, it)| it).collect();

        let mut pair_counts: HashMap<(String, i64), usize> = HashMap::new();
        let mut amount_counts: HashMap<i64, usize> = HashMap::new();
        for item in &all_items {
            *amount_counts.entry(item.raw_amount).or_insert(0) += 1;
            if !item.missing_time && !item.time.is_empty() {
                *pair_counts
                    .entry((item.time.clone(), item.raw_amount))
                    .or_insert(0) += 1;
            }
        }

        let mut warnings = Vec::new();
        let mut warned_pairs: HashSet<(String, i64)> = HashSet::new();
        let mut warned_missing_amounts: HashSet<i64> = HashSet::new();

        for item in &mut all_items {
            item.warning = false;
            item.warning_note.clear();
            let amt_str = Self::format_amount_k(item.amount);

            if item.missing_time || item.time.is_empty() {
                item.missing_time = true;
                let amt_count = amount_counts.get(&item.raw_amount).copied().unwrap_or(0);
                if amt_count > 1 {
                    item.warning = true;
                    item.warning_note = format!(
                        "Hóa đơn thiếu giờ ({}k) trùng mệnh giá với {} hóa đơn khác — kiểm tra ảnh trước tránh trùng!",
                        amt_str,
                        amt_count - 1
                    );
                    if warned_missing_amounts.insert(item.raw_amount) {
                        warnings.push(format!(
                            "Hóa đơn thiếu giờ mệnh giá {}k bị trùng tiền với hóa đơn khác (tổng {} lần)",
                            amt_str, amt_count
                        ));
                    }
                }
                continue;
            }

            let key = (item.time.clone(), item.raw_amount);
            let count = pair_counts.get(&key).copied().unwrap_or(0);
            if count > 1 {
                item.warning = true;
                item.warning_note = format!(
                    "Trùng thời gian ({}) và trùng mệnh giá ({}k) ({} hóa đơn)",
                    item.time, amt_str, count
                );
                if warned_pairs.insert(key) {
                    warnings.push(format!(
                        "Có {} hóa đơn trùng thời gian ({}) và trùng mệnh giá ({}k)",
                        count, item.time, amt_str
                    ));
                }
            }
        }

        let amounts_in_order = all_items.iter().map(|i| i.amount).collect();
        let total_transactions = all_items.len();

        OcrResult {
            amounts_in_order,
            warnings,
            total_transactions,
            items: all_items,
        }
    }

    pub fn process_bytes_batch(&self, images: Vec<(String, Vec<u8>)>) -> Result<OcrResult> {
        let per_image: Vec<Result<Vec<OcrTransactionItem>>> = images
            .into_par_iter()
            .map(|(name, bytes)| {
                let img = image::load_from_memory(&bytes)
                    .map_err(|e| anyhow!("Không thể giải mã ảnh {name}: {e}"))?;
                self.extract_from_image(&img, &name, true)
            })
            .collect();

        let mut all_items = Vec::new();
        for res in per_image {
            all_items.extend(res?);
        }
        Ok(Self::finalize_items(all_items))
    }
}

#[cfg(test)]
mod tests {
    use super::OcrEngine;
    use invoice_core::OcrTransactionItem;

    fn make_item(time: &str, raw_amount: i64, missing_time: bool) -> OcrTransactionItem {
        OcrTransactionItem {
            time: time.to_string(),
            amount: raw_amount as f64 / 1000.0,
            raw_amount,
            image_name: "test.png".to_string(),
            confidence: 0.99,
            missing_time,
            anchor_time: String::new(),
            warning: false,
            warning_note: String::new(),
        }
    }

    #[test]
    fn test_missing_time_anchor_and_duplicate_warnings() {
        // Giả lập ảnh đọc từ dưới lên trên:
        // [thiếu giờ 68k (bị cắt ở đáy ảnh), 07:05 42k, 07:10 68k, thiếu giờ 15k (ở đỉnh ảnh)]
        let mut items = vec![
            make_item("", 68_000, true),
            make_item("07:05", 42_000, false),
            make_item("07:10", 68_000, false),
            make_item("", 15_000, true),
        ];
        OcrEngine::assign_anchor_times(&mut items);

        assert_eq!(items[0].anchor_time, "07:05");
        assert_eq!(items[1].anchor_time, "07:05");
        assert_eq!(items[2].anchor_time, "07:10");
        assert_eq!(items[3].anchor_time, "");

        let res = OcrEngine::finalize_items(items);
        // Thứ tự: thiếu giờ 68k (ngay trước 07:05), 07:05 42k, 07:10 68k, thiếu giờ 15k (cuối)
        assert_eq!(res.amounts_in_order, vec![68.0, 42.0, 68.0, 15.0]);
        assert!(res.items[0].missing_time);
        assert!(res.items[0].warning);
        assert!(res.items[0].warning_note.contains("thiếu giờ"));
        assert!(!res.items[1].warning);
        // Hóa đơn có giờ 07:10 68k không trùng cặp (giờ, tiền) nên không bị cảnh báo trùng giờ+tiền
        assert!(!res.items[2].warning);
        // Hóa đơn thiếu giờ 15k không trùng mệnh giá với hóa đơn nào khác
        assert!(res.items[3].missing_time);
        assert!(!res.items[3].warning);
        assert_eq!(res.warnings.len(), 1);
    }
}

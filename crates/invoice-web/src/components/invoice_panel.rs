use invoice_core::format_voucher_code;
use leptos::*;
use wasm_bindgen::JsCast;
use web_sys::{DragEvent, Element, File, HtmlElement, HtmlInputElement, MouseEvent, Url};

use crate::state::{
    confirm_action, format_amount_k, is_ocr_source, normalize_amount_str, parse_amounts_list,
    parse_gop_don_row, parse_single_amount_k, recheck_row_warnings, AppCtx, InvoiceRowInput,
};

#[component]
pub fn InvoicePanel(ctx: AppCtx) -> impl IntoView {
    let (quick_paste, set_quick_paste) = create_signal(String::new());
    let (dragged_row_id, set_dragged_row_id) = create_signal::<Option<u32>>(None);
    let (drag_over_info, set_drag_over_info) = create_signal::<Option<(u32, bool)>>(None);

    let ocr_row_count = create_memo(move |_| {
        ctx.invoice_rows
            .get()
            .iter()
            .filter(|r| is_ocr_source(&r.image_name) && !normalize_amount_str(&r.amount).is_empty())
            .count()
    });

    let missing_time_count = create_memo(move |_| {
        ctx.invoice_rows
            .get()
            .iter()
            .filter(|r| {
                (r.missing_time || (r.time.trim().is_empty() && is_ocr_source(&r.image_name)))
                    && !normalize_amount_str(&r.amount).is_empty()
            })
            .count()
    });

    let run_summary_text = create_memo(move |_| {
        let rows = ctx.invoice_rows.get();
        if ctx.is_gop_don.get() {
            let mut row_cnt = 0usize;
            let mut line_cnt = 0usize;
            let mut total = 0.0f64;
            for r in rows {
                let subs = parse_gop_don_row(&r.amount);
                if !subs.is_empty() {
                    row_cnt += 1;
                    line_cnt += subs.len();
                    total += subs.iter().sum::<f64>();
                }
            }
            if row_cnt > 0 {
                format!(
                    "{row_cnt} hóa đơn gộp — {line_cnt} dòng vật tư — tổng {}k",
                    format_amount_k(total)
                )
            } else {
                "Nhập nhiều mệnh giá cách bằng dấu cách (VD: 122 62 20)".to_string()
            }
        } else {
            let mut cnt = 0usize;
            let mut total = 0.0f64;
            for r in rows {
                if let Some(v) = parse_single_amount_k(&r.amount) {
                    cnt += 1;
                    total += v;
                }
            }
            if cnt > 0 {
                format!("{cnt} hóa đơn — tổng {}k", format_amount_k(total))
            } else {
                "Nhập mệnh giá hoặc chọn 📷 Ảnh CK để bắt đầu".to_string()
            }
        }
    });

    let on_ocr_change = move |ev: web_sys::Event| {
        let input: HtmlInputElement = ev.target().unwrap().dyn_into().unwrap();
        let Some(files) = input.files() else { return };
        let mut vec_files: Vec<File> = Vec::new();
        for i in 0..files.length() {
            if let Some(f) = files.get(i) {
                vec_files.push(f);
            }
        }
        ctx.process_ocr_files(vec_files);
        input.set_value("");
    };

    let on_apply_quick_paste = move |_| {
        let raw = quick_paste.get_untracked();
        let vals = parse_amounts_list(&raw);
        if vals.is_empty() {
            ctx.push_toast("warning", "Không tìm thấy số tiền hợp lệ".to_string());
            return;
        }
        if ctx.is_gop_don.get_untracked() {
            let line = vals
                .iter()
                .map(|v| format_amount_k(*v))
                .collect::<Vec<_>>()
                .join(" ");
            let id = ctx.next_row_id.get_untracked() + 1;
            ctx.set_next_row_id.set(id);
            ctx.set_invoice_rows.update(|rows| {
                rows.push(InvoiceRowInput {
                    id,
                    time: String::new(),
                    amount: line,
                    image_name: "Dán nhanh".to_string(),
                    missing_time: false,
                    anchor_time: String::new(),
                    warning: false,
                    warning_note: String::new(),
                });
            });
            set_quick_paste.set(String::new());
            ctx.push_toast(
                "info",
                format!("Đã thêm 1 hóa đơn gộp gồm {} dòng mệnh giá", vals.len()),
            );
        } else {
            let mut seq = ctx.next_row_id.get_untracked();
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
            ctx.set_next_row_id.set(seq);
            let cnt = appended.len();
            ctx.set_invoice_rows.set(appended);
            ctx.set_ocr_warnings.set(Vec::new());
            set_quick_paste.set(String::new());
            ctx.push_toast("info", format!("Đã nạp {cnt} mệnh giá vào danh sách"));
        }
    };

    view! {
        <div class="card" style="padding:var(--space-4);margin-bottom:var(--space-4)">
            <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:10px;flex-wrap:wrap;gap:8px">
                <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
                    <h2 style="margin:0;font-size:16px">
                        {move || format!("⚡ Danh Sách Hóa Đơn Cần Ghép ({} dòng)", ctx.invoice_rows.get().len())}
                    </h2>
                    <div style="display:flex;gap:4px">
                        <button
                            class={move || if !ctx.is_gop_don.get() { "chip chip--active" } else { "chip chip--inactive" }}
                            on:click={move |_| ctx.set_is_gop_don.set(false)}
                        >"📄 Đơn Lẻ"</button>
                        <button
                            class={move || if ctx.is_gop_don.get() { "chip chip--active" } else { "chip chip--inactive" }}
                            on:click={move |_| ctx.set_is_gop_don.set(true)}
                        >"🧩 Gộp Đơn"</button>
                    </div>
                </div>
                <div style="display:flex;gap:8px;flex-wrap:wrap">
                    <label class="btn btn--ocr btn--sm" style="cursor:pointer">
                        {move || if ctx.is_ocr_loading.get() { "⏳ Đang đọc OCR..." } else { "📷 Chọn Ảnh Chuyển Khoản" }}
                        <input type="file" accept="image/*" multiple=true style="display:none" on:change={on_ocr_change} />
                    </label>
                    <button class="btn btn--info btn--sm" on:click={move |_| ctx.add_empty_row()}>"➕ Thêm dòng"</button>
                    <button class="btn btn--danger btn--sm" on:click={move |_| {
                        if ctx.invoice_rows.get_untracked().is_empty() {
                            return;
                        }
                        if !confirm_action("Xóa toàn bộ danh sách hóa đơn đang nhập?") {
                            return;
                        }
                        ctx.set_invoice_rows.set(Vec::new());
                        ctx.set_ocr_info.set(None);
                        ctx.set_ocr_warnings.set(Vec::new());
                        ctx.set_ocr_banner_open.set(false);
                        for (_, url) in ctx.ocr_previews.get_untracked() {
                            let _ = Url::revoke_object_url(&url);
                        }
                        ctx.set_ocr_previews.set(Vec::new());
                    }}>
                        "🗑️ Xóa DS"
                    </button>
                </div>
            </div>

            <div style="font-size:12px;color:var(--text-secondary);margin-bottom:10px">
                {move || if ctx.is_gop_don.get() {
                    view! {
                        <span>
                            <strong style="color:var(--blue-400)">"🧩 Chế độ Gộp Đơn: "</strong>
                            "Mỗi dòng là 1 hóa đơn gộp — nhập nhiều mệnh giá cách nhau bằng dấu cách (VD: "
                            <code>"122 62 7 150 20"</code>
                            " → 1 HĐ gồm 5 dòng vật tư)."
                        </span>
                    }.into_view()
                } else {
                    view! {
                        <span>
                            "Mỗi dòng là 1 hóa đơn lẻ (nghìn đồng, VD: "
                            <code>"138"</code>
                            " = 138.000đ). Hỗ trợ "
                            <strong>"Ctrl+V"</strong>
                            " dán ảnh chuyển khoản & kéo thả "
                            <code>"⋮⋮"</code>
                            " để đổi vị trí."
                        </span>
                    }.into_view()
                }}
            </div>

            // Voucher & Date Bar
            <div class="voucher-bar">
                <div class="form-field">
                    <label class="form-label" for="input-ngay-chung-tu">"Ngày chứng từ (dd/mm/yyyy)"</label>
                    <input id="input-ngay-chung-tu" type="text" class="form-input" style="padding:6px 10px;font-size:13px"
                        prop:value={ctx.ngay_chung_tu}
                        on:input={move |ev| ctx.set_ngay_chung_tu.set(event_target_value(&ev))}
                    />
                </div>
                <div class="form-field">
                    <label class="form-label" for="input-so-chung-tu">
                        "Số chứng từ đầu (BH0...) "
                        <span class="badge--bh">{move || format_voucher_code("BH", &ctx.so_chung_tu.get(), 6001, 0)}</span>
                    </label>
                    <input id="input-so-chung-tu" type="text" class="form-input" style="padding:6px 10px;font-size:13px"
                        placeholder="VD: 6001"
                        prop:value={ctx.so_chung_tu}
                        on:input={move |ev| ctx.set_so_chung_tu.set(event_target_value(&ev))}
                    />
                </div>
                <div class="form-field">
                    <label class="form-label" for="input-so-phieu-xuat">
                        "Số phiếu xuất đầu (XK0...) "
                        <span class="badge--xk">{move || format_voucher_code("XK", &ctx.so_phieu_xuat.get(), 6001, 0)}</span>
                    </label>
                    <input id="input-so-phieu-xuat" type="text" class="form-input" style="padding:6px 10px;font-size:13px"
                        placeholder="VD: 6001"
                        prop:value={ctx.so_phieu_xuat}
                        on:input={move |ev| ctx.set_so_phieu_xuat.set(event_target_value(&ev))}
                    />
                </div>
            </div>

            <Show when={move || ctx.ocr_banner_open.get() && (ctx.is_ocr_loading.get() || ctx.ocr_info.get().is_some() || !ctx.ocr_previews.get().is_empty() || !ctx.ocr_warnings.get().is_empty())} fallback=|| ()>
                <div id="ocr-result-banner" style="padding:10px 12px;margin-bottom:10px;border-radius:var(--radius-sm);background:var(--bg-tertiary);border:1px solid var(--border-muted);font-size:12px">
                    <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;margin-bottom:6px;flex-wrap:wrap">
                        <div>
                            {move || if ctx.is_ocr_loading.get() {
                                view! {
                                    <strong>{format!("⏳ Đang đọc {} ảnh chuyển khoản...", ctx.ocr_previews.get().len().max(1))}</strong>
                                }.into_view()
                            } else {
                                let cnt = ocr_row_count.get();
                                let imgs = ctx.ocr_previews.get().len();
                                let miss = missing_time_count.get();
                                let suffix = if miss > 0 {
                                    format!(" (trong đó có {miss} giao dịch thiếu giờ)")
                                } else {
                                    String::new()
                                };
                                view! {
                                    <strong>{format!("📷 Đã nạp {cnt} hóa đơn từ {imgs} ảnh chuyển khoản{suffix} — kéo thả ⋮⋮ hoặc bấm ↑↓ để đổi vị trí")}</strong>
                                }.into_view()
                            }}
                        </div>
                        <button class="btn btn--ghost btn--xs" on:click={move |_| ctx.set_ocr_banner_open.set(false)}>"✕ Đóng"</button>
                    </div>
                    <Show when={move || !ctx.is_ocr_loading.get() && !ctx.ocr_warnings.get().is_empty()} fallback=|| ()>
                        <div class="alert alert--warning" style="margin-top:6px;padding:8px 10px;font-size:12px">
                            <span class="alert__icon">"⚠️"</span>
                            <div class="alert__body">
                                <div class="alert__title">"Cảnh báo hóa đơn trùng Thời gian / Số tiền:"</div>
                                <ul style="margin:4px 0 0 16px;padding:0">
                                    <For
                                        each={move || ctx.ocr_warnings.get()}
                                        key={|w| w.clone()}
                                        children={move |w| view! { <li>{w}</li> }}
                                    />
                                </ul>
                            </div>
                        </div>
                    </Show>
                    <Show when={move || !ctx.is_ocr_loading.get() && ctx.ocr_warnings.get().is_empty() && ocr_row_count.get() > 0} fallback=|| ()>
                        <div style="font-size:12px;color:var(--green-300);margin-top:2px">
                            "✅ Không có hóa đơn nào bị trùng thời gian và mệnh giá. (Bấm vào ảnh bên dưới để phóng to đối chiếu)"
                        </div>
                    </Show>
                    <Show when={move || !ctx.ocr_previews.get().is_empty()} fallback=|| ()>
                        <div style="display:flex;gap:8px;overflow-x:auto;padding-top:6px">
                            <For
                                each={move || ctx.ocr_previews.get()}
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

            // Structured Invoice Table (Kéo thả + ↑↓ | STT | Giờ HH:MM | Mệnh giá k | Nguồn/Cảnh báo | Xóa)
            <div class="invoice-table-wrap">
                <table class="invoice-input-table">
                    <thead>
                        <tr>
                            <th style="width:74px;text-align:center" title="Kéo thả hoặc bấm ↑↓ để sắp xếp thứ tự">"Vị trí"</th>
                            <th style="width:44px">"STT"</th>
                            <th style="width:124px">"Thời gian"</th>
                            <th style={move || if ctx.is_gop_don.get() { "min-width:220px" } else { "width:146px" }}>
                                {move || if ctx.is_gop_don.get() { "Các mệnh giá gộp (k)" } else { "Mệnh giá (k VND)" }}
                            </th>
                            <th>"Nguồn / Trạng thái"</th>
                            <th style="width:54px;text-align:center">"Xóa"</th>
                        </tr>
                    </thead>
                    <tbody
                        on:dragover={move |ev: DragEvent| {
                            ev.prevent_default();
                        }}
                    >
                        <For
                            each={move || ctx.invoice_rows.get()}
                            key={|row| row.id}
                            children={move |row| {
                                let row_id = row.id;
                                let row_memo = create_memo(move |_| {
                                    ctx.invoice_rows.get().into_iter().find(|r| r.id == row_id)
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
                                                    ctx.set_invoice_rows.update(|list| {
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
                                                    ctx.set_ocr_warnings.set(next_warnings);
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
                                        <td style="text-align:center;padding:4px;white-space:nowrap">
                                            <div style="display:inline-flex;align-items:center;gap:2px">
                                                <span class="target-row__drag" title="Kéo thả để sắp xếp thứ tự" aria-label="Kéo thả sắp xếp">"⋮⋮"</span>
                                                <button class="btn btn--ghost btn--xs" style="padding:1px 4px;font-size:10px" title="Đẩy lên"
                                                    on:click={move |_| ctx.move_row_by_delta(row_id, -1)}>"↑"</button>
                                                <button class="btn btn--ghost btn--xs" style="padding:1px 4px;font-size:10px" title="Đẩy xuống"
                                                    on:click={move |_| ctx.move_row_by_delta(row_id, 1)}>"↓"</button>
                                            </div>
                                        </td>
                                        <td style="font-weight:700;color:var(--text-secondary)">
                                            {move || ctx.invoice_rows.get().iter().position(|r| r.id == row_id).map(|i| i + 1).unwrap_or(0)}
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
                                                    ctx.set_invoice_rows.update(|list| {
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
                                                    ctx.set_ocr_warnings.set(next_warnings);
                                                }}
                                            />
                                        </td>
                                        <td>
                                            <input type="text" class="form-input" style="padding:4px 8px;font-size:13px;font-weight:700;font-family:var(--font-mono)"
                                                placeholder={move || if ctx.is_gop_don.get() { "VD: 122 62 7 150" } else { "VD: 140" }}
                                                prop:value={move || row_memo.get().map(|r| r.amount).unwrap_or_default()}
                                                on:input={move |ev| {
                                                    let val = event_target_value(&ev);
                                                    let mut next_warnings = Vec::new();
                                                    ctx.set_invoice_rows.update(|list| {
                                                        if let Some(r) = list.iter_mut().find(|x| x.id == row_id) {
                                                            r.amount = val;
                                                        }
                                                        next_warnings = recheck_row_warnings(list);
                                                    });
                                                    ctx.set_ocr_warnings.set(next_warnings);
                                                }}
                                                on:blur={move |_| {
                                                    if ctx.is_gop_don.get_untracked() {
                                                        return;
                                                    }
                                                    let mut next_warnings = Vec::new();
                                                    ctx.set_invoice_rows.update(|list| {
                                                        if let Some(r) = list.iter_mut().find(|x| x.id == row_id) {
                                                            let norm = normalize_amount_str(&r.amount);
                                                            if !norm.is_empty() {
                                                                r.amount = norm;
                                                            }
                                                        }
                                                        next_warnings = recheck_row_warnings(list);
                                                    });
                                                    ctx.set_ocr_warnings.set(next_warnings);
                                                }}
                                                on:keydown={move |ev| {
                                                    if ev.key() == "Enter" && !ev.ctrl_key() && !ev.meta_key() {
                                                        ev.prevent_default();
                                                        ctx.add_empty_row();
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
                                                let gop_summary = if ctx.is_gop_don.get() {
                                                    let subs = parse_gop_don_row(&r.amount);
                                                    if !subs.is_empty() {
                                                        let sum: f64 = subs.iter().sum();
                                                        Some(format!("🧩 {} dòng · {}k", subs.len(), format_amount_k(sum)))
                                                    } else {
                                                        None
                                                    }
                                                } else {
                                                    None
                                                };
                                                view! {
                                                    <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
                                                        {gop_summary.map(|txt| view! {
                                                            <span class="badge badge--info" style="font-size:11px">{txt}</span>
                                                        })}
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
                                                ctx.set_invoice_rows.update(|list| {
                                                    list.retain(|x| x.id != row_id);
                                                    next_warnings = recheck_row_warnings(list);
                                                });
                                                ctx.set_ocr_warnings.set(next_warnings);
                                            }}>"✕"</button>
                                        </td>
                                    </tr>
                                }
                            }}
                        />
                    </tbody>
                </table>
            </div>

            // Quick paste bar + Live Summary Hint + Run Compose
            <div style="display:flex;gap:8px;margin-top:10px;align-items:center;flex-wrap:wrap">
                <input type="text" class="form-input" style="flex:1;min-width:200px;padding:7px 10px;font-size:12px"
                    placeholder="📋 Dán nhanh nhiều mệnh giá (VD: 140, 48, 15, 303)..."
                    prop:value={quick_paste}
                    on:input={move |ev| set_quick_paste.set(event_target_value(&ev))}
                />
                <button class="btn btn--ghost btn--sm" on:click={on_apply_quick_paste}>"📥 Nạp nhanh"</button>
                <span style="font-size:12px;color:var(--text-secondary);font-weight:600;margin-left:auto">
                    {move || run_summary_text.get()}
                </span>
                <button class="btn btn--primary" disabled={ctx.is_composing} on:click={move |_| ctx.run_compose()}>
                    {move || if ctx.is_composing.get() { "⏳ Đang lắp ghép..." } else { "⚡ Lắp Ghép Hóa Đơn" }}
                </button>
            </div>
        </div>
    }
}

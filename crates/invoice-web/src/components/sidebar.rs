use invoice_core::{format_vnd_number, InvoiceSettings, Material};
use leptos::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlInputElement;

use crate::api;
use crate::state::{confirm_action, format_amount_k, AppCtx};

#[component]
pub fn Sidebar(ctx: AppCtx) -> impl IntoView {
    let (new_name, set_new_name) = create_signal(String::new());
    let (new_price_k, set_new_price_k) = create_signal(String::new());
    let (new_price2_k, set_new_price2_k) = create_signal(String::new());
    let (new_stock, set_new_stock) = create_signal("100".to_string());
    let (new_unit, set_new_unit) = create_signal("cái".to_string());

    let (mat_filter, set_mat_filter) = create_signal(String::new());
    let (mat_sort, set_mat_sort) = create_signal("price-asc".to_string());
    let (visible_limit, set_visible_limit) = create_signal(150usize);

    // Inline material editing state
    let (editing_id, set_editing_id) = create_signal::<Option<String>>(None);
    let (edit_name, set_edit_name) = create_signal(String::new());
    let (edit_code, set_edit_code) = create_signal(String::new());
    let (edit_price1_k, set_edit_price1_k) = create_signal(String::new());
    let (edit_price2_k, set_edit_price2_k) = create_signal(String::new());
    let (edit_stock, set_edit_stock) = create_signal(String::new());
    let (edit_unit, set_edit_unit) = create_signal(String::new());

    // Import tab state
    let (bulk_text, set_bulk_text) = create_signal(String::new());
    let (json_text, set_json_text) = create_signal(String::new());
    let (legacy_json, set_legacy_json) = create_signal(String::new());

    let filtered_materials = create_memo(move |_| {
        let q = mat_filter.get().to_lowercase();
        let sort_by = mat_sort.get();
        let mut list: Vec<Material> = ctx
            .materials
            .get()
            .into_iter()
            .filter(|m| {
                q.is_empty()
                    || m.name.to_lowercase().contains(&q)
                    || m.code.to_lowercase().contains(&q)
            })
            .collect();

        match sort_by.as_str() {
            "price-desc" => {
                list.sort_by(|a, b| b.effective_primary_vnd().cmp(&a.effective_primary_vnd()))
            }
            "stock-desc" => list.sort_by(|a, b| b.stock.cmp(&a.stock)),
            "name-asc" => list.sort_by(|a, b| a.name.cmp(&b.name)),
            _ => list.sort_by(|a, b| a.effective_primary_vnd().cmp(&b.effective_primary_vnd())),
        }
        list
    });

    let on_add_material = move |_| {
        let name = new_name.get_untracked().trim().to_string();
        let price_k: f64 = new_price_k.get_untracked().trim().parse().unwrap_or(0.0);
        let price2_k: f64 = new_price2_k.get_untracked().trim().parse().unwrap_or(0.0);
        let stock: i64 = new_stock.get_untracked().trim().parse().unwrap_or(0);
        let unit = new_unit.get_untracked().trim().to_string();
        if name.is_empty() || (price_k <= 0.0 && price2_k <= 0.0) {
            ctx.push_toast("warning", "Nhập tên vật tư và ít nhất 1 mức giá (> 0)".to_string());
            return;
        }
        let to_vnd = |p: f64| -> i64 {
            if p <= 0.0 {
                0
            } else if p >= 1000.0 {
                p.round() as i64
            } else {
                (p * 1000.0).round() as i64
            }
        };
        let price_vnd = to_vnd(price_k);
        let price_vnd2 = to_vnd(price2_k);
        spawn_local(async move {
            match api::add_material(name, price_vnd, price_vnd2, stock, unit).await {
                Ok(mat) => {
                    set_new_name.set(String::new());
                    set_new_price_k.set(String::new());
                    set_new_price2_k.set(String::new());
                    ctx.set_materials.update(|list| list.push(mat.clone()));
                    ctx.set_inventory.update(|list| list.push(mat));
                    ctx.push_toast("success", "Đã thêm vật tư mới".to_string());
                }
                Err(e) => ctx.push_toast("error", e),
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
                    ctx.reload_state();
                    ctx.push_toast("success", format!("Đã import {cnt} vật tư từ Excel!"));
                }
                Err(e) => ctx.push_toast("error", format!("Lỗi Excel: {e}")),
            }
        });
        input.set_value("");
    };

    let on_csv_change = move |ev: web_sys::Event| {
        let input: HtmlInputElement = ev.target().unwrap().dyn_into().unwrap();
        let Some(files) = input.files() else { return };
        let Some(file) = files.get(0) else { return };
        spawn_local(async move {
            match api::import_csv(file).await {
                Ok(cnt) => {
                    ctx.reload_state();
                    ctx.push_toast("success", format!("Đã nhập {cnt} vật tư từ CSV!"));
                }
                Err(e) => ctx.push_toast("error", format!("Lỗi CSV: {e}")),
            }
        });
        input.set_value("");
    };

    let on_json_file_change = move |ev: web_sys::Event| {
        let input: HtmlInputElement = ev.target().unwrap().dyn_into().unwrap();
        let Some(files) = input.files() else { return };
        let Some(file) = files.get(0) else { return };
        spawn_local(async move {
            let promise = file.text();
            match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(js_val) => {
                    if let Some(txt) = js_val.as_string() {
                        match api::import_json_materials(txt).await {
                            Ok(cnt) => {
                                ctx.reload_state();
                                ctx.push_toast(
                                    "success",
                                    format!("Đã nhập {cnt} vật tư từ file JSON!"),
                                );
                            }
                            Err(e) => ctx.push_toast("error", format!("Lỗi JSON: {e}")),
                        }
                    }
                }
                Err(e) => ctx.push_toast("error", format!("Không đọc được file JSON: {e:?}")),
            }
        });
        input.set_value("");
    };

    view! {
        <aside class="app-sidebar">
            <nav class="sidebar-tabs">
                <button
                    class={move || if ctx.sidebar_tab.get() == "materials" { "sidebar-tab is-active" } else { "sidebar-tab" }}
                    on:click={move |_| ctx.set_sidebar_tab.set("materials".to_string())}
                >"📦 Vật Tư"</button>
                <button
                    class={move || if ctx.sidebar_tab.get() == "import" { "sidebar-tab is-active" } else { "sidebar-tab" }}
                    on:click={move |_| ctx.set_sidebar_tab.set("import".to_string())}
                >"📥 Import"</button>
                <button
                    class={move || if ctx.sidebar_tab.get() == "settings" { "sidebar-tab is-active" } else { "sidebar-tab" }}
                    on:click={move |_| ctx.set_sidebar_tab.set("settings".to_string())}
                >"⚙️ Cài Đặt"</button>
            </nav>

            <Show when={move || ctx.sidebar_tab.get() == "materials"} fallback=|| ()>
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
                                <div style="display:grid;grid-template-columns:1fr 1fr;gap:var(--space-2)">
                                    <input type="number" class="form-input" placeholder="Giá 1 (k)"
                                        prop:value={new_price_k}
                                        on:input={move |ev| set_new_price_k.set(event_target_value(&ev))}
                                    />
                                    <input type="number" class="form-input" placeholder="Giá 2 (k · tuỳ chọn)"
                                        prop:value={new_price2_k}
                                        on:input={move |ev| set_new_price2_k.set(event_target_value(&ev))}
                                    />
                                </div>
                                <div style="display:grid;grid-template-columns:1fr 80px;gap:var(--space-2)">
                                    <input type="number" class="form-input" placeholder="Tồn kho"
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
                            <div style="display:flex;gap:5px;flex-wrap:wrap">
                                <button class="btn btn--info btn--xs" title="Nạp danh mục mẫu" on:click={move |_| {
                                    spawn_local(async move {
                                        if let Ok(cnt) = api::seed_sample().await {
                                            ctx.reload_state();
                                            ctx.push_toast("success", format!("Đã nạp {cnt} vật tư mẫu"));
                                        }
                                    });
                                }}>"🎲 Mẫu"</button>
                                <button class="btn btn--ghost btn--xs" title="Xuất danh mục vật tư ra JSON" on:click={move |_| {
                                    spawn_local(async move {
                                        match api::download_materials_json().await {
                                            Ok(_) => ctx.push_toast("success", "Đã xuất danh sách vật tư (.json)".to_string()),
                                            Err(e) => ctx.push_toast("error", e),
                                        }
                                    });
                                }}>"📤 JSON"</button>
                                <button class="btn btn--danger btn--xs" on:click={move |_| {
                                    if !confirm_action("Bạn có chắc chắn muốn xóa toàn bộ danh sách vật tư không?") {
                                        return;
                                    }
                                    spawn_local(async move {
                                        if api::clear_materials().await.is_ok() {
                                            ctx.set_materials.set(Vec::new());
                                            ctx.set_inventory.set(Vec::new());
                                            ctx.push_toast("info", "Đã xóa danh sách vật tư".to_string());
                                        }
                                    });
                                }}>"Xóa hết"</button>
                            </div>
                        </div>

                        <div class="form-row" style="margin-bottom:var(--space-3)">
                            <input type="text" class="form-input" placeholder="🔍 Lọc theo tên..."
                                prop:value={mat_filter}
                                on:input={move |ev| {
                                    set_mat_filter.set(event_target_value(&ev));
                                    set_visible_limit.set(150);
                                }}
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
                                each={move || filtered_materials.get().into_iter().take(visible_limit.get()).collect::<Vec<_>>()}
                                key={|m| format!("{}_{}_{}_{}_{}", m.id, m.name, m.price_vnd, m.price_vnd2, m.stock)}
                                children={move |m| {
                                    let id = m.id.clone();
                                    let id_for_edit_btn = m.id.clone();
                                    let id_for_check = m.id.clone();
                                    let m_for_edit = m.clone();
                                    let price_str = format_vnd_number(m.effective_primary_vnd());
                                    let price2_label = if m.price_vnd2 > 0 && m.price_vnd2 != m.effective_primary_vnd() {
                                        format!(" · Giá 2: {}đ", format_vnd_number(m.price_vnd2))
                                    } else {
                                        String::new()
                                    };
                                    view! {
                                        <div class="material-item" style="padding:8px 10px;border:1px solid var(--border-default);border-radius:var(--radius-sm);background:var(--bg-tertiary)">
                                            <div style="display:flex;justify-content:space-between;align-items:center;gap:6px">
                                                <div style="min-width:0;flex:1">
                                                    <div style="font-weight:600;font-size:13px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis" title={m.name.clone()}>{m.name.clone()}</div>
                                                    <div style="font-size:11px;color:var(--text-secondary)">
                                                        {format!("{price_str}đ{price2_label} · Tồn: {} {}", m.stock, m.unit)}
                                                    </div>
                                                </div>
                                                <div style="display:flex;gap:4px;flex-shrink:0">
                                                    <button class="btn btn--ghost btn--xs" title="Sửa vật tư" on:click={move |_| {
                                                        if editing_id.get_untracked().as_deref() == Some(&id_for_edit_btn) {
                                                            set_editing_id.set(None);
                                                        } else {
                                                            set_edit_name.set(m_for_edit.name.clone());
                                                            set_edit_code.set(m_for_edit.code.clone());
                                                            set_edit_price1_k.set(if m_for_edit.price_vnd > 0 { format_amount_k(m_for_edit.price_vnd as f64 / 1000.0) } else { String::new() });
                                                            set_edit_price2_k.set(if m_for_edit.price_vnd2 > 0 { format_amount_k(m_for_edit.price_vnd2 as f64 / 1000.0) } else { String::new() });
                                                            set_edit_stock.set(m_for_edit.stock.to_string());
                                                            set_edit_unit.set(m_for_edit.unit.clone());
                                                            set_editing_id.set(Some(id_for_edit_btn.clone()));
                                                        }
                                                    }}>"✏️"</button>
                                                    <button class="btn btn--danger btn--xs" title="Xóa vật tư" on:click={move |_| {
                                                        let del_id = id.clone();
                                                        spawn_local(async move {
                                                            if api::delete_material(&del_id).await.is_ok() {
                                                                ctx.set_materials.update(|l| l.retain(|x| x.id != del_id));
                                                                ctx.set_inventory.update(|l| l.retain(|x| x.id != del_id));
                                                            }
                                                        });
                                                    }}>"✕"</button>
                                                </div>
                                            </div>

                                            <Show when={move || editing_id.get().as_deref() == Some(&id_for_check)} fallback=|| ()>
                                                <div style="margin-top:8px;padding-top:8px;border-top:1px dashed var(--border-muted);display:flex;flex-direction:column;gap:6px">
                                                    <input type="text" class="form-input" style="padding:4px 8px;font-size:12px" placeholder="Tên vật tư"
                                                        prop:value={edit_name}
                                                        on:input={move |ev| set_edit_name.set(event_target_value(&ev))}
                                                    />
                                                    <div style="display:grid;grid-template-columns:1fr 1fr;gap:6px">
                                                        <input type="number" class="form-input" style="padding:4px 8px;font-size:12px" placeholder="Giá 1 (k)"
                                                            prop:value={edit_price1_k}
                                                            on:input={move |ev| set_edit_price1_k.set(event_target_value(&ev))}
                                                        />
                                                        <input type="number" class="form-input" style="padding:4px 8px;font-size:12px" placeholder="Giá 2 (k)"
                                                            prop:value={edit_price2_k}
                                                            on:input={move |ev| set_edit_price2_k.set(event_target_value(&ev))}
                                                        />
                                                    </div>
                                                    <div style="display:grid;grid-template-columns:1fr 75px;gap:6px">
                                                        <input type="number" class="form-input" style="padding:4px 8px;font-size:12px" placeholder="Tồn kho"
                                                            prop:value={edit_stock}
                                                            on:input={move |ev| set_edit_stock.set(event_target_value(&ev))}
                                                        />
                                                        <input type="text" class="form-input" style="padding:4px 8px;font-size:12px" placeholder="ĐVT"
                                                            prop:value={edit_unit}
                                                            on:input={move |ev| set_edit_unit.set(event_target_value(&ev))}
                                                        />
                                                    </div>
                                                    <div style="display:flex;gap:6px;justify-content:flex-end">
                                                        <button class="btn btn--ghost btn--xs" on:click={move |_| set_editing_id.set(None)}>"Hủy"</button>
                                                        <button class="btn btn--primary btn--xs" on:click={move |_| {
                                                            let Some(save_id) = editing_id.get_untracked() else { return };
                                                            let nm = edit_name.get_untracked();
                                                            let cd = edit_code.get_untracked();
                                                            let p1_k: f64 = edit_price1_k.get_untracked().trim().parse().unwrap_or(0.0);
                                                            let p2_k: f64 = edit_price2_k.get_untracked().trim().parse().unwrap_or(0.0);
                                                            let st: i64 = edit_stock.get_untracked().trim().parse().unwrap_or(0);
                                                            let un = edit_unit.get_untracked();
                                                            let to_vnd = |p: f64| -> i64 {
                                                                if p <= 0.0 { 0 } else if p >= 1000.0 { p.round() as i64 } else { (p * 1000.0).round() as i64 }
                                                            };
                                                            spawn_local(async move {
                                                                match api::update_material(&save_id, nm, cd, to_vnd(p1_k), to_vnd(p2_k), st, un).await {
                                                                    Ok(updated) => {
                                                                        ctx.set_materials.update(|list| {
                                                                            if let Some(slot) = list.iter_mut().find(|x| x.id == save_id) {
                                                                                *slot = updated.clone();
                                                                            }
                                                                        });
                                                                        ctx.set_inventory.update(|list| {
                                                                            if let Some(slot) = list.iter_mut().find(|x| x.id == save_id) {
                                                                                *slot = updated.clone();
                                                                            }
                                                                        });
                                                                        set_editing_id.set(None);
                                                                        ctx.push_toast("success", "Đã cập nhật vật tư".to_string());
                                                                    }
                                                                    Err(e) => ctx.push_toast("error", e),
                                                                }
                                                            });
                                                        }}>"💾 Lưu"</button>
                                                    </div>
                                                </div>
                                            </Show>
                                        </div>
                                    }
                                }}
                            />

                            <Show when={move || filtered_materials.get().len() > visible_limit.get()} fallback=|| ()>
                                <div style="display:flex;gap:6px;justify-content:center;padding-top:6px">
                                    <button class="btn btn--ghost btn--xs" on:click={move |_| set_visible_limit.update(|n| *n += 150)}>
                                        {move || format!("Xem thêm (+150 · còn {})", filtered_materials.get().len().saturating_sub(visible_limit.get()))}
                                    </button>
                                    <button class="btn btn--info btn--xs" on:click={move |_| set_visible_limit.set(filtered_materials.get_untracked().len())}>
                                        {move || format!("Xem tất cả ({})", filtered_materials.get().len())}
                                    </button>
                                </div>
                            </Show>
                        </div>
                    </div>
                </div>
            </Show>

            <Show when={move || ctx.sidebar_tab.get() == "import"} fallback=|| ()>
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
                            <div style="font-weight:700;margin-bottom:6px">"📄 Import CSV Danh Mục (.csv)"</div>
                            <div style="font-size:12px;color:var(--text-secondary);margin-bottom:8px">
                                "Hỗ trợ CSV xuất từ MISA hoặc bảng cột Mã, Tên, ĐVT, Tồn, Giá bán 1/2"
                            </div>
                            <input type="file" accept=".csv,text/csv" on:change={on_csv_change} />
                        </div>

                        <div class="card" style="padding:12px">
                            <div style="font-weight:700;margin-bottom:6px">"{} Import JSON Vật Tư (.json)"</div>
                            <div style="font-size:11px;color:var(--text-secondary);margin-bottom:6px">
                                "Chọn file .json hoặc dán mảng JSON danh sách vật tư:"
                            </div>
                            <input type="file" accept=".json,application/json" style="margin-bottom:6px" on:change={on_json_file_change} />
                            <textarea class="form-input" rows="3" placeholder=r#"[{"name":"Vật tư A","price":25,"stock":100,"unit":"cái"}]"#
                                prop:value={json_text}
                                on:input={move |ev| set_json_text.set(event_target_value(&ev))}
                            ></textarea>
                            <button class="btn btn--info btn--sm" style="margin-top:6px" on:click={move |_| {
                                let j = json_text.get_untracked();
                                spawn_local(async move {
                                    match api::import_json_materials(j).await {
                                        Ok(cnt) => {
                                            set_json_text.set(String::new());
                                            ctx.reload_state();
                                            ctx.push_toast("success", format!("Đã nhập {cnt} vật tư từ JSON!"));
                                        }
                                        Err(e) => ctx.push_toast("error", e),
                                    }
                                });
                            }}>"📥 Import JSON"</button>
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
                                            ctx.reload_state();
                                            ctx.push_toast("success", format!("Đã thêm {cnt} vật tư"));
                                        }
                                        Err(e) => ctx.push_toast("error", e),
                                    }
                                });
                            }}>"📥 Import Text"</button>
                        </div>

                        <div class="card" style="padding:12px">
                            <div style="font-weight:700;margin-bottom:6px">"🔄 Di Trú Dữ Liệu Từ Bản Cũ"</div>
                            <div style="font-size:11px;color:var(--text-secondary);margin-bottom:6px">
                                "Dán JSON export từ localStorage bản JS cũ để chuyển toàn bộ vật tư, tồn kho & lịch sử sang SQLite:"
                            </div>
                            <textarea class="form-input" rows="3" placeholder=r#"{"hoadon_materials_v2": [...]}"#
                                prop:value={legacy_json}
                                on:input={move |ev| set_legacy_json.set(event_target_value(&ev))}
                            ></textarea>
                            <button class="btn btn--ocr btn--sm" style="margin-top:8px" on:click={move |_| {
                                let j = legacy_json.get_untracked();
                                spawn_local(async move {
                                    match api::migrate_legacy(j).await {
                                        Ok(cnt) => {
                                            set_legacy_json.set(String::new());
                                            ctx.reload_state();
                                            ctx.push_toast("success", format!("Đã di trú {cnt} vật tư từ bản cũ!"));
                                        }
                                        Err(e) => ctx.push_toast("error", e),
                                    }
                                });
                            }}>"🚀 Khôi Phục Dữ Liệu Cũ"</button>
                        </div>
                    </div>
                </div>
            </Show>

            <Show when={move || ctx.sidebar_tab.get() == "settings"} fallback=|| ()>
                <div class="sidebar-panel is-active">
                    <div class="sidebar-panel__scroll" style="display:flex;flex-direction:column;gap:12px">
                        <label>
                            <div style="font-size:12px;font-weight:600;margin-bottom:4px">"SL tối đa / vật tư"</div>
                            <input type="number" min="1" class="form-input"
                                prop:value={move || ctx.settings.get().max_qty_per_item.to_string()}
                                on:input={move |ev| {
                                    if let Ok(v) = event_target_value(&ev).parse::<i64>() {
                                        ctx.set_settings.update(|s| s.max_qty_per_item = v.max(1));
                                    }
                                }}
                            />
                        </label>
                        <label>
                            <div style="font-size:12px;font-weight:600;margin-bottom:4px">"Số loại vật tư tối đa / HĐ (1–6)"</div>
                            <input type="number" min="1" max="6" class="form-input"
                                prop:value={move || ctx.settings.get().max_types_per_invoice.to_string()}
                                on:input={move |ev| {
                                    if let Ok(v) = event_target_value(&ev).parse::<i64>() {
                                        ctx.set_settings.update(|s| s.max_types_per_invoice = v.clamp(1, 6));
                                    }
                                }}
                            />
                        </label>
                        <label>
                            <div style="font-size:12px;font-weight:600;margin-bottom:4px">"Ngưỡng cảnh báo tồn kho"</div>
                            <input type="number" min="0" class="form-input"
                                prop:value={move || ctx.settings.get().stock_warn_threshold.to_string()}
                                on:input={move |ev| {
                                    if let Ok(v) = event_target_value(&ev).parse::<i64>() {
                                        ctx.set_settings.update(|s| s.stock_warn_threshold = v.max(0));
                                    }
                                }}
                            />
                        </label>
                        <label>
                            <div style="font-size:12px;font-weight:600;margin-bottom:4px">"Sai số cho phép (k VND)"</div>
                            <input type="number" min="0" class="form-input"
                                prop:value={move || ctx.settings.get().tolerance.to_string()}
                                on:input={move |ev| {
                                    if let Ok(v) = event_target_value(&ev).parse::<i64>() {
                                        ctx.set_settings.update(|s| s.tolerance = v.max(0));
                                    }
                                }}
                            />
                        </label>
                        <label>
                            <div style="font-size:12px;font-weight:600;margin-bottom:4px">"Khoảng cách chống lặp (Cooldown HĐ)"</div>
                            <input type="number" min="1" class="form-input"
                                prop:value={move || ctx.settings.get().invoice_cooldown.to_string()}
                                on:input={move |ev| {
                                    if let Ok(v) = event_target_value(&ev).parse::<i64>() {
                                        ctx.set_settings.update(|s| s.invoice_cooldown = v.max(1));
                                    }
                                }}
                            />
                        </label>
                        <div>
                            <div style="font-size:12px;font-weight:600;margin-bottom:6px">"Chế độ ghép mặc định"</div>
                            <div style="display:flex;gap:6px">
                                <button
                                    class={move || if ctx.settings.get().mode != "flexible" { "chip chip--active" } else { "chip chip--inactive" }}
                                    on:click={move |_| ctx.set_settings.update(|s| s.mode = "exact".to_string())}
                                >"🎯 Chính xác"</button>
                                <button
                                    class={move || if ctx.settings.get().mode == "flexible" { "chip chip--active" } else { "chip chip--inactive" }}
                                    on:click={move |_| ctx.set_settings.update(|s| s.mode = "flexible".to_string())}
                                >"✨ Linh hoạt"</button>
                            </div>
                        </div>

                        <div style="display:flex;gap:8px;margin-top:4px">
                            <button class="btn btn--primary btn--sm" style="flex:1" on:click={move |_| {
                                let s = ctx.settings.get_untracked();
                                spawn_local(async move {
                                    match api::save_settings(&s).await {
                                        Ok(_) => ctx.push_toast("success", "Đã lưu cài đặt".to_string()),
                                        Err(e) => ctx.push_toast("error", e),
                                    }
                                });
                            }}>"💾 Lưu Cài Đặt"</button>
                            <button class="btn btn--ghost btn--sm" title="Đặt lại mặc định" on:click={move |_| {
                                let def = InvoiceSettings::default();
                                ctx.set_settings.set(def.clone());
                                spawn_local(async move {
                                    let _ = api::save_settings(&def).await;
                                    ctx.push_toast("info", "Đã đặt lại cài đặt mặc định".to_string());
                                });
                            }}>"🔄 Mặc định"</button>
                        </div>
                    </div>
                </div>
            </Show>
        </aside>
    }
}

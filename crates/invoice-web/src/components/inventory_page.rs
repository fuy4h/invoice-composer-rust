use std::collections::HashMap;

use invoice_core::{format_vnd_number, Material};
use leptos::*;

use crate::api;
use crate::state::{confirm_action, format_amount_k, AppCtx};

#[component]
pub fn InventoryPage(ctx: AppCtx) -> impl IntoView {
    let (inv_subtab, set_inv_subtab) = create_signal("stock".to_string());
    let (inv_filter, set_inv_filter) = create_signal(String::new());
    let (inv_sort, set_inv_sort) = create_signal("name".to_string());
    let (expanded_log_ts, set_expanded_log_ts) = create_signal::<Option<i64>>(None);

    // Add material form
    let (new_name, set_new_name) = create_signal(String::new());
    let (new_price_k, set_new_price_k) = create_signal(String::new());
    let (new_price2_k, set_new_price2_k) = create_signal(String::new());
    let (new_stock, set_new_stock) = create_signal("100".to_string());
    let (new_unit, set_new_unit) = create_signal("cái".to_string());

    // Inline edit material modal/row in inventory
    let (editing_mat, set_editing_mat) = create_signal::<Option<String>>(None);
    let (edit_name, set_edit_name) = create_signal(String::new());
    let (edit_code, set_edit_code) = create_signal(String::new());
    let (edit_p1, set_edit_p1) = create_signal(String::new());
    let (edit_p2, set_edit_p2) = create_signal(String::new());
    let (edit_unit, set_edit_unit) = create_signal(String::new());
    let (edit_stock, set_edit_stock) = create_signal(String::new());

    let apply_stock_change = move |id: String, next: i64, show_toast: bool| {
        let clamped = next.max(0);
        // Cập nhật lạc quan ngay vào signal cục bộ thay vì tải lại toàn bộ snapshot DB
        ctx.set_inventory.update(|list| {
            if let Some(m) = list.iter_mut().find(|x| x.id == id) {
                m.stock = clamped;
            }
        });
        ctx.set_materials.update(|list| {
            if let Some(m) = list.iter_mut().find(|x| x.id == id) {
                m.stock = clamped;
            }
        });
        spawn_local(async move {
            match api::update_inventory_stock(&id, clamped).await {
                Ok(_) => {
                    if show_toast {
                        ctx.push_toast("info", format!("Đã cập nhật tồn kho = {clamped}"));
                    }
                }
                Err(e) => {
                    ctx.reload_state();
                    ctx.push_toast("error", e);
                }
            }
        });
    };

    let on_add_material = move |_| {
        let name = new_name.get_untracked().trim().to_string();
        let p1_k: f64 = new_price_k.get_untracked().trim().parse().unwrap_or(0.0);
        let p2_k: f64 = new_price2_k.get_untracked().trim().parse().unwrap_or(0.0);
        let stock: i64 = new_stock.get_untracked().trim().parse().unwrap_or(0);
        let unit = new_unit.get_untracked().trim().to_string();
        if name.is_empty() || (p1_k <= 0.0 && p2_k <= 0.0) {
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
        spawn_local(async move {
            match api::add_material(name, to_vnd(p1_k), to_vnd(p2_k), stock, unit).await {
                Ok(mat) => {
                    set_new_name.set(String::new());
                    set_new_price_k.set(String::new());
                    set_new_price2_k.set(String::new());
                    ctx.set_materials.update(|l| l.push(mat.clone()));
                    ctx.set_inventory.update(|l| l.push(mat));
                    ctx.push_toast("success", "Đã thêm vật tư vào kho & danh mục".to_string());
                }
                Err(e) => ctx.push_toast("error", e),
            }
        });
    };

    view! {
        <main style="padding:var(--space-5);overflow-y:auto;height:calc(100vh - 60px)">
            <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:16px;flex-wrap:wrap;gap:10px">
                <h2 style="margin:0">"📦 Tồn Kho Thực Tế & Lịch Sử Chốt"</h2>
                <div style="display:flex;gap:8px;flex-wrap:wrap">
                    <button class="btn btn--success btn--sm" on:click={move |_| {
                        spawn_local(async move {
                            if let Err(e) = api::download_inventory_export("xlsx").await {
                                ctx.push_toast("error", e);
                            }
                        });
                    }}>"📊 Xuất XLSX"</button>
                    <button class="btn btn--ocr btn--sm" on:click={move |_| {
                        spawn_local(async move {
                            if let Err(e) = api::download_inventory_export("json").await {
                                ctx.push_toast("error", e);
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
                                    ctx.reload_state();
                                    ctx.push_toast("info", "Đã đồng bộ tồn kho về danh mục gốc".to_string());
                                }
                                Err(e) => ctx.push_toast("error", e),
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
                >{move || format!("📋 Lịch Sử Chốt ({})", ctx.daily_logs.get().len())}</button>
            </div>

            <Show when={move || inv_subtab.get() == "stock"} fallback=|| ()>
                <div class="card" style="padding:16px">
                    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:12px;flex-wrap:wrap;gap:10px">
                        <div style="display:flex;gap:10px;flex-wrap:wrap;font-size:12px">
                            {move || {
                                let list = ctx.inventory.get();
                                let thr = ctx.settings.get().stock_warn_threshold;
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

                    <Show when={move || editing_mat.get().is_some()} fallback=|| ()>
                        <div style="margin-bottom:12px;padding:12px;border-radius:var(--radius-md);background:var(--bg-tertiary);border:1.5px solid var(--blue-400)">
                            <div style="font-weight:700;font-size:13px;margin-bottom:8px">"✏️ Chỉnh Sửa Thông Tin Vật Tư"</div>
                            <div style="display:grid;grid-template-columns:2fr 1fr 1fr 1fr 90px;gap:8px;align-items:center">
                                <input type="text" class="form-input" placeholder="Tên vật tư"
                                    prop:value={edit_name}
                                    on:input={move |ev| set_edit_name.set(event_target_value(&ev))}
                                />
                                <input type="number" class="form-input" placeholder="Giá 1 (k)"
                                    prop:value={edit_p1}
                                    on:input={move |ev| set_edit_p1.set(event_target_value(&ev))}
                                />
                                <input type="number" class="form-input" placeholder="Giá 2 (k)"
                                    prop:value={edit_p2}
                                    on:input={move |ev| set_edit_p2.set(event_target_value(&ev))}
                                />
                                <input type="number" class="form-input" placeholder="Tồn kho"
                                    prop:value={edit_stock}
                                    on:input={move |ev| set_edit_stock.set(event_target_value(&ev))}
                                />
                                <input type="text" class="form-input" placeholder="ĐVT"
                                    prop:value={edit_unit}
                                    on:input={move |ev| set_edit_unit.set(event_target_value(&ev))}
                                />
                            </div>
                            <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:8px">
                                <button class="btn btn--ghost btn--xs" on:click={move |_| set_editing_mat.set(None)}>"Hủy"</button>
                                <button class="btn btn--primary btn--xs" on:click={move |_| {
                                    let Some(save_id) = editing_mat.get_untracked() else { return };
                                    let nm = edit_name.get_untracked();
                                    let cd = edit_code.get_untracked();
                                    let p1_k: f64 = edit_p1.get_untracked().trim().parse().unwrap_or(0.0);
                                    let p2_k: f64 = edit_p2.get_untracked().trim().parse().unwrap_or(0.0);
                                    let st: i64 = edit_stock.get_untracked().trim().parse().unwrap_or(0);
                                    let un = edit_unit.get_untracked();
                                    let to_vnd = |p: f64| -> i64 {
                                        if p <= 0.0 { 0 } else if p >= 1000.0 { p.round() as i64 } else { (p * 1000.0).round() as i64 }
                                    };
                                    spawn_local(async move {
                                        match api::update_material(&save_id, nm, cd, to_vnd(p1_k), to_vnd(p2_k), st, un).await {
                                            Ok(updated) => {
                                                ctx.set_inventory.update(|list| {
                                                    if let Some(slot) = list.iter_mut().find(|x| x.id == save_id) {
                                                        *slot = updated.clone();
                                                    }
                                                });
                                                ctx.set_materials.update(|list| {
                                                    if let Some(slot) = list.iter_mut().find(|x| x.id == save_id) {
                                                        *slot = updated.clone();
                                                    }
                                                });
                                                set_editing_mat.set(None);
                                                ctx.push_toast("success", "Đã cập nhật vật tư".to_string());
                                            }
                                            Err(e) => ctx.push_toast("error", e),
                                        }
                                    });
                                }}>"💾 Lưu Thay Đổi"</button>
                            </div>
                        </div>
                    </Show>

                    <div style="overflow-x:auto">
                        <table style="width:100%;border-collapse:collapse;font-size:13px">
                            <thead>
                                <tr style="text-align:left;border-bottom:1px solid var(--border-muted)">
                                    <th style="padding:8px">"Tên Vật Tư"</th>
                                    <th style="padding:8px">"ĐVT"</th>
                                    <th style="padding:8px">"Giá Bán 1 / 2"</th>
                                    <th style="padding:8px;width:220px">"Điều Chỉnh Tồn Kho"</th>
                                    <th style="padding:8px;width:96px;text-align:center">"Thao Tác"</th>
                                </tr>
                            </thead>
                            <tbody>
                                <For
                                    each={move || {
                                        let q = inv_filter.get().to_lowercase();
                                        let sort_by = inv_sort.get();
                                        let mut list: Vec<Material> = ctx
                                            .inventory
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
                                    key={|m| format!("{}_{}_{}_{}_{}", m.id, m.name, m.price_vnd, m.price_vnd2, m.stock)}
                                    children={move |m| {
                                        let price_vnd = m.effective_primary_vnd();
                                        let price2_str = if m.price_vnd2 > 0 && m.price_vnd2 != price_vnd {
                                            format!(" / {}đ", format_vnd_number(m.price_vnd2))
                                        } else {
                                            String::new()
                                        };
                                        let id_minus = m.id.clone();
                                        let id_input = m.id.clone();
                                        let id_plus = m.id.clone();
                                        let id_del = m.id.clone();
                                        let m_edit = m.clone();
                                        let cur_stock = m.stock;
                                        view! {
                                            <tr style="border-bottom:1px solid var(--border-subtle)">
                                                <td style="padding:8px;font-weight:500">{m.name}</td>
                                                <td style="padding:8px">{m.unit}</td>
                                                <td style="padding:8px">{format!("{}đ{price2_str}", format_vnd_number(price_vnd))}</td>
                                                <td style="padding:8px">
                                                    <div style="display:flex;align-items:center;gap:4px">
                                                        <button class="btn btn--ghost btn--xs" on:click={move |_| {
                                                            apply_stock_change(id_minus.clone(), cur_stock - 1, false);
                                                        }}>"−"</button>
                                                        <input type="number" min="0" class="form-input"
                                                            style="width:76px;padding:3px 6px;font-size:12px;text-align:center"
                                                            prop:value={cur_stock.to_string()}
                                                            on:change={move |ev| {
                                                                if let Ok(val) = event_target_value(&ev).trim().parse::<i64>() {
                                                                    apply_stock_change(id_input.clone(), val, true);
                                                                }
                                                            }}
                                                        />
                                                        <button class="btn btn--ghost btn--xs" on:click={move |_| {
                                                            apply_stock_change(id_plus.clone(), cur_stock + 1, false);
                                                        }}>"+"</button>
                                                    </div>
                                                </td>
                                                <td style="padding:8px;text-align:center;white-space:nowrap">
                                                    <button class="btn btn--ghost btn--xs" title="Sửa vật tư" style="margin-right:4px" on:click={move |_| {
                                                        set_edit_name.set(m_edit.name.clone());
                                                        set_edit_code.set(m_edit.code.clone());
                                                        set_edit_p1.set(if m_edit.price_vnd > 0 { format_amount_k(m_edit.price_vnd as f64 / 1000.0) } else { String::new() });
                                                        set_edit_p2.set(if m_edit.price_vnd2 > 0 { format_amount_k(m_edit.price_vnd2 as f64 / 1000.0) } else { String::new() });
                                                        set_edit_stock.set(m_edit.stock.to_string());
                                                        set_edit_unit.set(m_edit.unit.clone());
                                                        set_editing_mat.set(Some(m_edit.id.clone()));
                                                    }}>"✏️"</button>
                                                    <button class="btn btn--danger btn--xs" title="Xóa vật tư" on:click={move |_| {
                                                        if !confirm_action("Xóa vật tư này khỏi tồn kho và danh mục?") {
                                                            return;
                                                        }
                                                        let id = id_del.clone();
                                                        spawn_local(async move {
                                                            match api::delete_inventory_item(&id).await {
                                                                Ok(_) => {
                                                                    ctx.set_inventory.update(|l| l.retain(|x| x.id != id));
                                                                    ctx.set_materials.update(|l| l.retain(|x| x.id != id));
                                                                    ctx.push_toast("info", "Đã xóa vật tư".to_string());
                                                                }
                                                                Err(e) => ctx.push_toast("error", e),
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
                            <input type="number" class="form-input" placeholder="Giá bán 1 (k)"
                                prop:value={new_price_k}
                                on:input={move |ev| set_new_price_k.set(event_target_value(&ev))}
                            />
                            <input type="number" class="form-input" placeholder="Giá bán 2 (k · tuỳ chọn)"
                                prop:value={new_price2_k}
                                on:input={move |ev| set_new_price2_k.set(event_target_value(&ev))}
                            />
                        </div>
                        <div class="form-row">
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
                        <h3 style="margin:0">{move || format!("Lịch sử chốt ({} đợt)", ctx.daily_logs.get().len())}</h3>
                        <Show when={move || !ctx.daily_logs.get().is_empty()} fallback=|| ()>
                            <button class="btn btn--danger btn--xs" on:click={move |_| {
                                if !confirm_action("Xóa toàn bộ lịch sử chốt kho?") {
                                    return;
                                }
                                spawn_local(async move {
                                    match api::clear_daily_logs().await {
                                        Ok(_) => {
                                            ctx.set_daily_logs.set(Vec::new());
                                            ctx.push_toast("warning", "Đã xóa lịch sử chốt".to_string());
                                        }
                                        Err(e) => ctx.push_toast("error", e),
                                    }
                                });
                            }}>"🗑 Xóa lịch sử"</button>
                        </Show>
                    </div>
                    <For
                        each={move || ctx.daily_logs.get()}
                        key={|l| l.timestamp}
                        children={move |l| {
                            let ts = l.timestamp;
                            let used = l.used_qtys.clone();
                            let mat_map: HashMap<String, String> = ctx
                                .materials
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
    }
}

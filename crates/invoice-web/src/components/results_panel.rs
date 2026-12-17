use invoice_core::{
    format_vnd_number, format_voucher_code, get_combo_signature, InvoiceItem, InvoiceResult,
    RerollRequest,
};
use leptos::*;

use crate::api;
use crate::state::{build_neighbor_context, confirm_action, format_amount_k, AppCtx};

fn render_items_table(items: Vec<InvoiceItem>, stock_warn_threshold: i64) -> impl IntoView {
    view! {
        <table style="width:100%;border-collapse:collapse;font-size:13px">
            <thead>
                <tr style="text-align:left;border-bottom:1px solid var(--border-muted);color:var(--text-secondary)">
                    <th style="padding:4px">"Vật Tư"</th>
                    <th style="padding:4px">"SL"</th>
                    <th style="padding:4px">"ĐVT"</th>
                    <th style="padding:4px">"Đơn Giá"</th>
                    <th style="padding:4px">"Thành Tiền"</th>
                </tr>
            </thead>
            <tbody>
                {items.into_iter().map(|it| {
                    let base_p = if it.price_source == "H" { it.mat.price_vnd2 } else { it.mat.price_vnd };
                    let low_stock = it.mat.stock < stock_warn_threshold;
                    let adj_badge = if it.is_adjusted && it.delta_vnd != 0 {
                        let sign = if it.delta_vnd > 0 { "+" } else { "" };
                        let cls = if it.delta_vnd >= 1000 && it.delta_vnd <= 10_000 {
                            "badge badge--info"
                        } else {
                            "badge badge--neutral"
                        };
                        Some(view! {
                            <span class=cls style="margin-left:6px;font-size:10px"
                                title={format!("Giá niêm yết gốc: {}đ", format_vnd_number(base_p))}>
                                {format!("⚡ {sign}{}đ/đvt", format_vnd_number(it.delta_vnd))}
                            </span>
                        })
                    } else {
                        None
                    };
                    view! {
                        <tr>
                            <td style="padding:4px">
                                <span>{it.mat.name}</span>
                                {if low_stock {
                                    view! { <span class="badge badge--warning" style="margin-left:6px;font-size:10px">"⚠️ Tồn thấp"</span> }.into_view()
                                } else {
                                    view! { <span></span> }.into_view()
                                }}
                                {adj_badge}
                            </td>
                            <td style="padding:4px">{it.qty}</td>
                            <td style="padding:4px">{it.mat.unit}</td>
                            <td style="padding:4px">{format!("{}đ", format_vnd_number(it.unit_price_vnd))}</td>
                            <td style="padding:4px;font-weight:600">{format!("{}đ", format_vnd_number(it.subtotal_vnd))}</td>
                        </tr>
                    }
                }).collect_view()}
            </tbody>
        </table>
    }
}

fn recompute_gop_don_invoice(slot: &mut InvoiceResult) {
    let mut all_items = Vec::new();
    let mut all_warnings = Vec::new();
    let mut all_replacements = Vec::new();
    let mut total_k = 0.0f64;
    let mut target_sum = 0.0f64;
    let mut all_ok = !slot.line_results.is_empty();

    for lr in &slot.line_results {
        all_items.extend(lr.result.items.clone());
        all_warnings.extend(lr.result.warnings.clone());
        all_replacements.extend(lr.result.replacements.clone());
        total_k += lr.result.total;
        target_sum += lr.sub_target;
        if !lr.result.success {
            all_ok = false;
        }
    }

    let diff_k = ((total_k - target_sum).abs() * 100.0).round() / 100.0;
    slot.items = all_items;
    slot.warnings = all_warnings;
    slot.replacements = all_replacements;
    slot.total = (total_k * 100.0).round() / 100.0;
    slot.diff = diff_k;
    slot.success = all_ok;
    slot.partial = !all_ok && diff_k <= 10.0;
    slot.message = if all_ok {
        format!("✓ Gộp đơn khớp chính xác — {} dòng vật tư", slot.line_results.len())
    } else {
        format!("≈ Gộp đơn gần khớp (chênh {diff_k:.1}k)")
    };
}

#[component]
pub fn ResultsPanel(ctx: AppCtx) -> impl IntoView {
    view! {
        <Show when={move || !ctx.results.get().is_empty()} fallback=|| ()>
            <div class="card" style="padding:var(--space-4)">
                <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:12px;flex-wrap:wrap;gap:8px">
                    <h3 style="margin:0;font-size:15px">
                        {move || {
                            let list = ctx.results.get();
                            let ok = list.iter().filter(|r| r.success).count();
                            format!("📋 Kết Quả ({ok}/{} hóa đơn khớp chính xác)", list.len())
                        }}
                    </h3>
                    <div style="display:flex;gap:8px;flex-wrap:wrap">
                        <button class="btn btn--success btn--sm" on:click={move |_| {
                            if !confirm_action("Chốt hóa đơn hôm nay, trừ tồn kho và tự động xuất file MISA + Tồn kho?") {
                                return;
                            }
                            let r = ctx.results.get_untracked();
                            let bh = ctx.so_chung_tu.get_untracked();
                            let xk = ctx.so_phieu_xuat.get_untracked();
                            let dt = ctx.ngay_chung_tu.get_untracked();
                            spawn_local(async move {
                                match api::commit_results(r.clone()).await {
                                    Ok(_) => {
                                        ctx.reload_state();
                                        ctx.push_toast("success", "Đã chốt hóa đơn & trừ tồn kho!".to_string());
                                        if let Err(e) = api::download_export("xlsx", r, bh, xk, dt).await {
                                            ctx.push_toast("error", format!("Lỗi xuất MISA: {e}"));
                                        }
                                        if let Err(e) = api::download_inventory_export("xlsx").await {
                                            ctx.push_toast("error", format!("Lỗi xuất tồn kho: {e}"));
                                        }
                                    }
                                    Err(e) => ctx.push_toast("error", e),
                                }
                            });
                        }}>"✅ Chốt Kho"</button>
                        <button class="btn btn--success btn--sm" on:click={move |_| {
                            let r = ctx.results.get_untracked();
                            let bh = ctx.so_chung_tu.get_untracked();
                            let xk = ctx.so_phieu_xuat.get_untracked();
                            let dt = ctx.ngay_chung_tu.get_untracked();
                            spawn_local(async move {
                                if let Err(e) = api::download_export("xlsx", r, bh, xk, dt).await {
                                    ctx.push_toast("error", e);
                                }
                            });
                        }}>"📊 .XLSX (MISA)"</button>
                        <button class="btn btn--info btn--sm" on:click={move |_| {
                            let r = ctx.results.get_untracked();
                            let bh = ctx.so_chung_tu.get_untracked();
                            let xk = ctx.so_phieu_xuat.get_untracked();
                            let dt = ctx.ngay_chung_tu.get_untracked();
                            spawn_local(async move {
                                if let Err(e) = api::download_export("csv", r, bh, xk, dt).await {
                                    ctx.push_toast("error", e);
                                }
                            });
                        }}>"📄 .CSV"</button>
                        <button class="btn btn--warning btn--sm" on:click={move |_| {
                            let r = ctx.results.get_untracked();
                            let bh = ctx.so_chung_tu.get_untracked();
                            let xk = ctx.so_phieu_xuat.get_untracked();
                            let dt = ctx.ngay_chung_tu.get_untracked();
                            spawn_local(async move {
                                if let Err(e) = api::download_export("txt", r, bh, xk, dt).await {
                                    ctx.push_toast("error", e);
                                }
                            });
                        }}>"📝 .TXT"</button>
                        <button class="btn btn--ocr btn--sm" on:click={move |_| {
                            let r = ctx.results.get_untracked();
                            let bh = ctx.so_chung_tu.get_untracked();
                            let xk = ctx.so_phieu_xuat.get_untracked();
                            let dt = ctx.ngay_chung_tu.get_untracked();
                            spawn_local(async move {
                                if let Err(e) = api::download_export("json", r, bh, xk, dt).await {
                                    ctx.push_toast("error", e);
                                }
                            });
                        }}>"{} .JSON"</button>
                    </div>
                </div>

                <div style="display:flex;flex-direction:column;gap:12px">
                    <For
                        each={move || ctx.results.get().into_iter().enumerate().collect::<Vec<_>>()}
                        key={|(idx, res)| format!("{idx}_{}_{}", res.total, get_combo_signature(&res.items))}
                        children={move |(idx, res)| {
                            let target_val = ctx
                                .composed_targets
                                .get_untracked()
                                .get(idx)
                                .copied()
                                .unwrap_or(res.total);
                            let exclude_ids: Vec<String> =
                                res.items.iter().map(|i| i.mat.id.clone()).collect();
                            let sig = get_combo_signature(&res.items);
                            let is_gop_card = res.is_gop_don && !res.line_results.is_empty();
                            let res_items = res.items.clone();
                            let line_results = res.line_results.clone();
                            let res_warnings = res.warnings.clone();
                            let res_replacements = res.replacements.clone();
                            let exhausted = res.exhausted_all_rerolls;
                            let thr = ctx.settings.get_untracked().stock_warn_threshold;
                            let time_badge = ctx
                                .composed_times
                                .get_untracked()
                                .get(idx)
                                .cloned()
                                .unwrap_or_default();
                            let accuracy = if target_val > 0.0 {
                                ((1.0 - (res.diff.abs() / target_val)) * 100.0).clamp(0.0, 100.0)
                            } else {
                                100.0
                            };

                            view! {
                                <div style="border:1.5px solid var(--border-muted);border-radius:var(--radius-md);padding:12px;background:var(--bg-tertiary)">
                                    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px;flex-wrap:wrap;gap:6px">
                                        <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap">
                                            <strong>{format!("HĐ #{} — {}k / {}k VND", idx + 1, format_amount_k(res.total), format_amount_k(target_val))}</strong>
                                            <span class="badge--bh">{move || format_voucher_code("BH", &ctx.so_chung_tu.get(), 6001, idx)}</span>
                                            <span class="badge--xk">{move || format_voucher_code("XK", &ctx.so_phieu_xuat.get(), 6001, idx)}</span>
                                            {if is_gop_card {
                                                view! {
                                                    <span class="badge badge--cat" style="font-size:11px">
                                                        {format!("🧩 Gộp Đơn · {} dòng", line_results.len())}
                                                    </span>
                                                }.into_view()
                                            } else {
                                                view! { <span></span> }.into_view()
                                            }}
                                            {if !time_badge.trim().is_empty() {
                                                view! { <span class="badge--time">{format!("🕒 {time_badge}")}</span> }.into_view()
                                            } else {
                                                view! { <span></span> }.into_view()
                                            }}
                                            <span style="font-size:11px;padding:2px 6px;border-radius:4px;background:var(--bg-secondary);color:var(--text-secondary)">
                                                {format!("Khớp {:.1}% · Chênh {}k", accuracy, format_amount_k(res.diff))}
                                            </span>
                                            <span style="margin-left:4px;font-size:12px;color:var(--text-secondary)">{res.message.clone()}</span>
                                        </div>

                                        {if !is_gop_card {
                                            view! {
                                                <button class="btn btn--warning btn--xs" on:click={move |_| {
                                                    let key = format!("{idx}");
                                                    let mut excl = ctx
                                                        .seen_signatures
                                                        .get_untracked()
                                                        .get(&key)
                                                        .cloned()
                                                        .unwrap_or_default();
                                                    if !sig.is_empty() && !excl.contains(&sig) {
                                                        excl.push(sig.clone());
                                                    }
                                                    ctx.set_seen_signatures.update(|m| {
                                                        m.insert(key, excl.clone());
                                                    });
                                                    let all_res = ctx.results.get_untracked();
                                                    let (neighbor_last_used, neighbor_usage_counts) =
                                                        build_neighbor_context(&all_res, idx);
                                                    let req = RerollRequest {
                                                        target: target_val,
                                                        exclude_mat_ids: exclude_ids.clone(),
                                                        exclude_signatures: excl,
                                                        current_index: idx,
                                                        is_gop_don: false,
                                                        neighbor_last_used,
                                                        neighbor_usage_counts,
                                                    };
                                                    spawn_local(async move {
                                                        match api::reroll(req).await {
                                                            Ok(new_res) => {
                                                                if new_res.exhausted_all_rerolls {
                                                                    ctx.push_toast("warning", format!("HĐ #{}: Đã duyệt hết các tổ hợp khả dĩ", idx + 1));
                                                                }
                                                                ctx.set_results.update(|list| {
                                                                    if let Some(slot) = list.get_mut(idx) {
                                                                        *slot = new_res;
                                                                    }
                                                                });
                                                            }
                                                            Err(e) => ctx.push_toast("error", e),
                                                        }
                                                    });
                                                }}>"🎲 Đổi"</button>
                                            }.into_view()
                                        } else {
                                            view! { <span></span> }.into_view()
                                        }}
                                    </div>

                                    {if exhausted {
                                        view! {
                                            <div style="font-size:11px;color:var(--color-warning);margin-bottom:6px">
                                                "ℹ️ Đã hết tổ hợp mới, quay lại tổ hợp tối ưu khả dụng."
                                            </div>
                                        }.into_view()
                                    } else {
                                        view! { <span></span> }.into_view()
                                    }}

                                    {if !res_warnings.is_empty() {
                                        view! {
                                            <div style="display:flex;flex-direction:column;gap:4px;margin-bottom:8px">
                                                {res_warnings.into_iter().map(|w| {
                                                    let level_label = if w.level == "critical" { "tồn cực thấp" } else { "sắp hết" };
                                                    let rep_hint = res_replacements
                                                        .iter()
                                                        .find(|r| r.original_id == w.mat.id)
                                                        .map(|r| format!(
                                                            " · 💡 Gợi ý thay bằng: {} ({}đ, tồn {} {})",
                                                            r.replacement.name,
                                                            format_vnd_number(r.replacement.effective_primary_vnd()),
                                                            r.replacement.stock,
                                                            r.replacement.unit
                                                        ))
                                                        .unwrap_or_default();
                                                    view! {
                                                        <span class="badge--warn" style="font-size:11px;width:fit-content">
                                                            {format!("⚠️ {} ({}: còn {} {}){}", w.mat.name, level_label, w.mat.stock, w.mat.unit, rep_hint)}
                                                        </span>
                                                    }
                                                }).collect_view()}
                                            </div>
                                        }.into_view()
                                    } else {
                                        view! { <span></span> }.into_view()
                                    }}

                                    {if is_gop_card {
                                        view! {
                                            <div style="display:flex;flex-direction:column;gap:8px">
                                                {line_results.into_iter().enumerate().map(|(line_idx, lr)| {
                                                    let sub_target = lr.sub_target;
                                                    let line_sig = get_combo_signature(&lr.result.items);
                                                    let line_excl_ids: Vec<String> = lr.result.items.iter().map(|i| i.mat.id.clone()).collect();
                                                    let line_ok = lr.result.success;
                                                    let line_diff = lr.result.diff;
                                                    let line_items = lr.result.items.clone();
                                                    view! {
                                                        <div style="padding:8px 10px;border-radius:var(--radius-sm);background:var(--bg-secondary);border-left:3px solid var(--blue-400)">
                                                            <div style="display:flex;align-items:center;gap:8px;margin-bottom:6px;flex-wrap:wrap">
                                                                <strong style="font-size:12px">{format!("Dòng {}", line_idx + 1)}</strong>
                                                                <span class="badge badge--neutral" style="font-size:11px">{format!("{}k", format_amount_k(sub_target))}</span>
                                                                <span style="font-size:11px;color:var(--text-secondary)">
                                                                    {if line_ok { "✓ Khớp chính xác".to_string() } else { format!("≈ Chênh {}k", format_amount_k(line_diff)) }}
                                                                </span>
                                                                <button class="btn btn--warning btn--xs" style="margin-left:auto" on:click={move |_| {
                                                                    let key = format!("{idx}_line_{line_idx}");
                                                                    let mut excl = ctx
                                                                        .seen_signatures
                                                                        .get_untracked()
                                                                        .get(&key)
                                                                        .cloned()
                                                                        .unwrap_or_default();
                                                                    if !line_sig.is_empty() && !excl.contains(&line_sig) {
                                                                        excl.push(line_sig.clone());
                                                                    }
                                                                    ctx.set_seen_signatures.update(|m| {
                                                                        m.insert(key, excl.clone());
                                                                    });
                                                                    let all_res = ctx.results.get_untracked();
                                                                    let (neighbor_last_used, neighbor_usage_counts) =
                                                                        build_neighbor_context(&all_res, idx);
                                                                    let req = RerollRequest {
                                                                        target: sub_target,
                                                                        exclude_mat_ids: line_excl_ids.clone(),
                                                                        exclude_signatures: excl,
                                                                        current_index: idx,
                                                                        is_gop_don: true,
                                                                        neighbor_last_used,
                                                                        neighbor_usage_counts,
                                                                    };
                                                                    spawn_local(async move {
                                                                        match api::reroll(req).await {
                                                                            Ok(new_line_res) => {
                                                                                if new_line_res.exhausted_all_rerolls {
                                                                                    ctx.push_toast("warning", format!("HĐ #{} Dòng {}: Đã duyệt hết tổ hợp", idx + 1, line_idx + 1));
                                                                                }
                                                                                ctx.set_results.update(|list| {
                                                                                    if let Some(slot) = list.get_mut(idx) {
                                                                                        if let Some(lr_slot) = slot.line_results.get_mut(line_idx) {
                                                                                            lr_slot.result = new_line_res;
                                                                                        }
                                                                                        recompute_gop_don_invoice(slot);
                                                                                    }
                                                                                });
                                                                            }
                                                                            Err(e) => ctx.push_toast("error", e),
                                                                        }
                                                                    });
                                                                }}>"🎲 Đổi dòng"</button>
                                                            </div>
                                                            {render_items_table(line_items, thr)}
                                                        </div>
                                                    }
                                                }).collect_view()}
                                            </div>
                                        }.into_view()
                                    } else {
                                        render_items_table(res_items, thr).into_view()
                                    }}
                                </div>
                            }
                        }}
                    />
                </div>
            </div>
        </Show>
    }
}

use crate::models::{
    BatchComposeResponse, GopDonLineResult, HistoryContext, InvoiceItem, InvoiceResult,
    InvoiceSettings, Material, PatternEntry, ReplacementSuggestion, StockWarning,
};
use rand::Rng;
use std::collections::{HashMap, HashSet};

pub fn format_vnd_number(num: i64) -> String {
    let neg = num < 0;
    let s = num.abs().to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if neg {
        format!("-{formatted}")
    } else {
        formatted
    }
}

fn round_k(vnd: i64) -> f64 {
    ((vnd as f64) / 1000.0 * 10000.0).round() / 10000.0
}

pub fn get_roundness_score(price_vnd: i64) -> i64 {
    let p = price_vnd;
    if p <= 0 {
        return -100_000;
    }
    if p % 10_000 == 0 {
        return 25_000;
    }
    if p % 5_000 == 0 {
        return 20_000;
    }
    if p % 1_000 == 0 {
        return 15_000;
    }
    if p % 500 == 0 {
        return 5_000;
    }
    if p % 100 == 0 {
        return -10_000;
    }
    -80_000
}

fn get_stock_bonus(stock: i64) -> i64 {
    if stock >= 1000 {
        4_500
    } else if stock >= 200 {
        3_000
    } else if stock >= 100 {
        1_500
    } else {
        0
    }
}

fn is_high_stock_cheap_material(mat: &Material, base_p: i64) -> bool {
    mat.stock >= 1000 && base_p > 0 && base_p < 15_000
}

fn get_max_qty_for_material(
    mat: &Material,
    base_p: i64,
    limit_q: i64,
    is_single_invoice: bool,
    target_vnd: i64,
) -> i64 {
    let stock = mat.stock.max(0);
    if stock <= 0 {
        return 0;
    }

    if is_single_invoice {
        if is_high_stock_cheap_material(mat, base_p) && target_vnd < 130_000 {
            return stock.min(25);
        }
        if base_p >= 50_000 {
            return stock.min(limit_q.max(10));
        }
        return stock.min(limit_q.max(12));
    }

    if base_p >= 50_000 {
        return stock.min(limit_q.max(8));
    }
    if base_p < 20_000 && stock >= 100 {
        return stock.min(20);
    }
    stock.min(limit_q.max(10))
}

fn get_bulk_single_item_bonus(
    target_vnd: i64,
    mat: &Material,
    base_p: i64,
    qty: i64,
    adj_p: i64,
    delta_vnd: i64,
    history_context: Option<&HistoryContext>,
) -> i64 {
    if target_vnd >= 130_000 {
        return -40_000;
    }
    if qty < 4 {
        return 0;
    }
    if !is_high_stock_cheap_material(mat, base_p) {
        return 0;
    }
    if adj_p % 1000 != 0 {
        return -50_000;
    }

    let current_idx = history_context.map(|h| h.current_index).unwrap_or(0);
    let bulk_count = history_context.map(|h| h.bulk_single_count).unwrap_or(0);
    let last_was_bulk = history_context.map(|h| h.last_was_bulk_single).unwrap_or(false);
    let current_ratio = if current_idx > 0 {
        (bulk_count as f64) / (current_idx as f64)
    } else {
        0.0
    };

    if last_was_bulk && current_ratio >= 0.45 {
        return -15_000;
    }

    let mut bonus = 42_000;
    if (5..=20).contains(&qty) {
        bonus += 14_000.min((qty - 3) * 1000);
    }
    if delta_vnd == 0 {
        bonus += 10_000;
    }
    bonus
}

fn get_type_bonus_for_target(
    target_vnd: i64,
    type_count: usize,
    is_gop_don: bool,
    history_context: Option<&HistoryContext>,
) -> i64 {
    if is_gop_don {
        return 0;
    }
    let single_streak = history_context.map(|h| h.single_item_streak).unwrap_or(0);

    if target_vnd < 130_000 {
        let two_item_boost = if single_streak >= 1 { 10_000 } else { 0 };
        return match type_count {
            1 => 38_000,
            2 => 24_000 + two_item_boost,
            3 => -25_000,
            _ => -90_000,
        };
    }

    if target_vnd < 300_000 {
        let two_item_boost = if single_streak >= 1 { 14_000 } else { 0 };
        return match type_count {
            1 => 32_000,
            2 => 28_000 + two_item_boost,
            3 => {
                if single_streak >= 2 {
                    12_000
                } else {
                    -15_000
                }
            }
            _ => -90_000,
        };
    }

    let multi_combo_count = history_context.map(|h| h.multi_combo_count).unwrap_or(0);
    let current_idx = history_context.map(|h| h.current_index).unwrap_or(0);
    let allow_occasional_3 = target_vnd >= 300_000
        && (current_idx == 0 || ((multi_combo_count as f64) / (current_idx.max(1) as f64)) < 0.30);

    match type_count {
        1 => 30_000,
        2 => 34_000,
        3 => {
            if allow_occasional_3 {
                24_000
            } else {
                -10_000
            }
        }
        4 => {
            if target_vnd >= 400_000 && allow_occasional_3 {
                14_000
            } else {
                -35_000
            }
        }
        _ => -70_000,
    }
}

fn get_high_value_bonus(target_vnd: i64, unit_price_vnd: i64) -> i64 {
    if target_vnd >= 300_000 && unit_price_vnd >= 80_000 {
        return 18_000;
    }
    if target_vnd >= 500_000 && unit_price_vnd >= 100_000 {
        return 25_000;
    }
    0
}

fn get_low_value_single_bonus(
    target_vnd: i64,
    base_p: i64,
    qty: i64,
    type_count: usize,
    mat: &Material,
) -> i64 {
    if type_count != 1 || base_p > 50_000 {
        return 0;
    }
    let mut bonus = if target_vnd <= 60_000 { 20_000 } else { 0 };

    if target_vnd < 130_000 && is_high_stock_cheap_material(mat, base_p) && qty >= 4 {
        return bonus + 12_000;
    }

    match qty {
        1 => bonus += 15_000,
        2 => bonus += 10_000,
        3 => bonus += 5_000,
        q if q >= 4 => bonus -= (q - 3) * 8_000,
        _ => {}
    }
    bonus
}

fn get_cheap_in_high_value_penalty(base_p: i64, target_vnd: i64, subtotal_vnd: i64) -> i64 {
    if target_vnd < 130_000 || base_p > 15_000 {
        return 0;
    }
    let ratio = (subtotal_vnd as f64) / (target_vnd as f64);
    if ratio < 0.15 {
        150_000
    } else if ratio < 0.30 {
        90_000
    } else {
        45_000
    }
}

fn get_allowed_delta_range(base_p: i64) -> i64 {
    let p = base_p.abs();
    let tier_max = if p < 10_000 {
        3_000
    } else if p < 20_000 {
        5_000
    } else if p < 50_000 {
        10_000
    } else if p < 100_000 {
        15_000
    } else {
        ((p as f64) * 0.20).round() as i64
    };
    let hard_cap = ((p as f64) * 0.20).round() as i64;
    tier_max.min(hard_cap)
}

fn get_price_adjustment_score(delta_vnd: i64, base_p: i64, is_single_item: bool) -> i64 {
    if delta_vnd == 0 || base_p <= 0 {
        return 0;
    }
    let abs_delta = delta_vnd.abs();
    let pct = (abs_delta as f64) / (base_p as f64);

    if delta_vnd > 0 {
        let mut bonus = if is_single_item { 22_000 } else { 12_000 };
        if (0.02..=0.14).contains(&pct) {
            bonus += 18_000;
        } else if pct > 0.14 && pct <= 0.20 {
            bonus += 10_000;
        } else {
            bonus += 8_000;
        }
        let cost = ((abs_delta as f64) * 0.10).round() as i64;
        return bonus - cost;
    }

    let mut penalty =
        (if is_single_item { 4_000 } else { 14_000 }) + ((abs_delta as f64) * 0.3).round() as i64;
    if pct > 0.05 {
        let excess = pct - 0.05;
        penalty += 80_000 + (excess * 250_000.0).round() as i64;
    }
    -penalty
}

fn get_duplicate_price_penalty_lite(items: &[LiteItem], usable: &[&Material]) -> i64 {
    if items.len() < 2 {
        return 0;
    }
    let mut penalty = 0;
    for i in 0..items.len() {
        let bp1 = usable[items[i].mat_idx]
            .effective_primary_vnd()
            .max(items[i].unit_price_vnd);
        let up1 = items[i].unit_price_vnd;
        for j in (i + 1)..items.len() {
            let bp2 = usable[items[j].mat_idx]
                .effective_primary_vnd()
                .max(items[j].unit_price_vnd);
            let up2 = items[j].unit_price_vnd;
            if bp1 <= 0 || bp2 <= 0 {
                continue;
            }
            if up1 == up2 || bp1 == bp2 {
                penalty += 90_000;
                continue;
            }
            let diff_bp = (bp1 - bp2).abs();
            let diff_up = (up1 - up2).abs();
            let min_bp = bp1.min(bp2);
            let min_up = up1.min(up2);

            if diff_bp <= 2000
                || diff_up <= 2000
                || (min_bp >= 20_000 && (diff_bp as f64) / (min_bp as f64) <= 0.05)
                || (min_up >= 20_000 && (diff_up as f64) / (min_up as f64) <= 0.05)
            {
                penalty += 65_000;
            }
        }
    }
    penalty
}

fn get_quantity_consolidation_bonus_lite(items: &[LiteItem]) -> i64 {
    if items.is_empty() {
        return 0;
    }
    let mut bonus = 0;
    for it in items {
        if it.qty == 2 {
            bonus += 10_000;
        } else if it.qty == 3 {
            bonus += 7_000;
        } else if (4..=6).contains(&it.qty) {
            bonus += 4_000;
        }
    }
    ((bonus as f64) / (items.len() as f64)).round() as i64
}

fn get_effective_cooldown_for_material(
    mat_id: &str,
    base_cooldown: i64,
    last_qty_used: &HashMap<String, i64>,
) -> i64 {
    let prev_qty = last_qty_used.get(mat_id).copied().unwrap_or(0);
    if prev_qty >= 15 {
        base_cooldown + 3
    } else if prev_qty >= 8 {
        base_cooldown + 2
    } else if prev_qty >= 5 {
        base_cooldown + 1
    } else {
        base_cooldown
    }
}

#[derive(Clone, Copy)]
struct PoolEntry {
    mat_idx: usize,
    base_p: i64,
    price_source: &'static str,
}

#[derive(Clone, Copy)]
struct LiteItem {
    mat_idx: usize,
    qty: i64,
    unit_price_vnd: i64,
    subtotal_vnd: i64,
    delta_vnd: i64,
    is_adjusted: bool,
    price_source: &'static str,
}

#[derive(Clone)]
struct LiteCandidate {
    items: Vec<LiteItem>,
    total_vnd: i64,
    total_k: f64,
    score: i64,
    final_score: i64,
    status: &'static str,
    type_count: usize,
    is_bulk_single: bool,
    has_cooldown_violation: bool,
}

struct SearchCtx<'a> {
    usable: &'a [&'a Material],
    combo_pool: &'a [PoolEntry],
    max_types: usize,
    target_vnd: i64,
    target: f64,
    limit_q: i64,
    is_gop_don: bool,
    history_context: Option<&'a HistoryContext>,
}

fn search_combos(
    ctx: &SearchCtx<'_>,
    idx: usize,
    current_sum: i64,
    current_items: &mut Vec<LiteItem>,
    current_r_score: i64,
    current_qty_bonus: i64,
    current_stock_bonus: i64,
    iter_count: &mut usize,
    candidates: &mut Vec<LiteCandidate>,
) {
    const MAX_ITER: usize = 35_000;
    const MAX_CANDIDATES: usize = 2_500;
    *iter_count += 1;
    if *iter_count > MAX_ITER || candidates.len() >= MAX_CANDIDATES {
        return;
    }

    let current_count = current_items.len();
    let rem = ctx.target_vnd - current_sum;

    if rem > 0 && current_count >= 1 && current_count < ctx.max_types {
        for item in &ctx.combo_pool[idx..] {
            if candidates.len() >= MAX_CANDIDATES {
                return;
            }
            let mat = ctx.usable[item.mat_idx];
            if current_items.iter().any(|it| it.mat_idx == item.mat_idx) {
                continue;
            }
            if ctx.target_vnd >= 130_000 && item.base_p < 15_000 {
                continue;
            }

            let max_q =
                get_max_qty_for_material(mat, item.base_p, ctx.limit_q, false, ctx.target_vnd);
            for q in 1..=max_q {
                if rem % q != 0 {
                    continue;
                }
                let adj_p = rem / q;
                let delta = adj_p - item.base_p;
                let abs_delta = delta.abs();

                let combo_allowed_delta = get_allowed_delta_range(item.base_p);
                if abs_delta > combo_allowed_delta || adj_p <= 0 {
                    continue;
                }

                if ctx.target_vnd >= 100_000
                    && item.base_p <= 15_000
                    && ((rem as f64) / (ctx.target_vnd as f64)) < 0.25
                {
                    continue;
                }

                let type_count_val = current_count + 1;
                let item_q_bonus = if q <= 5 {
                    (6 - q) * 500
                } else if q >= 10 && item.base_p >= 20_000 {
                    -(q - 9) * 6_000
                } else {
                    0
                };

                let avg_r_score = ((current_r_score + get_roundness_score(adj_p)) as f64
                    / (type_count_val as f64))
                    .round() as i64;
                let avg_q_bonus = ((current_qty_bonus + item_q_bonus) as f64
                    / (type_count_val as f64))
                    .round() as i64;
                let avg_stock_bonus = ((current_stock_bonus + get_stock_bonus(mat.stock)) as f64
                    / (type_count_val as f64))
                    .round() as i64;

                let mut candidate_items = Vec::with_capacity(type_count_val);
                candidate_items.extend_from_slice(current_items);
                candidate_items.push(LiteItem {
                    mat_idx: item.mat_idx,
                    qty: q,
                    unit_price_vnd: adj_p,
                    subtotal_vnd: rem,
                    delta_vnd: delta,
                    is_adjusted: delta != 0,
                    price_source: item.price_source,
                });

                let combo_type_bonus = get_type_bonus_for_target(
                    ctx.target_vnd,
                    type_count_val,
                    ctx.is_gop_don,
                    ctx.history_context,
                );
                let high_val_bonus = get_high_value_bonus(ctx.target_vnd, adj_p);
                let dup_price_penalty =
                    get_duplicate_price_penalty_lite(&candidate_items, ctx.usable);
                let consolidation_bonus = get_quantity_consolidation_bonus_lite(&candidate_items);
                let cheap_fill_penalty =
                    get_cheap_in_high_value_penalty(item.base_p, ctx.target_vnd, rem);
                let adj_score = get_price_adjustment_score(delta, item.base_p, false);
                let base_combo_score = if delta == 0 {
                    115_000
                } else if delta > 0 {
                    92_000
                } else {
                    75_000
                };

                candidates.push(LiteCandidate {
                    items: candidate_items,
                    total_vnd: ctx.target_vnd,
                    total_k: ctx.target,
                    score: base_combo_score
                        + avg_r_score
                        + avg_q_bonus
                        + avg_stock_bonus
                        + combo_type_bonus
                        + high_val_bonus
                        + adj_score
                        + consolidation_bonus
                        - dup_price_penalty
                        - cheap_fill_penalty,
                    final_score: 0,
                    status: if delta == 0 {
                        "exact_base_combo"
                    } else if delta > 0 {
                        "adjusted_in_range_combo"
                    } else {
                        "adjusted_down_combo"
                    },
                    type_count: type_count_val,
                    is_bulk_single: false,
                    has_cooldown_violation: false,
                });
            }
        }
    }

    if current_count >= ctx.max_types - 1
        || idx >= ctx.combo_pool.len()
        || current_sum >= ctx.target_vnd
        || *iter_count > MAX_ITER
        || candidates.len() >= MAX_CANDIDATES
    {
        return;
    }

    search_combos(
        ctx,
        idx + 1,
        current_sum,
        current_items,
        current_r_score,
        current_qty_bonus,
        current_stock_bonus,
        iter_count,
        candidates,
    );

    if *iter_count > MAX_ITER || candidates.len() >= MAX_CANDIDATES {
        return;
    }

    let item = &ctx.combo_pool[idx];
    let mat = ctx.usable[item.mat_idx];
    if current_items.iter().any(|it| it.mat_idx == item.mat_idx) {
        return;
    }
    if ctx.target_vnd >= 130_000 && item.base_p < 15_000 {
        return;
    }

    let max_q = get_max_qty_for_material(mat, item.base_p, ctx.limit_q, false, ctx.target_vnd);
    for q in 1..=max_q {
        if *iter_count > MAX_ITER || candidates.len() >= MAX_CANDIDATES {
            return;
        }
        let sub_val = q * item.base_p;
        if current_sum + sub_val < ctx.target_vnd {
            if ctx.target_vnd >= 100_000
                && item.base_p <= 15_000
                && ((sub_val as f64) / (ctx.target_vnd as f64)) < 0.25
            {
                continue;
            }

            let q_bonus = if q <= 5 {
                (6 - q) * 500
            } else if q >= 10 && item.base_p >= 20_000 {
                -(q - 9) * 6_000
            } else {
                0
            };

            let item_stock_bonus = get_stock_bonus(mat.stock);
            let high_val_bonus = get_high_value_bonus(ctx.target_vnd, item.base_p);
            let cheap_pre = get_cheap_in_high_value_penalty(item.base_p, ctx.target_vnd, sub_val);

            current_items.push(LiteItem {
                mat_idx: item.mat_idx,
                qty: q,
                unit_price_vnd: item.base_p,
                subtotal_vnd: sub_val,
                delta_vnd: 0,
                is_adjusted: false,
                price_source: item.price_source,
            });

            search_combos(
                ctx,
                idx + 1,
                current_sum + sub_val,
                current_items,
                current_r_score + get_roundness_score(item.base_p),
                current_qty_bonus + q_bonus,
                current_stock_bonus + item_stock_bonus + high_val_bonus - cheap_pre,
                iter_count,
                candidates,
            );

            current_items.pop();
        }
    }
}

fn generate_candidates(
    target_vnd: i64,
    target: f64,
    usable: &[&Material],
    settings: &InvoiceSettings,
    history_context: Option<&HistoryContext>,
) -> Vec<LiteCandidate> {
    let is_gop_don = history_context.map(|h| h.is_gop_don).unwrap_or(false);
    let cfg_max_types = settings.max_types_per_invoice.clamp(1, 6) as usize;
    let max_types = if is_gop_don {
        1
    } else if target_vnd < 300_000 {
        cfg_max_types.min(3)
    } else {
        cfg_max_types.min(4)
    };
    let mut candidates = Vec::new();
    let limit_q = settings.max_qty_per_item.max(1);
    let base_cooldown = settings.invoice_cooldown.max(1);

    let mut pool = Vec::with_capacity(usable.len() * 2);
    for (mat_idx, m) in usable.iter().enumerate() {
        let p1 = m.price_vnd;
        if p1 > 0 {
            pool.push(PoolEntry {
                mat_idx,
                base_p: p1,
                price_source: "I",
            });
        }
        let p2 = m.price_vnd2;
        if p2 > 0 && p2 != p1 {
            pool.push(PoolEntry {
                mat_idx,
                base_p: p2,
                price_source: "H",
            });
        }
    }

    for item in &pool {
        let mat = usable[item.mat_idx];
        let base_p = item.base_p;
        if target_vnd >= 130_000 && base_p < 15_000 {
            continue;
        }

        let max_q = get_max_qty_for_material(mat, base_p, limit_q, true, target_vnd);
        let allowed_delta = get_allowed_delta_range(base_p);

        for q in 1..=max_q {
            if target_vnd % q != 0 {
                continue;
            }
            let adj_p = target_vnd / q;
            let delta_vnd = adj_p - base_p;
            if delta_vnd.abs() > allowed_delta {
                continue;
            }

            let round_score = get_roundness_score(adj_p);
            let is_bulk_cheap = target_vnd < 130_000
                && is_high_stock_cheap_material(mat, base_p)
                && q >= 4
                && adj_p % 1000 == 0;

            let mut qty_bonus = 0;
            if is_bulk_cheap {
                qty_bonus = 8_000;
            } else {
                if q <= 6 {
                    qty_bonus = (7 - q) * 1000;
                } else if q >= 11 {
                    qty_bonus = -(q - 10) * 6_000;
                }
                if target_vnd <= 60_000 {
                    qty_bonus += match q {
                        1 => 8_000,
                        2 => 4_000,
                        3 => 1_000,
                        _ => -(q - 3) * 4_000,
                    };
                }
            }

            let single_items = vec![LiteItem {
                mat_idx: item.mat_idx,
                qty: q,
                unit_price_vnd: adj_p,
                subtotal_vnd: target_vnd,
                delta_vnd,
                is_adjusted: delta_vnd != 0,
                price_source: item.price_source,
            }];

            let type_bonus = get_type_bonus_for_target(target_vnd, 1, is_gop_don, history_context);
            let stock_bonus_val = get_stock_bonus(mat.stock);
            let high_value_bonus_val = get_high_value_bonus(target_vnd, adj_p);
            let low_val_bonus = get_low_value_single_bonus(target_vnd, base_p, q, 1, mat);
            let consolidation_bonus = get_quantity_consolidation_bonus_lite(&single_items);
            let bulk_single_bonus = get_bulk_single_item_bonus(
                target_vnd,
                mat,
                base_p,
                q,
                adj_p,
                delta_vnd,
                history_context,
            );
            let adj_score = get_price_adjustment_score(delta_vnd, base_p, true);

            let (score, status) = if delta_vnd == 0 {
                (
                    145_000
                        + round_score
                        + qty_bonus
                        + type_bonus
                        + stock_bonus_val
                        + high_value_bonus_val
                        + low_val_bonus
                        + consolidation_bonus
                        + bulk_single_bonus,
                    "exact_base_single",
                )
            } else if delta_vnd > 0 {
                (
                    118_000
                        + round_score
                        + qty_bonus
                        + type_bonus
                        + adj_score
                        + stock_bonus_val
                        + high_value_bonus_val
                        + low_val_bonus
                        + consolidation_bonus
                        + bulk_single_bonus,
                    "adjusted_in_range_single",
                )
            } else {
                (
                    108_000
                        + round_score
                        + qty_bonus
                        + type_bonus
                        + adj_score
                        + stock_bonus_val
                        + high_value_bonus_val
                        + low_val_bonus
                        + consolidation_bonus
                        + bulk_single_bonus,
                    "adjusted_down_single",
                )
            };

            candidates.push(LiteCandidate {
                items: single_items,
                total_vnd: target_vnd,
                total_k: target,
                score,
                final_score: 0,
                status,
                type_count: 1,
                is_bulk_single: is_bulk_cheap,
                has_cooldown_violation: false,
            });
        }
    }

    if !is_gop_don && max_types >= 2 {
        let mut rng = rand::thread_rng();
        let mut scored_pool: Vec<(f64, PoolEntry)> = pool
            .into_iter()
            .map(|entry| {
                let mat = usable[entry.mat_idx];
                let mat_id = &mat.id;
                let used = history_context
                    .and_then(|h| h.usage_counts.get(mat_id).copied())
                    .unwrap_or(0);
                let daily_used = history_context
                    .and_then(|h| h.daily_used_counts.get(mat_id).copied())
                    .unwrap_or(0);
                let reroll_away = history_context
                    .and_then(|h| h.reroll_away_counts.get(mat_id).copied())
                    .unwrap_or(0);
                let last_idx = history_context.and_then(|h| h.last_used.get(mat_id).copied());
                let current_idx = history_context.map(|h| h.current_index).unwrap_or(0);
                let eff_cooldown = history_context
                    .map(|h| {
                        get_effective_cooldown_for_material(mat_id, base_cooldown, &h.last_qty_used)
                    })
                    .unwrap_or(base_cooldown);
                let in_cooldown = last_idx
                    .map(|li| (current_idx as i64 - li as i64) <= eff_cooldown)
                    .unwrap_or(false);

                let freshness_score = (if in_cooldown { -120_000.0 } else { 0.0 })
                    - ((used as f64) * 32_000.0)
                    - (if daily_used > 0 {
                        25_000.0_f64.min((daily_used as f64) * 1500.0)
                    } else {
                        0.0
                    })
                    - ((reroll_away as f64) * 8_000.0)
                    + (if used == 0 {
                        (mat.stock.min(1500) as f64) * 2.0
                    } else {
                        0.0
                    })
                    + rng.gen::<f64>() * 40_000.0;

                (freshness_score, entry)
            })
            .collect();

        scored_pool.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let combo_pool: Vec<PoolEntry> =
            scored_pool.into_iter().take(200).map(|(_, e)| e).collect();

        let ctx = SearchCtx {
            usable,
            combo_pool: &combo_pool,
            max_types,
            target_vnd,
            target,
            limit_q,
            is_gop_don,
            history_context,
        };

        let mut iter_count = 0usize;
        let mut current_items = Vec::with_capacity(max_types);
        search_combos(
            &ctx,
            0,
            0,
            &mut current_items,
            0,
            0,
            0,
            &mut iter_count,
            &mut candidates,
        );
    }

    candidates
}

fn filter_optimal_candidates(
    candidates: Vec<LiteCandidate>,
    target_vnd: i64,
    usable: &[&Material],
) -> Vec<LiteCandidate> {
    if candidates.is_empty() {
        return candidates;
    }
    let mut filtered = candidates;

    if target_vnd < 130_000 {
        let one_or_two: Vec<LiteCandidate> = filtered
            .iter()
            .filter(|c| c.type_count <= 2)
            .cloned()
            .collect();
        if one_or_two.len() >= 6 {
            filtered = one_or_two;
        }
    }

    if target_vnd >= 100_000 {
        let clean: Vec<LiteCandidate> = filtered
            .iter()
            .filter(|c| {
                !(c.items.len() >= 2
                    && c.items.iter().any(|it| {
                        let bp = usable[it.mat_idx]
                            .effective_primary_vnd()
                            .max(it.unit_price_vnd);
                        bp <= 15_000 && ((it.subtotal_vnd as f64) / (target_vnd as f64)) < 0.20
                    }))
            })
            .cloned()
            .collect();
        if !clean.is_empty() {
            filtered = clean;
        }
    }

    let within_5pct: Vec<LiteCandidate> = filtered
        .iter()
        .filter(|c| {
            !c.items.iter().any(|it| {
                if !it.is_adjusted || it.delta_vnd >= 0 {
                    return false;
                }
                let bp = usable[it.mat_idx]
                    .effective_primary_vnd()
                    .max(it.unit_price_vnd - it.delta_vnd);
                bp > 0 && ((it.delta_vnd.abs() as f64) / (bp as f64)) > 0.05
            })
        })
        .cloned()
        .collect();
    if !within_5pct.is_empty() {
        filtered = within_5pct;
    }

    let no_dup: Vec<LiteCandidate> = filtered
        .iter()
        .filter(|c| get_duplicate_price_penalty_lite(&c.items, usable) == 0)
        .cloned()
        .collect();
    if !no_dup.is_empty() {
        filtered = no_dup;
    }

    filtered
}

pub fn get_combo_signature(items: &[InvoiceItem]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut parts: Vec<String> = items
        .iter()
        .map(|it| format!("{}:{}:{}", it.mat.id, it.qty, it.unit_price_vnd))
        .collect();
    parts.sort();
    parts.join("|")
}

fn get_combo_signature_lite(items: &[LiteItem], usable: &[&Material]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut parts: Vec<String> = items
        .iter()
        .map(|it| format!("{}:{}:{}", usable[it.mat_idx].id, it.qty, it.unit_price_vnd))
        .collect();
    parts.sort();
    parts.join("|")
}

fn weighted_random_pick(
    sorted_candidates: &[LiteCandidate],
    max_band_size: usize,
    max_drop: i64,
) -> Option<&LiteCandidate> {
    if sorted_candidates.is_empty() {
        return None;
    }
    let top_score = sorted_candidates[0].final_score;
    let band: Vec<&LiteCandidate> = sorted_candidates
        .iter()
        .filter(|c| c.final_score >= top_score - max_drop)
        .take(max_band_size)
        .collect();

    if band.len() <= 1 {
        return band.into_iter().next().or_else(|| sorted_candidates.first());
    }

    let min_score = band.last().map(|c| c.final_score).unwrap_or(0);
    let weights: Vec<f64> = band
        .iter()
        .map(|c| ((c.final_score - min_score + 5000).max(1) as f64).powf(1.35))
        .collect();
    let total_weight: f64 = weights.iter().sum();

    let mut rng = rand::thread_rng();
    let mut r = rng.gen::<f64>() * total_weight;
    for (i, &w) in weights.iter().enumerate() {
        r -= w;
        if r <= 0.0 {
            return Some(band[i]);
        }
    }
    Some(band[0])
}

fn build_invoice_result(
    best: Option<&LiteCandidate>,
    usable: &[&Material],
    target: f64,
    target_vnd: i64,
    stock_warn_threshold: i64,
) -> InvoiceResult {
    let Some(best) = best else {
        return InvoiceResult {
            success: false,
            partial: false,
            items: Vec::new(),
            total: 0.0,
            diff: target,
            message: "Không tìm thấy phương án ghép phù hợp".to_string(),
            warnings: Vec::new(),
            replacements: Vec::new(),
            exhausted_all_rerolls: false,
            is_gop_don: false,
            sub_targets: Vec::new(),
            line_results: Vec::new(),
        };
    };

    let items: Vec<InvoiceItem> = best
        .items
        .iter()
        .map(|it| InvoiceItem {
            mat: usable[it.mat_idx].clone(),
            qty: it.qty,
            unit_price_vnd: it.unit_price_vnd,
            unit_price_k: round_k(it.unit_price_vnd),
            subtotal_vnd: it.subtotal_vnd,
            subtotal_k: round_k(it.subtotal_vnd),
            delta_vnd: it.delta_vnd,
            is_adjusted: it.is_adjusted,
            price_source: it.price_source.to_string(),
        })
        .collect();

    let diff_vnd = (best.total_vnd - target_vnd).abs();
    let diff_k = round_k(diff_vnd);
    let success = diff_vnd == 0;

    let msg = match best.status {
        "exact_base_single" => {
            let it = &items[0];
            let src = if it.price_source == "H" {
                "Giá bán 2"
            } else {
                "Giá bán 1"
            };
            let bulk_tag = if best.is_bulk_single {
                format!(" · Xuất SL lớn ({} {})", it.qty, it.mat.unit)
            } else {
                String::new()
            };
            format!(
                "✓ Đúng Đơn giá ({src}: {}đ{bulk_tag})",
                format_vnd_number(it.unit_price_vnd)
            )
        }
        "exact_base_combo" => {
            let desc: Vec<String> = items
                .iter()
                .map(|i| format!("{}: {}đ", i.mat.name, format_vnd_number(i.unit_price_vnd)))
                .collect();
            format!("✓ Ghép chính xác ({})", desc.join(" + "))
        }
        "adjusted_in_range_single" => {
            let it = &items[0];
            let base_p = if it.price_source == "H" {
                it.mat.price_vnd2
            } else {
                it.mat.price_vnd
            };
            let bulk_tag = if best.is_bulk_single {
                format!(" · SL lớn ×{}", it.qty)
            } else {
                String::new()
            };
            format!(
                "✓ Khớp 100% số đẹp (Đơn giá tăng +{}đ: {}đ ➔ {}đ{bulk_tag})",
                format_vnd_number(it.delta_vnd),
                format_vnd_number(base_p),
                format_vnd_number(it.unit_price_vnd)
            )
        }
        "adjusted_down_single" => {
            let it = &items[0];
            let base_p = if it.price_source == "H" {
                it.mat.price_vnd2
            } else {
                it.mat.price_vnd
            };
            let bulk_tag = if best.is_bulk_single {
                format!(" · SL lớn ×{}", it.qty)
            } else {
                String::new()
            };
            format!(
                "✓ Khớp 100% số đẹp (Đơn giá giảm -{}đ: {}đ ➔ {}đ{bulk_tag})",
                format_vnd_number(it.delta_vnd.abs()),
                format_vnd_number(base_p),
                format_vnd_number(it.unit_price_vnd)
            )
        }
        "adjusted_in_range_combo" => {
            if let Some(adj) = items.iter().find(|i| i.is_adjusted) {
                format!(
                    "✓ Ghép kết hợp ({} tăng +{}đ)",
                    adj.mat.name,
                    format_vnd_number(adj.delta_vnd)
                )
            } else {
                format!("✓ Ghép kết hợp ({} vật tư)", best.type_count)
            }
        }
        "adjusted_down_combo" => {
            if let Some(adj) = items.iter().find(|i| i.is_adjusted) {
                format!(
                    "✓ Ghép kết hợp ({} giảm -{}đ)",
                    adj.mat.name,
                    format_vnd_number(adj.delta_vnd.abs())
                )
            } else {
                format!("✓ Ghép kết hợp ({} vật tư)", best.type_count)
            }
        }
        _ => {
            if success {
                "✓ Khớp chính xác".to_string()
            } else {
                format!("≈ Chênh lệch {diff_k}k")
            }
        }
    };

    let warnings: Vec<StockWarning> = items
        .iter()
        .filter(|it| it.mat.stock < stock_warn_threshold)
        .map(|it| StockWarning {
            level: if it.mat.stock < 20 {
                "critical".to_string()
            } else {
                "low".to_string()
            },
            mat: it.mat.clone(),
        })
        .collect();

    let used_ids: HashSet<&str> = items.iter().map(|it| it.mat.id.as_str()).collect();
    let mut replacements: Vec<ReplacementSuggestion> = Vec::new();
    for w in &warnings {
        let orig_price = w.mat.effective_primary_vnd();
        if orig_price <= 0 {
            continue;
        }
        let max_price_delta = ((orig_price as f64) * 0.35).round() as i64;
        let best_rep = usable
            .iter()
            .filter(|m| {
                m.id != w.mat.id
                    && !used_ids.contains(m.id.as_str())
                    && m.stock >= stock_warn_threshold.max(20)
                    && m.effective_primary_vnd() > 0
                    && (m.effective_primary_vnd() - orig_price).abs() <= max_price_delta.max(10_000)
            })
            .min_by_key(|m| ((m.effective_primary_vnd() - orig_price).abs(), -m.stock));
        if let Some(rep) = best_rep {
            replacements.push(ReplacementSuggestion {
                original_id: w.mat.id.clone(),
                original_name: w.mat.name.clone(),
                replacement: (*rep).clone(),
            });
        }
    }

    InvoiceResult {
        success,
        partial: !success && diff_k <= 10.0,
        items,
        total: best.total_k,
        diff: diff_k,
        message: msg,
        warnings,
        replacements,
        exhausted_all_rerolls: false,
        is_gop_don: false,
        sub_targets: Vec::new(),
        line_results: Vec::new(),
    }
}

pub fn compose_invoice(
    target: f64,
    all_materials: &[Material],
    settings: &InvoiceSettings,
    history_context: Option<&HistoryContext>,
) -> InvoiceResult {
    let target_vnd = (target * 1000.0).round() as i64;
    let usable: Vec<&Material> = all_materials
        .iter()
        .filter(|m| (m.price_vnd > 0 || m.price_vnd2 > 0) && m.stock > 0)
        .collect();

    if usable.is_empty() {
        return InvoiceResult {
            success: false,
            partial: false,
            items: Vec::new(),
            total: 0.0,
            diff: target,
            message: "Không có vật tư nào có Đơn giá bán (Cột H hoặc I) > 0 và còn tồn kho"
                .to_string(),
            warnings: Vec::new(),
            replacements: Vec::new(),
            exhausted_all_rerolls: false,
            is_gop_don: false,
            sub_targets: Vec::new(),
            line_results: Vec::new(),
        };
    }

    let candidates = generate_candidates(target_vnd, target, &usable, settings, history_context);
    if candidates.is_empty() {
        return build_invoice_result(
            None,
            &usable,
            target,
            target_vnd,
            settings.stock_warn_threshold,
        );
    }

    let mut filtered = filter_optimal_candidates(candidates, target_vnd, &usable);
    let base_cooldown = settings.invoice_cooldown.max(1);
    let current_index = history_context.map(|h| h.current_index).unwrap_or(0);

    let known_pattern_map: HashMap<&str, i64> = history_context
        .and_then(|h| h.patterns_by_target.get(&target_vnd.to_string()))
        .map(|list| list.iter().map(|p| (p.sig.as_str(), p.count)).collect())
        .unwrap_or_default();

    for candidate in &mut filtered {
        let mut min_distance: i64 = 999;
        let mut max_eff_cooldown = base_cooldown;
        let mut has_cooldown_violation = false;
        let mut usage_penalty = 0;
        let mut fresh_bonus = 0;

        for item in &candidate.items {
            let mat_id = &usable[item.mat_idx].id;
            let eff_cooldown = history_context
                .map(|h| get_effective_cooldown_for_material(mat_id, base_cooldown, &h.last_qty_used))
                .unwrap_or(base_cooldown);
            if eff_cooldown > max_eff_cooldown {
                max_eff_cooldown = eff_cooldown;
            }

            if let Some(last_idx) = history_context.and_then(|h| h.last_used.get(mat_id).copied()) {
                let dist = current_index as i64 - last_idx as i64;
                if dist <= eff_cooldown {
                    has_cooldown_violation = true;
                }
                if dist < min_distance {
                    min_distance = dist;
                }
            }

            let used_times = history_context
                .and_then(|h| h.usage_counts.get(mat_id).copied())
                .unwrap_or(0);
            let used_qty_total = history_context
                .and_then(|h| h.qty_used_counts.get(mat_id).copied())
                .unwrap_or(0);
            let daily_used = history_context
                .and_then(|h| h.daily_used_counts.get(mat_id).copied())
                .unwrap_or(0);
            let reroll_away = history_context
                .and_then(|h| h.reroll_away_counts.get(mat_id).copied())
                .unwrap_or(0);

            if used_times == 0 && daily_used == 0 {
                fresh_bonus += 18_000;
            } else {
                usage_penalty += (used_times * 32_000)
                    + ((used_times - 1).max(0) * 20_000)
                    + (used_qty_total * 1_500);
                if daily_used > 0 {
                    usage_penalty += 25_000.min(daily_used * 1_500);
                }
            }
            if reroll_away > 0 {
                usage_penalty += 24_000.min(reroll_away * 6_000);
            }
        }

        let normalized_fresh =
            ((fresh_bonus as f64) / (candidate.items.len() as f64)).round() as i64;
        candidate.has_cooldown_violation = has_cooldown_violation;
        let cooldown_penalty = if has_cooldown_violation {
            (max_eff_cooldown - min_distance + 1) * 45_000
        } else {
            0
        };

        let sig = get_combo_signature_lite(&candidate.items, &usable);
        let seen_count = known_pattern_map.get(sig.as_str()).copied().unwrap_or(0);
        let novelty_score = if seen_count == 0 {
            12_000
        } else {
            -(45_000.min(seen_count * 15_000))
        };

        candidate.final_score =
            candidate.score + normalized_fresh + novelty_score - cooldown_penalty - usage_penalty;
    }

    let mut tier1: Vec<LiteCandidate> = filtered
        .iter()
        .filter(|c| !c.has_cooldown_violation)
        .cloned()
        .collect();

    if !tier1.is_empty() {
        tier1.sort_by(|a, b| b.final_score.cmp(&a.final_score));
        let best = weighted_random_pick(&tier1, 16, 28_000);
        build_invoice_result(
            best,
            &usable,
            target,
            target_vnd,
            settings.stock_warn_threshold,
        )
    } else {
        filtered.sort_by(|a, b| b.final_score.cmp(&a.final_score));
        let best = weighted_random_pick(&filtered, 8, 18_000);
        build_invoice_result(
            best,
            &usable,
            target,
            target_vnd,
            settings.stock_warn_threshold,
        )
    }
}

pub fn reroll_invoice(
    target: f64,
    all_materials: &[Material],
    settings: &InvoiceSettings,
    exclude_mat_ids: &[String],
    exclude_signatures: &[String],
    history_context: Option<&HistoryContext>,
    memory_patterns: &[PatternEntry],
) -> InvoiceResult {
    let target_vnd = (target * 1000.0).round() as i64;
    let usable: Vec<&Material> = all_materials
        .iter()
        .filter(|m| (m.price_vnd > 0 || m.price_vnd2 > 0) && m.stock > 0)
        .collect();

    if usable.is_empty() {
        return compose_invoice(target, all_materials, settings, history_context);
    }

    let raw = generate_candidates(target_vnd, target, &usable, settings, history_context);
    if raw.is_empty() {
        return compose_invoice(target, all_materials, settings, history_context);
    }
    let candidates = filter_optimal_candidates(raw, target_vnd, &usable);

    let exclude_sig_set: HashSet<&str> = exclude_signatures.iter().map(|s| s.as_str()).collect();
    let exclude_mat_set: HashSet<&str> = exclude_mat_ids.iter().map(|s| s.as_str()).collect();
    let known_map: HashMap<&str, i64> = memory_patterns
        .iter()
        .map(|p| (p.sig.as_str(), p.count))
        .collect();

    let exact_pool: Vec<LiteCandidate> = candidates
        .iter()
        .filter(|c| c.total_vnd == target_vnd)
        .cloned()
        .collect();
    let base_pool = if exact_pool.is_empty() {
        candidates
    } else {
        exact_pool
    };

    let unseen: Vec<LiteCandidate> = base_pool
        .iter()
        .filter(|c| !exclude_sig_set.contains(get_combo_signature_lite(&c.items, &usable).as_str()))
        .cloned()
        .collect();

    let mut exhausted = false;
    let mut working_pool = if !unseen.is_empty() {
        unseen
    } else {
        exhausted = true;
        let diff_mat: Vec<LiteCandidate> = base_pool
            .iter()
            .filter(|c| {
                !c.items
                    .iter()
                    .any(|it| exclude_mat_set.contains(usable[it.mat_idx].id.as_str()))
            })
            .cloned()
            .collect();
        if diff_mat.is_empty() {
            base_pool
        } else {
            diff_mat
        }
    };

    let base_cooldown = settings.invoice_cooldown.max(1);
    let current_idx = history_context.map(|h| h.current_index).unwrap_or(0);

    for candidate in &mut working_pool {
        let sig = get_combo_signature_lite(&candidate.items, &usable);
        let mut neighbor_penalty = 0;
        let mut overlap_penalty = 0;
        let mut fresh_bonus = 0;

        for item in &candidate.items {
            let mat_id = &usable[item.mat_idx].id;
            if exclude_mat_set.contains(mat_id.as_str()) {
                overlap_penalty += 30_000;
            }
            if let Some(last_idx) = history_context.and_then(|h| h.last_used.get(mat_id).copied()) {
                let dist = (current_idx as i64 - last_idx as i64).abs();
                if dist <= base_cooldown {
                    neighbor_penalty += (base_cooldown - dist + 1) * 35_000;
                }
            }
            let used_times = history_context
                .and_then(|h| h.usage_counts.get(mat_id).copied())
                .unwrap_or(0);
            let daily_used = history_context
                .and_then(|h| h.daily_used_counts.get(mat_id).copied())
                .unwrap_or(0);
            let reroll_away = history_context
                .and_then(|h| h.reroll_away_counts.get(mat_id).copied())
                .unwrap_or(0);

            if used_times == 0 && daily_used == 0 {
                fresh_bonus += 16_000;
            } else {
                neighbor_penalty += (used_times * 20_000) + 20_000.min(daily_used * 1_200);
            }
            if reroll_away > 0 {
                neighbor_penalty += 20_000.min(reroll_away * 5_000);
            }
        }

        let seen_in_db = known_map.get(sig.as_str()).copied().unwrap_or(0);
        let novelty_bonus = if seen_in_db == 0 {
            22_000
        } else {
            -(35_000.min(seen_in_db * 12_000))
        };

        candidate.final_score = candidate.score
            + ((fresh_bonus as f64) / (candidate.items.len() as f64)).round() as i64
            + novelty_bonus
            - neighbor_penalty
            - overlap_penalty;
    }

    working_pool.sort_by(|a, b| b.final_score.cmp(&a.final_score));
    let chosen = weighted_random_pick(&working_pool, 20, 45_000);
    let mut res = build_invoice_result(
        chosen,
        &usable,
        target,
        target_vnd,
        settings.stock_warn_threshold,
    );
    res.exhausted_all_rerolls = exhausted;
    res
}

pub fn compose_batch(
    targets: &[f64],
    initial_materials: &[Material],
    settings: &InvoiceSettings,
    daily_used_counts: HashMap<String, i64>,
    reroll_away_counts: HashMap<String, i64>,
    patterns_by_target: HashMap<String, Vec<PatternEntry>>,
    is_gop_don: bool,
) -> BatchComposeResponse {
    let mut working_materials = initial_materials.to_vec();
    let mut raw_results = Vec::with_capacity(targets.len());

    let cooldown_window = settings.invoice_cooldown;
    let mut history = HistoryContext {
        last_used: HashMap::new(),
        usage_counts: HashMap::new(),
        qty_used_counts: HashMap::new(),
        last_qty_used: HashMap::new(),
        daily_used_counts,
        reroll_away_counts,
        patterns_by_target,
        current_index: 0,
        cooldown: cooldown_window,
        bulk_single_count: 0,
        last_was_bulk_single: false,
        multi_combo_count: 0,
        single_item_streak: 0,
        is_gop_don,
    };

    for (i, &target) in targets.iter().enumerate() {
        history.current_index = i;
        let result = compose_invoice(target, &working_materials, settings, Some(&history));

        if result.items.len() == 1 {
            history.single_item_streak += 1;
            if result.items[0].qty >= 4 {
                history.bulk_single_count += 1;
                history.last_was_bulk_single = true;
            } else {
                history.last_was_bulk_single = false;
            }
        } else {
            history.single_item_streak = 0;
            history.last_was_bulk_single = false;
        }

        if result.items.len() >= 3 {
            history.multi_combo_count += 1;
        }

        for item in &result.items {
            let mat_id = &item.mat.id;
            history.last_used.insert(mat_id.clone(), i);
            *history.usage_counts.entry(mat_id.clone()).or_insert(0) += 1;
            *history.qty_used_counts.entry(mat_id.clone()).or_insert(0) += item.qty;
            history.last_qty_used.insert(mat_id.clone(), item.qty);

            if let Some(m) = working_materials.iter_mut().find(|m| &m.id == mat_id) {
                m.stock = (m.stock - item.qty).max(0);
            }
        }

        raw_results.push(result);
    }

    BatchComposeResponse {
        results: raw_results,
        updated_materials: working_materials,
    }
}

/// Gộp Đơn: mỗi hóa đơn gồm nhiều mệnh giá con (`groups[i]`), mỗi mệnh giá con ghép độc lập 1 vật tư chính.
pub fn compose_gop_don_batch(
    groups: &[Vec<f64>],
    initial_materials: &[Material],
    settings: &InvoiceSettings,
    daily_used_counts: HashMap<String, i64>,
    reroll_away_counts: HashMap<String, i64>,
    patterns_by_target: HashMap<String, Vec<PatternEntry>>,
) -> BatchComposeResponse {
    let mut working_materials = initial_materials.to_vec();
    let mut raw_results = Vec::with_capacity(groups.len());

    let mut history = HistoryContext {
        last_used: HashMap::new(),
        usage_counts: HashMap::new(),
        qty_used_counts: HashMap::new(),
        last_qty_used: HashMap::new(),
        daily_used_counts,
        reroll_away_counts,
        patterns_by_target,
        current_index: 0,
        cooldown: settings.invoice_cooldown,
        bulk_single_count: 0,
        last_was_bulk_single: false,
        multi_combo_count: 0,
        single_item_streak: 0,
        is_gop_don: true,
    };

    for sub_targets in groups {
        let mut line_results = Vec::with_capacity(sub_targets.len());
        let mut all_items = Vec::new();
        let mut all_warnings = Vec::new();
        let mut all_replacements = Vec::new();

        for &sub_target in sub_targets {
            let res = compose_invoice(sub_target, &working_materials, settings, Some(&history));
            if res.items.len() == 1 && res.items[0].qty >= 4 {
                history.bulk_single_count += 1;
                history.last_was_bulk_single = true;
            } else {
                history.last_was_bulk_single = false;
            }
            for item in &res.items {
                let mat_id = &item.mat.id;
                history.last_used.insert(mat_id.clone(), history.current_index);
                *history.usage_counts.entry(mat_id.clone()).or_insert(0) += 1;
                *history.qty_used_counts.entry(mat_id.clone()).or_insert(0) += item.qty;
                history.last_qty_used.insert(mat_id.clone(), item.qty);
                history.current_index += 1;

                if let Some(m) = working_materials.iter_mut().find(|m| &m.id == mat_id) {
                    m.stock = (m.stock - item.qty).max(0);
                }
            }
            all_items.extend(res.items.clone());
            all_warnings.extend(res.warnings.clone());
            all_replacements.extend(res.replacements.clone());
            line_results.push(GopDonLineResult {
                sub_target,
                result: res,
            });
        }

        let total_k: f64 = line_results.iter().map(|lr| lr.result.total).sum();
        let target_total_k: f64 = sub_targets.iter().sum();
        let diff_k = ((total_k - target_total_k).abs() * 100.0).round() / 100.0;
        let success = !line_results.is_empty() && line_results.iter().all(|lr| lr.result.success);
        let msg = if success {
            format!("✓ Gộp đơn khớp chính xác — {} dòng vật tư", line_results.len())
        } else {
            format!("≈ Gộp đơn gần khớp (chênh {diff_k:.1}k)")
        };

        raw_results.push(InvoiceResult {
            success,
            partial: !success && diff_k <= 10.0,
            items: all_items,
            total: (total_k * 100.0).round() / 100.0,
            diff: diff_k,
            message: msg,
            warnings: all_warnings,
            replacements: all_replacements,
            exhausted_all_rerolls: false,
            is_gop_don: true,
            sub_targets: sub_targets.clone(),
            line_results,
        });
    }

    BatchComposeResponse {
        results: raw_results,
        updated_materials: working_materials,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample_data::load_sample_materials;

    fn sample_test_materials() -> Vec<Material> {
        let make = |id: &str, name: &str, p1: i64, p2: i64, stock: i64| Material {
            id: id.to_string(),
            code: id.to_string(),
            name: name.to_string(),
            price_vnd: p1,
            price: p1 as f64 / 1000.0,
            price_vnd2: p2,
            price2: p2 as f64 / 1000.0,
            stock,
            category: Material::infer_category((p1.max(p2) as f64) / 1000.0),
            unit: "cái".to_string(),
            created_at: 0,
        };
        vec![
            make("1", "Vật tư A", 10_000, 0, 500),
            make("2", "Vật tư B", 0, 20_000, 300),
            make("3", "Vật tư C", 30_000, 25_000, 200),
            make("4", "Vật tư D - no price", 0, 0, 500),
            make("5", "Vật tư E", 50_000, 0, 50),
            make("6", "Vật tư F", 70_000, 0, 80),
            make("7", "Vật tư G", 100_000, 0, 250),
            make("8", "Vật tư H", 150_000, 0, 150),
            make("9", "Vật tư I", 200_000, 0, 100),
        ]
    }

    #[test]
    fn test_excludes_zero_price_and_uses_col_h() {
        let mats = sample_test_materials();
        let settings = InvoiceSettings::default();
        let res_no_price = compose_invoice(50.0, &[mats[3].clone()], &settings, None);
        assert!(!res_no_price.success);
        assert!(res_no_price.items.is_empty());

        let res_col_h = compose_invoice(40.0, &[mats[1].clone()], &settings, None);
        assert!(res_col_h.success);
        assert_eq!(res_col_h.items[0].qty, 2);
        assert_eq!(res_col_h.items[0].unit_price_vnd, 20_000);
    }

    #[test]
    fn test_batch_and_sample_catalog() {
        let mats = load_sample_materials();
        assert!(mats.len() > 100, "Expected >100 sample materials");
        let settings = InvoiceSettings::default();
        let targets = vec![50.0, 100.0, 150.0, 200.0, 300.0, 500.0, 70.0, 130.0];
        let batch = compose_batch(
            &targets,
            &mats,
            &settings,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            false,
        );
        assert_eq!(batch.results.len(), targets.len());
        for res in &batch.results {
            assert!(res.success, "Failed target: {:?}", res.message);
        }
    }

    #[test]
    fn test_batch_85_targets_fast() {
        let mats = load_sample_materials();
        let settings = InvoiceSettings::default();
        let targets = vec![
            140.0, 48.0, 15.0, 303.0, 45.0, 200.0, 15.0, 180.0, 10.0, 25.0, 18.0, 10.0, 62.0,
            134.0, 225.0, 145.0, 40.0, 58.0, 67.0, 6.0, 13.0, 14.0, 150.0, 33.0, 95.0, 33.0, 35.0,
            376.0, 50.0, 90.0, 20.0, 130.0, 104.0, 42.0, 60.0, 455.0, 45.0, 75.0, 1080.0, 243.0,
            122.0, 206.0, 23.0, 57.0, 12.0, 135.0, 17.0, 225.0, 8.0, 90.0, 25.0, 28.0, 65.0, 16.0,
            73.0, 80.0, 146.0, 8.0, 220.0, 105.0, 190.0, 70.0, 125.0, 97.0, 65.0, 78.0, 107.0,
            22.0, 30.0, 230.0, 70.0, 266.0, 230.0, 20.0, 20.0, 1227.0, 57.0, 45.0, 50.0, 213.0,
            115.0, 245.0, 160.0, 145.0, 40.0,
        ];
        let t0 = std::time::Instant::now();
        let batch = compose_batch(
            &targets,
            &mats,
            &settings,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            false,
        );
        let elapsed = t0.elapsed();
        assert_eq!(batch.results.len(), 85);
        assert!(
            elapsed.as_secs_f64() < 3.0,
            "85-target batch took too long: {:?}",
            elapsed
        );
    }

    #[test]
    fn test_gop_don_batch_and_replacements() {
        let mats = load_sample_materials();
        let settings = InvoiceSettings::default();
        let groups = vec![vec![122.0, 62.0, 20.0], vec![80.0, 40.0]];
        let batch = compose_gop_don_batch(
            &groups,
            &mats,
            &settings,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );
        assert_eq!(batch.results.len(), 2);
        assert!(batch.results[0].is_gop_don);
        assert_eq!(batch.results[0].line_results.len(), 3);
        assert_eq!(batch.results[1].line_results.len(), 2);
        assert!(batch.results[0].success);
        assert!(batch.results[1].success);
    }
}

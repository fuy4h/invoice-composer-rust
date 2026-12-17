mod api;
mod components;
mod state;

use std::collections::HashMap;

use invoice_core::{DailyLog, InvoiceResult, InvoiceSettings, Material, OcrResult};
use leptos::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{ClipboardEvent, File, KeyboardEvent};

use components::inventory_page::InventoryPage;
use components::invoice_panel::InvoicePanel;
use components::results_panel::ResultsPanel;
use components::sidebar::Sidebar;
use state::{
    default_seed_rows, load_draft_from_storage, recheck_row_warnings, save_draft_to_storage,
    today_ddmmyyyy, AppCtx, DraftState, Toast,
};

#[component]
fn App() -> impl IntoView {
    let (is_light, set_is_light) = create_signal(false);
    let (active_page, set_active_page) = create_signal("main".to_string());
    let (sidebar_tab, set_sidebar_tab) = create_signal("materials".to_string());

    let (materials, set_materials) = create_signal::<Vec<Material>>(Vec::new());
    let (inventory, set_inventory) = create_signal::<Vec<Material>>(Vec::new());
    let (daily_logs, set_daily_logs) = create_signal::<Vec<DailyLog>>(Vec::new());
    let (settings, set_settings) = create_signal(InvoiceSettings::default());
    let (results, set_results) = create_signal::<Vec<InvoiceResult>>(Vec::new());
    let (composed_targets, set_composed_targets) = create_signal::<Vec<f64>>(Vec::new());
    let (composed_times, set_composed_times) = create_signal::<Vec<String>>(Vec::new());

    // Khôi phục bản nháp từ localStorage (nếu có) để tránh mất danh sách khi F5
    let initial_draft = load_draft_from_storage();
    let (mut init_rows, init_gop, init_date, init_bh, init_xk) = match initial_draft {
        Some(d) if !d.rows.is_empty() => (
            d.rows,
            d.is_gop_don,
            if d.ngay_chung_tu.trim().is_empty() {
                today_ddmmyyyy()
            } else {
                d.ngay_chung_tu
            },
            if d.so_chung_tu.trim().is_empty() {
                "6001".to_string()
            } else {
                d.so_chung_tu
            },
            if d.so_phieu_xuat.trim().is_empty() {
                "6001".to_string()
            } else {
                d.so_phieu_xuat
            },
        ),
        _ => (
            default_seed_rows(),
            false,
            today_ddmmyyyy(),
            "6001".to_string(),
            "6001".to_string(),
        ),
    };
    let init_warnings = recheck_row_warnings(&mut init_rows);
    let init_max_id = init_rows.iter().map(|r| r.id).max().unwrap_or(10) + 10;

    let (ngay_chung_tu, set_ngay_chung_tu) = create_signal(init_date);
    let (so_chung_tu, set_so_chung_tu) = create_signal(init_bh);
    let (so_phieu_xuat, set_so_phieu_xuat) = create_signal(init_xk);

    let (invoice_rows, set_invoice_rows) = create_signal(init_rows);
    let (next_row_id, set_next_row_id) = create_signal(init_max_id);
    let (is_gop_don, set_is_gop_don) = create_signal(init_gop);
    let (is_composing, set_is_composing) = create_signal(false);

    let (is_ocr_loading, set_is_ocr_loading) = create_signal(false);
    let (ocr_info, set_ocr_info) = create_signal::<Option<OcrResult>>(None);
    let (ocr_warnings, set_ocr_warnings) = create_signal::<Vec<String>>(init_warnings);
    let (ocr_banner_open, set_ocr_banner_open) = create_signal(false);
    let (ocr_previews, set_ocr_previews) = create_signal::<Vec<(String, String)>>(Vec::new());
    let (seen_signatures, set_seen_signatures) =
        create_signal::<HashMap<String, Vec<String>>>(HashMap::new());

    let (toasts, set_toasts) = create_signal::<Vec<Toast>>(Vec::new());
    let (toast_seq, set_toast_seq) = create_signal(0u32);

    let ctx = AppCtx {
        active_page,
        set_active_page,
        sidebar_tab,
        set_sidebar_tab,
        materials,
        set_materials,
        inventory,
        set_inventory,
        daily_logs,
        set_daily_logs,
        settings,
        set_settings,
        results,
        set_results,
        composed_targets,
        set_composed_targets,
        composed_times,
        set_composed_times,
        ngay_chung_tu,
        set_ngay_chung_tu,
        so_chung_tu,
        set_so_chung_tu,
        so_phieu_xuat,
        set_so_phieu_xuat,
        invoice_rows,
        set_invoice_rows,
        next_row_id,
        set_next_row_id,
        is_gop_don,
        set_is_gop_don,
        is_composing,
        set_is_composing,
        is_ocr_loading,
        set_is_ocr_loading,
        ocr_info,
        set_ocr_info,
        ocr_warnings,
        set_ocr_warnings,
        ocr_banner_open,
        set_ocr_banner_open,
        ocr_previews,
        set_ocr_previews,
        seen_signatures,
        set_seen_signatures,
        toasts,
        set_toasts,
        toast_seq,
        set_toast_seq,
    };

    // Tải trạng thái ban đầu từ backend
    create_effect(move |_| {
        ctx.reload_state();
    });

    // Tự động lưu bản nháp vào localStorage mỗi khi danh sách hóa đơn hoặc chứng từ thay đổi
    create_effect(move |_| {
        let draft = DraftState {
            rows: ctx.invoice_rows.get(),
            is_gop_don: ctx.is_gop_don.get(),
            ngay_chung_tu: ctx.ngay_chung_tu.get(),
            so_chung_tu: ctx.so_chung_tu.get(),
            so_phieu_xuat: ctx.so_phieu_xuat.get(),
        };
        save_draft_to_storage(&draft);
    });

    // Phím tắt toàn cục (Ctrl+Enter, Ctrl+ArrowDown) & dán ảnh Ctrl+V
    create_effect(move |_| {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let key_cb = Closure::<dyn FnMut(KeyboardEvent)>::new(move |ev: KeyboardEvent| {
            if !(ev.ctrl_key() || ev.meta_key()) {
                return;
            }
            match ev.key().as_str() {
                "Enter" => {
                    if ctx.active_page.get_untracked() == "main" {
                        ev.prevent_default();
                        ctx.run_compose();
                    }
                }
                "ArrowDown" => {
                    if ctx.active_page.get_untracked() == "main" {
                        ev.prevent_default();
                        ctx.add_empty_row();
                    }
                }
                _ => {}
            }
        });
        let _ = doc.add_event_listener_with_callback("keydown", key_cb.as_ref().unchecked_ref());
        key_cb.forget();

        let paste_cb = Closure::<dyn FnMut(ClipboardEvent)>::new(move |ev: ClipboardEvent| {
            if ctx.active_page.get_untracked() != "main" {
                return;
            }
            let Some(data) = ev.clipboard_data() else {
                return;
            };
            let items = data.items();
            let mut image_files: Vec<File> = Vec::new();
            for i in 0..items.length() {
                if let Some(item) = items.get(i) {
                    if item.type_().starts_with("image/") {
                        if let Ok(Some(file)) = item.get_as_file() {
                            image_files.push(file);
                        }
                    }
                }
            }
            if !image_files.is_empty() {
                ev.prevent_default();
                ctx.process_ocr_files(image_files);
            }
        });
        let _ = doc.add_event_listener_with_callback("paste", paste_cb.as_ref().unchecked_ref());
        paste_cb.forget();
    });

    let toggle_theme = move |_| {
        let next = !is_light.get_untracked();
        set_is_light.set(next);
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if let Some(el) = doc.document_element() {
                if next {
                    let _ = el.set_attribute("data-theme", "light");
                } else {
                    let _ = el.remove_attribute("data-theme");
                }
            }
        }
    };

    let low_stock_count = create_memo(move |_| {
        let thr = ctx.settings.get().stock_warn_threshold;
        ctx.materials.get().iter().filter(|m| m.stock < thr).count()
    });

    view! {
        <div id="app">
            <div id="toast-container" aria-live="polite" aria-atomic="true">
                <For
                    each={move || ctx.toasts.get()}
                    key={|t| t.id}
                    children={move |t| {
                        let cls = format!("toast toast--{}", t.kind);
                        view! { <div class=cls>{t.msg}</div> }
                    }}
                />
            </div>

            <header class="app-header" role="banner">
                <div class="app-header__brand">
                    <div class="app-header__logo">"🧾"</div>
                    <div class="app-header__title-group">
                        <div class="app-header__title">"HoaDon Composer (Rust)"</div>
                        <div class="app-header__subtitle">"100% Rust · Axum + Leptos WASM + SQLite + ONNX OCR"</div>
                    </div>
                </div>

                <nav class="app-header__nav" style="display:flex;gap:8px;align-items:center">
                    <button
                        class={move || if ctx.active_page.get() == "main" { "btn btn--nav btn--sm is-nav-active" } else { "btn btn--nav btn--sm" }}
                        on:click={move |_| ctx.set_active_page.set("main".to_string())}
                    >"🧾 Hóa Đơn"</button>
                    <button
                        class={move || if ctx.active_page.get() == "inventory" { "btn btn--nav btn--sm is-nav-active" } else { "btn btn--nav btn--sm" }}
                        on:click={move |_| {
                            ctx.set_active_page.set("inventory".to_string());
                            ctx.reload_state();
                        }}
                    >"📦 Tồn Kho"</button>
                </nav>

                <div class="app-header__stats">
                    <div class="stat-chip">
                        <div class="stat-chip__dot stat-chip__dot--green"></div>
                        <span>{move || format!("{} vật tư", ctx.materials.get().len())}</span>
                    </div>
                    <div class="stat-chip">
                        <div class="stat-chip__dot stat-chip__dot--yellow"></div>
                        <span>{move || format!("{} cảnh báo", low_stock_count.get())}</span>
                    </div>
                    <div class="stat-chip">
                        <div class="stat-chip__dot stat-chip__dot--blue"></div>
                        <span>{move || {
                            let r = ctx.results.get();
                            if r.is_empty() { "Chưa chạy".to_string() } else { format!("{} hóa đơn", r.len()) }
                        }}</span>
                    </div>
                </div>

                <div class="app-header__actions">
                    <button class="btn btn--theme btn--sm" id="btn-toggle-theme" on:click={toggle_theme}>
                        {move || if is_light.get() { "🌙 Tối" } else { "☀️ Sáng" }}
                    </button>
                    <button class="btn btn--danger btn--sm" on:click={move |_| ctx.set_results.set(Vec::new())}>
                        "🗑️ Xóa KQ"
                    </button>
                </div>
            </header>

            <Show when={move || ctx.active_page.get() == "main"} fallback=|| ()>
                <div class="app-body">
                    <Sidebar ctx=ctx />
                    <main class="app-main" style="padding:var(--space-4);overflow-y:auto;flex:1">
                        <InvoicePanel ctx=ctx />
                        <ResultsPanel ctx=ctx />
                    </main>
                </div>
            </Show>

            <Show when={move || ctx.active_page.get() == "inventory"} fallback=|| ()>
                <InventoryPage ctx=ctx />
            </Show>
        </div>
    }
}

fn main() {
    mount_to_body(|| view! { <App /> });
}

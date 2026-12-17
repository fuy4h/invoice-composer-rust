use anyhow::Result;
use invoice_core::{
    load_sample_materials, AppStateSnapshot, CompositionMemory, DailyLog, InvoiceResult,
    InvoiceSettings, LegacyBackupPayload, Material,
};
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Storage {
    conn: Arc<Mutex<Connection>>,
}

impl Storage {
    pub fn open<P: AsRef<Path>>(db_path: P) -> Result<Self> {
        if let Some(parent) = db_path.as_ref().parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            CREATE TABLE IF NOT EXISTS materials (
                id TEXT PRIMARY KEY,
                code TEXT NOT NULL,
                name TEXT NOT NULL,
                price_vnd INTEGER NOT NULL,
                price REAL NOT NULL,
                price_vnd2 INTEGER NOT NULL,
                price2 REAL NOT NULL,
                stock INTEGER NOT NULL,
                category TEXT NOT NULL,
                unit TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS inventory (
                id TEXT PRIMARY KEY,
                code TEXT NOT NULL,
                name TEXT NOT NULL,
                price_vnd INTEGER NOT NULL,
                price REAL NOT NULL,
                price_vnd2 INTEGER NOT NULL,
                price2 REAL NOT NULL,
                stock INTEGER NOT NULL,
                category TEXT NOT NULL,
                unit TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS daily_logs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                date TEXT NOT NULL,
                results_json TEXT NOT NULL,
                used_qtys_json TEXT NOT NULL,
                timestamp INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS kv_store (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );
            ",
        )?;

        let storage = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        storage.seed_if_empty()?;
        Ok(storage)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::open(":memory:")
    }

    fn seed_if_empty(&self) -> Result<()> {
        let count: i64 = {
            let conn = self.conn.lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM materials", [], |r| r.get(0))?
        };
        if count == 0 {
            let samples = load_sample_materials();
            self.replace_materials(&samples)?;
            self.replace_inventory(&samples)?;
        }
        Ok(())
    }

    fn query_material_table(conn: &Connection, table: &str) -> Result<Vec<Material>> {
        let sql = format!(
            "SELECT id, code, name, price_vnd, price, price_vnd2, price2, stock, category, unit, created_at FROM {table} ORDER BY created_at ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| {
            Ok(Material {
                id: r.get(0)?,
                code: r.get(1)?,
                name: r.get(2)?,
                price_vnd: r.get(3)?,
                price: r.get(4)?,
                price_vnd2: r.get(5)?,
                price2: r.get(6)?,
                stock: r.get(7)?,
                category: r.get(8)?,
                unit: r.get(9)?,
                created_at: r.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    fn replace_material_table(conn: &mut Connection, table: &str, items: &[Material]) -> Result<()> {
        let tx = conn.transaction()?;
        tx.execute(&format!("DELETE FROM {table}"), [])?;
        {
            let sql = format!(
                "INSERT INTO {table} (id, code, name, price_vnd, price, price_vnd2, price2, stock, category, unit, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
            );
            let mut stmt = tx.prepare(&sql)?;
            for m in items {
                stmt.execute(params![
                    m.id,
                    m.code,
                    m.name,
                    m.price_vnd,
                    m.price,
                    m.price_vnd2,
                    m.price2,
                    m.stock,
                    m.category,
                    m.unit,
                    m.created_at,
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_materials(&self) -> Result<Vec<Material>> {
        let conn = self.conn.lock().unwrap();
        Self::query_material_table(&conn, "materials")
    }

    pub fn replace_materials(&self, items: &[Material]) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        Self::replace_material_table(&mut conn, "materials", items)
    }

    pub fn upsert_material(&self, m: &Material) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO materials (id, code, name, price_vnd, price, price_vnd2, price2, stock, category, unit, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                m.id, m.code, m.name, m.price_vnd, m.price, m.price_vnd2, m.price2, m.stock,
                m.category, m.unit, m.created_at
            ],
        )?;
        Ok(())
    }

    pub fn delete_material(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM materials WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn update_material(&self, m: &Material) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let updated = conn.execute(
            "UPDATE materials SET code = ?1, name = ?2, price_vnd = ?3, price = ?4, price_vnd2 = ?5, price2 = ?6, stock = ?7, category = ?8, unit = ?9 WHERE id = ?10",
            params![
                m.code, m.name, m.price_vnd, m.price, m.price_vnd2, m.price2, m.stock, m.category, m.unit, m.id
            ],
        )?;
        let inv_updated = conn.execute(
            "UPDATE inventory SET code = ?1, name = ?2, price_vnd = ?3, price = ?4, price_vnd2 = ?5, price2 = ?6, stock = ?7, category = ?8, unit = ?9 WHERE id = ?10",
            params![
                m.code, m.name, m.price_vnd, m.price, m.price_vnd2, m.price2, m.stock, m.category, m.unit, m.id
            ],
        )?;
        Ok(updated > 0 || inv_updated > 0)
    }

    pub fn clear_materials(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM materials", [])?;
        Ok(())
    }

    pub fn get_inventory(&self) -> Result<Vec<Material>> {
        let conn = self.conn.lock().unwrap();
        Self::query_material_table(&conn, "inventory")
    }

    pub fn replace_inventory(&self, items: &[Material]) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        Self::replace_material_table(&mut conn, "inventory", items)
    }

    pub fn upsert_inventory_item(&self, m: &Material) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO inventory (id, code, name, price_vnd, price, price_vnd2, price2, stock, category, unit, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                m.id, m.code, m.name, m.price_vnd, m.price, m.price_vnd2, m.price2, m.stock,
                m.category, m.unit, m.created_at
            ],
        )?;
        Ok(())
    }

    pub fn update_inventory_stock(&self, id: &str, stock: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let clamped = stock.max(0);
        let updated = conn.execute(
            "UPDATE inventory SET stock = ?1 WHERE id = ?2",
            params![clamped, id],
        )?;
        conn.execute(
            "UPDATE materials SET stock = ?1 WHERE id = ?2",
            params![clamped, id],
        )?;
        Ok(updated > 0)
    }

    pub fn delete_inventory_item(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM inventory WHERE id = ?1", params![id])?;
        conn.execute("DELETE FROM materials WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear_inventory(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM inventory", [])?;
        Ok(())
    }

    pub fn clear_daily_logs(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM daily_logs", [])?;
        Ok(())
    }

    pub fn get_daily_logs(&self) -> Result<Vec<DailyLog>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, date, results_json, used_qtys_json, timestamp FROM daily_logs ORDER BY timestamp DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: i64 = r.get(0)?;
            let date: String = r.get(1)?;
            let results_json: String = r.get(2)?;
            let used_qtys_json: String = r.get(3)?;
            let timestamp: i64 = r.get(4)?;
            Ok((id, date, results_json, used_qtys_json, timestamp))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, date, results_json, used_qtys_json, timestamp) = row?;
            let results: Vec<InvoiceResult> = serde_json::from_str(&results_json).unwrap_or_default();
            let used_qtys: HashMap<String, i64> =
                serde_json::from_str(&used_qtys_json).unwrap_or_default();
            out.push(DailyLog {
                id: Some(id),
                date,
                results,
                used_qtys,
                timestamp,
            });
        }
        Ok(out)
    }

    pub fn append_daily_log(&self, log: &DailyLog) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let results_json = serde_json::to_string(&log.results)?;
        let used_qtys_json = serde_json::to_string(&log.used_qtys)?;
        conn.execute(
            "INSERT INTO daily_logs (date, results_json, used_qtys_json, timestamp) VALUES (?1, ?2, ?3, ?4)",
            params![log.date, results_json, used_qtys_json, log.timestamp],
        )?;
        Ok(())
    }

    pub fn get_daily_material_usage_map(&self, today_date: &str) -> Result<HashMap<String, i64>> {
        let logs = self.get_daily_logs()?;
        let mut map = HashMap::new();
        for log in logs {
            if log.date != today_date {
                continue;
            }
            for (id, qty) in log.used_qtys {
                *map.entry(id).or_insert(0) += qty;
            }
        }
        Ok(map)
    }

    pub fn get_settings(&self) -> Result<InvoiceSettings> {
        let conn = self.conn.lock().unwrap();
        let res: rusqlite::Result<String> = conn.query_row(
            "SELECT value_json FROM kv_store WHERE key = 'settings'",
            [],
            |r| r.get(0),
        );
        match res {
            Ok(json) => Ok(serde_json::from_str(&json).unwrap_or_default()),
            Err(_) => Ok(InvoiceSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &InvoiceSettings) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(settings)?;
        conn.execute(
            "INSERT OR REPLACE INTO kv_store (key, value_json) VALUES ('settings', ?1)",
            params![json],
        )?;
        Ok(())
    }

    pub fn get_composition_memory(&self) -> Result<CompositionMemory> {
        let conn = self.conn.lock().unwrap();
        let res: rusqlite::Result<String> = conn.query_row(
            "SELECT value_json FROM kv_store WHERE key = 'composition_memory'",
            [],
            |r| r.get(0),
        );
        match res {
            Ok(json) => Ok(serde_json::from_str(&json).unwrap_or_default()),
            Err(_) => Ok(CompositionMemory::default()),
        }
    }

    pub fn save_composition_memory(&self, mem: &CompositionMemory) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let json = serde_json::to_string(mem)?;
        conn.execute(
            "INSERT OR REPLACE INTO kv_store (key, value_json) VALUES ('composition_memory', ?1)",
            params![json],
        )?;
        Ok(())
    }

    pub fn get_snapshot(&self) -> Result<AppStateSnapshot> {
        Ok(AppStateSnapshot {
            materials: self.get_materials()?,
            inventory: self.get_inventory()?,
            daily_logs: self.get_daily_logs()?,
            settings: self.get_settings()?,
        })
    }

    pub fn import_legacy_backup(&self, payload: LegacyBackupPayload) -> Result<usize> {
        let mut imported_count = 0usize;
        if !payload.materials.is_empty() {
            imported_count = payload.materials.len();
            self.replace_materials(&payload.materials)?;
            if payload.inventory.is_empty() {
                self.replace_inventory(&payload.materials)?;
            }
        }
        if !payload.inventory.is_empty() {
            self.replace_inventory(&payload.inventory)?;
        }
        for log in payload.daily_logs {
            self.append_daily_log(&log)?;
        }
        if let Some(mem) = payload.composition_memory {
            self.save_composition_memory(&mem)?;
        }
        Ok(imported_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_storage_seeds_sample_data() {
        let st = Storage::open_in_memory().unwrap();
        let mats = st.get_materials().unwrap();
        assert!(mats.len() > 100);
    }
}

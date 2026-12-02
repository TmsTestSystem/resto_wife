use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, Connection, Row, ToSql};
use serde_json::{Map, Value};
use std::sync::atomic::{AtomicI64, Ordering};

pub type Db = Pool<SqliteConnectionManager>;

pub static CURRENT_USER: AtomicI64 = AtomicI64::new(0);

pub fn init_pool(path: &str) -> Db {
    let manager = SqliteConnectionManager::file(path).with_init(|c| {
        c.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;",
        )
    });
    Pool::builder().max_size(4).build(manager).expect("db pool")
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS users(
  id INTEGER PRIMARY KEY, username TEXT UNIQUE NOT NULL, password_hash TEXT NOT NULL,
  role TEXT NOT NULL DEFAULT 'admin', created_at TEXT NOT NULL DEFAULT (datetime('now')));
CREATE TABLE IF NOT EXISTS sessions(
  token TEXT PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id),
  created_at TEXT NOT NULL DEFAULT (datetime('now')), expires_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS partner_statuses(
  id INTEGER PRIMARY KEY, name TEXT UNIQUE NOT NULL, sort_order INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS partners(
  id INTEGER PRIMARY KEY, company TEXT NOT NULL, city TEXT DEFAULT '', region TEXT DEFAULT '',
  contact_person TEXT DEFAULT '', phone TEXT DEFAULT '', email TEXT DEFAULT '',
  manager TEXT DEFAULT '', contract_date TEXT DEFAULT '', start_date TEXT DEFAULT '',
  status_id INTEGER REFERENCES partner_statuses(id), status_date TEXT DEFAULT '',
  target_status_id INTEGER REFERENCES partner_statuses(id),
  cert_status TEXT DEFAULT 'none', cert_expiry TEXT DEFAULT '',
  archived INTEGER NOT NULL DEFAULT 0, comment TEXT DEFAULT '',
  created_at TEXT NOT NULL DEFAULT (datetime('now')), updated_at TEXT NOT NULL DEFAULT (datetime('now')));
CREATE TABLE IF NOT EXISTS status_history(
  id INTEGER PRIMARY KEY, partner_id INTEGER NOT NULL REFERENCES partners(id),
  from_status TEXT DEFAULT '', to_status TEXT NOT NULL, changed_at TEXT NOT NULL,
  comment TEXT DEFAULT '', reason TEXT DEFAULT '');
CREATE TABLE IF NOT EXISTS metrics(
  id INTEGER PRIMARY KEY, partner_id INTEGER NOT NULL REFERENCES partners(id),
  ym TEXT NOT NULL, new_clients REAL DEFAULT 0, active_clients REAL DEFAULT 0,
  licenses REAL DEFAULT 0, turnover REAL DEFAULT 0, md_income REAL DEFAULT 0,
  source TEXT DEFAULT 'manual', correction_reason TEXT DEFAULT '',
  created_at TEXT NOT NULL DEFAULT (datetime('now')), updated_at TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE(partner_id, ym));
CREATE TABLE IF NOT EXISTS plans(
  id INTEGER PRIMARY KEY, partner_id INTEGER NOT NULL REFERENCES partners(id),
  period TEXT NOT NULL, metric TEXT NOT NULL, value REAL NOT NULL DEFAULT 0,
  updated_at TEXT NOT NULL DEFAULT (datetime('now')), UNIQUE(partner_id, period, metric));
CREATE TABLE IF NOT EXISTS certifications(
  id INTEGER PRIMARY KEY, partner_id INTEGER NOT NULL REFERENCES partners(id),
  study_start TEXT DEFAULT '', study_end TEXT DEFAULT '', result TEXT DEFAULT '',
  issued_at TEXT DEFAULT '', valid_until TEXT DEFAULT '', created_at TEXT NOT NULL DEFAULT (datetime('now')));
CREATE TABLE IF NOT EXISTS tasks(
  id INTEGER PRIMARY KEY, partner_id INTEGER REFERENCES partners(id),
  title TEXT NOT NULL, description TEXT DEFAULT '', created_at TEXT NOT NULL DEFAULT (date('now')),
  due_partner TEXT DEFAULT '', due_check TEXT DEFAULT '', status TEXT NOT NULL DEFAULT 'new',
  tg_link TEXT DEFAULT '', comment TEXT DEFAULT '', done_at TEXT DEFAULT '');
CREATE TABLE IF NOT EXISTS task_history(
  id INTEGER PRIMARY KEY, task_id INTEGER NOT NULL REFERENCES tasks(id),
  changed_at TEXT NOT NULL DEFAULT (datetime('now')), old_status TEXT DEFAULT '', new_status TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS expenses(
  id INTEGER PRIMARY KEY, date TEXT NOT NULL, ym TEXT NOT NULL, category TEXT NOT NULL,
  amount REAL NOT NULL, comment TEXT DEFAULT '', kind TEXT NOT NULL DEFAULT 'variable');
CREATE TABLE IF NOT EXISTS fin_settings(
  id INTEGER PRIMARY KEY, valid_from TEXT NOT NULL, vat_rate REAL NOT NULL, usn_rate REAL NOT NULL,
  salary_month REAL NOT NULL, comment TEXT DEFAULT '');
CREATE TABLE IF NOT EXISTS audit_log(
  id INTEGER PRIMARY KEY, user_id INTEGER, entity TEXT NOT NULL, entity_id TEXT DEFAULT '',
  action TEXT NOT NULL, details TEXT DEFAULT '', created_at TEXT NOT NULL DEFAULT (datetime('now')));
CREATE TABLE IF NOT EXISTS funnel_stages(
  id INTEGER PRIMARY KEY, name TEXT UNIQUE NOT NULL, sort_order INTEGER NOT NULL DEFAULT 0,
  is_loss INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS leads(
  id INTEGER PRIMARY KEY, company TEXT NOT NULL, region TEXT DEFAULT '', contact TEXT DEFAULT '',
  source TEXT DEFAULT '', first_contact TEXT DEFAULT '', current_stage_id INTEGER REFERENCES funnel_stages(id),
  stage_date TEXT DEFAULT '', reject_reason TEXT DEFAULT '', comment TEXT DEFAULT '',
  next_step TEXT DEFAULT '', manager TEXT DEFAULT '', archived INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (datetime('now')));
CREATE TABLE IF NOT EXISTS lead_events(
  id INTEGER PRIMARY KEY, lead_id INTEGER NOT NULL REFERENCES leads(id),
  stage_id INTEGER NOT NULL REFERENCES funnel_stages(id), event_date TEXT NOT NULL, comment TEXT DEFAULT '');
CREATE TABLE IF NOT EXISTS scenarios(
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS settings(
  key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS import_history(
  id INTEGER PRIMARY KEY, file_hash TEXT NOT NULL, file_name TEXT DEFAULT '',
  kind TEXT NOT NULL, rows_count INTEGER NOT NULL DEFAULT 0, imported_at TEXT NOT NULL DEFAULT (datetime('now')));
"#;

pub fn setup(db: &Db) {
    let mut conn = db.get().unwrap();
    conn.execute_batch(SCHEMA).expect("schema");
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
        .unwrap();
    if n == 0 {
        let (salt, hash) = hash_password("admin123");
        conn.execute(
            "INSERT INTO users(username,password_hash,role) VALUES('admin',?1,'admin')",
            params![format!("{}:{}", salt, hash)],
        )
        .unwrap();
    }
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM partner_statuses", [], |r| r.get(0))
        .unwrap();
    if n == 0 {
        for (i, s) in ["Potential", "Bronze", "Silver", "Gold"].iter().enumerate() {
            conn.execute(
                "INSERT INTO partner_statuses(name,sort_order) VALUES(?1,?2)",
                params![s, i as i64],
            )
            .unwrap();
        }
    }
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM funnel_stages", [], |r| r.get(0))
        .unwrap();
    if n == 0 {
        let stages = [
            "Новое обращение",
            "Первичный контакт",
            "Начали обучение",
            "Завершили обучение",
            "Потенциальный партнёр",
            "Договор подписан",
            "Bronze",
            "Silver",
            "Gold",
        ];
        for (i, s) in stages.iter().enumerate() {
            conn.execute(
                "INSERT INTO funnel_stages(name,sort_order) VALUES(?1,?2)",
                params![s, i as i64],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO funnel_stages(name,sort_order,is_loss) VALUES('Отказ / потерянный контакт',99,1)",
            [],
        )
        .unwrap();
    }
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM fin_settings", [], |r| r.get(0))
        .unwrap();
    if n == 0 {
        conn.execute(
            "INSERT INTO fin_settings(valid_from,vat_rate,usn_rate,salary_month,comment) VALUES('2000-01-01',0.05,0.15,104758.92,'Базовая модель')",
            [],
        )
        .unwrap();
    }
    let defaults: &[(&str, &str)] = &[
        ("plan_green", "100"),
        ("plan_yellow", "70"),
        ("cert_warn_days", "90,30,7"),
        ("health_weights", "{\"plan\":30,\"trend\":15,\"regularity\":15,\"cert\":10,\"tasks\":15,\"income_trend\":15}"),
        ("active_clients_rule", "Клиент с продажей за последние 3 месяца (настраиваемое определение)"),
    ];
    for (k, v) in defaults {
        conn.execute(
            "INSERT OR IGNORE INTO settings(key,value) VALUES(?1,?2)",
            params![k, v],
        )
        .unwrap();
    }
}

pub fn hash_password(p: &str) -> (String, String) {
    use rand::Rng;
    use sha2::{Digest, Sha256};
    let salt: [u8; 16] = rand::thread_rng().gen();
    let mut h = Sha256::new();
    h.update(salt);
    h.update(p.as_bytes());
    (hex::encode(salt), hex::encode(h.finalize()))
}

pub fn verify_password(stored: &str, p: &str) -> bool {
    use sha2::{Digest, Sha256};
    let parts: Vec<&str> = stored.split(':').collect();
    if parts.len() != 2 {
        return false;
    }
    let salt = match hex::decode(parts[0]) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let mut h = Sha256::new();
    h.update(&salt);
    h.update(p.as_bytes());
    hex::encode(h.finalize()) == parts[1]
}

pub fn jval(v: SqlValue) -> Value {
    match v {
        SqlValue::Null => Value::Null,
        SqlValue::Integer(i) => Value::from(i),
        SqlValue::Real(f) => Value::from(f),
        SqlValue::Text(s) => Value::String(s),
        SqlValue::Blob(_) => Value::Null,
    }
}

pub fn row_to_map(r: &Row, names: &[String]) -> Map<String, Value> {
    let mut m = Map::new();
    for (i, n) in names.iter().enumerate() {
        let v: SqlValue = r.get::<usize, SqlValue>(i).unwrap_or(SqlValue::Null);
        m.insert(n.clone(), jval(v));
    }
    m
}

pub fn arr(v: Vec<Map<String, Value>>) -> Value {
    Value::Array(v.into_iter().map(Value::Object).collect())
}

pub fn query(conn: &Connection, sql: &str, ps: &[&dyn ToSql]) -> Vec<Map<String, Value>> {
    let mut stmt = conn.prepare(sql).unwrap_or_else(|e| panic!("{}: {}", sql, e));
    let names: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
    let mut result = Vec::new();
    let mut rows = stmt.query(ps).unwrap_or_else(|e| panic!("{}: {}", sql, e));
    while let Some(r) = rows.next().expect("row") {
        result.push(row_to_map(r, &names));
    }
    result
}

pub fn query_one(conn: &Connection, sql: &str, ps: &[&dyn ToSql]) -> Option<Map<String, Value>> {
    query(conn, sql, ps).into_iter().next()
}

pub fn qstr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
pub fn fnum(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.replace(' ', "").replace('\u{a0}', "").parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn json_to_sql(v: &Value) -> SqlValue {
    match v {
        Value::Null => SqlValue::Null,
        Value::Bool(b) => SqlValue::Integer(*b as i64),
        Value::Number(n) => match n.as_i64() {
            Some(i) => SqlValue::Integer(i),
            None => SqlValue::Real(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => SqlValue::Text(s.clone()),
        other => SqlValue::Text(other.to_string()),
    }
}

fn table_columns(conn: &Connection, table: &str) -> Vec<String> {
    query(conn, &format!("PRAGMA table_info({})", table), &[])
        .into_iter()
        .filter_map(|c| c.get("name").and_then(|n| n.as_str().map(|s| s.to_string())))
        .collect()
}

pub fn insert_obj(
    conn: &Connection,
    table: &str,
    obj: &Map<String, Value>,
) -> rusqlite::Result<i64> {
    let cols = table_columns(conn, table);
    let mut names: Vec<&String> = Vec::new();
    let mut vals: Vec<SqlValue> = Vec::new();
    for (k, v) in obj {
        if k == "id" {
            continue;
        }
        if cols.iter().any(|c| c == k) {
            names.push(cols.iter().find(|c| *c == k).unwrap());
            vals.push(json_to_sql(v));
        }
    }
    let placeholders: Vec<String> = (1..=names.len()).map(|i| format!("?{}", i)).collect();
    let sql = format!(
        "INSERT INTO {}({}) VALUES({})",
        table,
        names.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(","),
        placeholders.join(",")
    );
    let refs: Vec<&dyn ToSql> = vals.iter().map(|v| v as &dyn ToSql).collect();
    conn.execute(&sql, refs.as_slice())?;
    Ok(conn.last_insert_rowid())
}

pub fn update_obj(
    conn: &Connection,
    table: &str,
    id: i64,
    obj: &Map<String, Value>,
) -> rusqlite::Result<usize> {
    let cols = table_columns(conn, table);
    let mut sets: Vec<String> = Vec::new();
    let mut vals: Vec<SqlValue> = Vec::new();
    for (k, v) in obj {
        if k == "id" {
            continue;
        }
        if cols.iter().any(|c| c == k) {
            sets.push(format!("{}=?", k));
            vals.push(json_to_sql(v));
        }
    }
    if sets.is_empty() {
        return Ok(0);
    }
    if cols.iter().any(|c| c == "updated_at") {
        sets.push("updated_at=datetime('now')".to_string());
    }
    vals.push(SqlValue::Integer(id));
    let sql = format!(
        "UPDATE {} SET {} WHERE id=?",
        table,
        sets.join(",")
    );
    let refs: Vec<&dyn ToSql> = vals.iter().map(|v| v as &dyn ToSql).collect();
    conn.execute(&sql, refs.as_slice())
}

pub fn audit(conn: &Connection, entity: &str, entity_id: impl Into<String>, action: &str, details: &str) {
    let uid = CURRENT_USER.load(Ordering::Relaxed);
    let _ = conn.execute(
        "INSERT INTO audit_log(user_id,entity,entity_id,action,details) VALUES(?1,?2,?3,?4,?5)",
        params![if uid == 0 { None } else { Some(uid) }, entity, entity_id.into(), action, details],
    );
}

pub fn get_setting(conn: &Connection, key: &str, default: &str) -> String {
    query_one(conn, "SELECT value FROM settings WHERE key=?1", params![key])
        .map(|m| qstr(m.get("value").unwrap_or(&Value::Null)))
        .unwrap_or_else(|| default.to_string())
}

/// Финансовые параметры, действующие на начало месяца ym
pub fn fin_params_for(conn: &Connection, ym: &str) -> (f64, f64, f64) {
    let first = format!("{}-01", ym);
    query_one(
        conn,
        "SELECT vat_rate,usn_rate,salary_month FROM fin_settings WHERE valid_from<=?1 ORDER BY valid_from DESC LIMIT 1",
        params![first],
    )
    .map(|m| {
        (
            fnum(m.get("vat_rate").unwrap_or(&Value::Null)),
            fnum(m.get("usn_rate").unwrap_or(&Value::Null)),
            fnum(m.get("salary_month").unwrap_or(&Value::Null)),
        )
    })
    .unwrap_or((0.05, 0.15, 0.0))
}

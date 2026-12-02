use crate::db::*;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{Duration, Local};
use rusqlite::params;
use serde_json::{json, Map, Value};
use std::sync::atomic::Ordering;

pub type AppState = std::sync::Arc<AppStateInner>;
pub struct AppStateInner {
    pub db: Db,
}

pub type Err = (StatusCode, String);

pub fn e(msg: impl Into<String>) -> Err {
    (StatusCode::BAD_REQUEST, msg.into())
}
pub fn err500_wrap(msg: impl std::fmt::Display) -> Err {
    (StatusCode::INTERNAL_SERVER_ERROR, msg.to_string())
}

pub fn now() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}
pub fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

// ---------- auth ----------
pub fn user_from_headers(st: &AppState, headers: &HeaderMap) -> Option<Map<String, Value>> {
    let cookie = headers.get(header::COOKIE)?.to_str().ok()?;
    let token = cookie
        .split(';')
        .filter_map(|p| p.trim().strip_prefix("sid="))
        .next()?;
    let conn = st.db.get().ok()?;
    query_one(
        &conn,
        "SELECT u.id,u.username,u.role FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.token=?1 AND s.expires_at>datetime('now')",
        params![token],
    )
}

pub fn require(st: &AppState, headers: &HeaderMap) -> Result<Map<String, Value>, Err> {
    let u = user_from_headers(st, headers).ok_or((StatusCode::UNAUTHORIZED, "Не авторизован".to_string()))?;
    CURRENT_USER.store(fnum(u.get("id").unwrap_or(&Value::Null)) as i64, Ordering::Relaxed);
    Ok(u)
}

pub async fn login(
    State(st): State<AppState>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Response, Err> {
    let username = qstr(body.get("username").unwrap_or(&Value::Null));
    let password = qstr(body.get("password").unwrap_or(&Value::Null));
    let conn = st.db.get().map_err(err500_wrap)?;
    let u = query_one(
        &conn,
        "SELECT * FROM users WHERE username=?1",
        params![username],
    )
    .ok_or_else(|| (StatusCode::UNAUTHORIZED, "Неверный логин или пароль".to_string()))?;
    if !verify_password(&qstr(u.get("password_hash").unwrap_or(&Value::Null)), &password) {
        return Err((StatusCode::UNAUTHORIZED, "Неверный логин или пароль".into()));
    }
    let token: String = {
        use rand::Rng;
        let mut t = String::new();
        for _ in 0..43 {
            t.push(('a'..='z').chain('A'..='Z').chain('0'..='9').collect::<Vec<char>>()
                [rand::thread_rng().gen_range(0..62)]);
        }
        t
    };
    conn.execute(
        "INSERT INTO sessions(token,user_id,expires_at) VALUES(?1,?2,datetime('now','+30 days'))",
        params![token, fnum(u.get("id").unwrap_or(&Value::Null)) as i64],
    )
    .map_err(err500_wrap)?;
    audit(&conn, "auth", qstr(u.get("id").unwrap_or(&Value::Null)), "login", "");
    Ok((
        [(
            header::SET_COOKIE,
            format!("sid={}; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000", token),
        )],
        Json(json!({"ok": true, "username": username, "role": qstr(u.get("role").unwrap_or(&Value::Null))})),
    )
        .into_response())
}

pub async fn logout(State(st): State<AppState>, headers: HeaderMap) -> Result<Json<Value>, Err> {
    if let Some(cookie) = headers.get(header::COOKIE).and_then(|c| c.to_str().ok()) {
        if let Some(token) = cookie.split(';').filter_map(|p| p.trim().strip_prefix("sid=")).next() {
            let conn = st.db.get().map_err(err500_wrap)?;
            let _ = conn.execute("DELETE FROM sessions WHERE token=?1", params![token]);
        }
    }
    Ok(Json(json!({"ok": true})))
}

pub async fn me(State(st): State<AppState>, headers: HeaderMap) -> Result<Json<Value>, Err> {
    let u = require(&st, &headers)?;
    Ok(Json(json!({"id": u.get("id"), "username": qstr(u.get("username").unwrap_or(&Value::Null)), "role": qstr(u.get("role").unwrap_or(&Value::Null))})))
}

pub async fn change_password(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    let u = require(&st, &headers)?;
    let old = qstr(body.get("old").unwrap_or(&Value::Null));
    let new = qstr(body.get("new").unwrap_or(&Value::Null));
    if new.len() < 6 {
        return Err(e("Новый пароль минимум 6 символов"));
    }
    let conn = st.db.get().map_err(err500_wrap)?;
    let row = query_one(&conn, "SELECT password_hash FROM users WHERE id=?1", params![fnum(u.get("id").unwrap_or(&Value::Null)) as i64])
        .ok_or((StatusCode::NOT_FOUND, "user".to_string()))?;
    if !verify_password(&qstr(row.get("password_hash").unwrap_or(&Value::Null)), &old) {
        return Err(e("Текущий пароль неверен"));
    }
    let (salt, hash) = hash_password(&new);
    conn.execute(
        "UPDATE users SET password_hash=?1 WHERE id=?2",
        params![format!("{}:{}", salt, hash), fnum(u.get("id").unwrap_or(&Value::Null)) as i64],
    )
    .map_err(err500_wrap)?;
    audit(&conn, "user", qstr(u.get("id").unwrap_or(&Value::Null)), "password_change", "");
    Ok(Json(json!({"ok": true})))
}

// ---------- statuses ----------
pub async fn statuses_list(State(st): State<AppState>, headers: HeaderMap) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    Ok(Json(arr(query(
        &conn,
        "SELECT * FROM partner_statuses ORDER BY sort_order",
        &[],
    ))))
}

pub async fn statuses_add(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let name = qstr(body.get("name").unwrap_or(&Value::Null));
    if name.is_empty() {
        return Err(e("Укажите название статуса"));
    }
    let conn = st.db.get().map_err(err500_wrap)?;
    let so = fnum(body.get("sort_order").unwrap_or(&Value::Null));
    let id = insert_obj(
        &conn,
        "partner_statuses",
        &json!({"name": name, "sort_order": so}).as_object().unwrap().clone(),
    )
    .map_err(err500_wrap)?;
    audit(&conn, "partner_statuses", id.to_string(), "create", &name);
    Ok(Json(json!({"id": id})))
}

pub async fn statuses_delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let used: i64 = conn
        .query_row("SELECT COUNT(*) FROM partners WHERE status_id=?1", params![id], |r| r.get(0))
        .unwrap_or(0);
    if used > 0 {
        return Err(e("Статус используется партнёрами, удалить нельзя"));
    }
    conn.execute("DELETE FROM partner_statuses WHERE id=?1", params![id])
        .map_err(err500_wrap)?;
    audit(&conn, "partner_statuses", id.to_string(), "delete", "");
    Ok(Json(json!({"ok": true})))
}

// ---------- partners ----------
pub(crate) fn partners_with_stats(
    conn: &rusqlite::Connection,
    year: i64,
    filters: &Map<String, Value>,
) -> Vec<Map<String, Value>> {
    let mut sql = String::from(
        "SELECT p.*, s.name AS status_name, t.name AS target_status_name,
        (SELECT COALESCE(SUM(new_clients),0) FROM metrics m WHERE m.partner_id=p.id AND substr(m.ym,1,4)=?) AS fact_new_clients,
        COALESCE((SELECT value FROM plans pl WHERE pl.partner_id=p.id AND pl.period=? AND pl.metric='new_clients'),0) AS plan_new_clients,
        (SELECT COUNT(*) FROM tasks tk WHERE tk.partner_id=p.id AND tk.due_partner<>'' AND tk.due_partner<? AND tk.status NOT IN ('done','canceled')) AS overdue_tasks,
        (SELECT COALESCE(SUM(m2.md_income),0) FROM metrics m2 WHERE m2.partner_id=p.id AND substr(m2.ym,1,4)=?) AS md_income_year
        FROM partners p LEFT JOIN partner_statuses s ON s.id=p.status_id
        LEFT JOIN partner_statuses t ON t.id=p.target_status_id WHERE p.archived=0",
    );
    let yms = year.to_string();
    let mut extras: Vec<(String, String, String)> = Vec::new();
    let region = qstr(filters.get("region").unwrap_or(&Value::Null));
    if !region.is_empty() {
        extras.push(("p.region".into(), "?".into(), region.clone()));
    }
    let status = qstr(filters.get("status").unwrap_or(&Value::Null));
    if !status.is_empty() {
        extras.push(("s.name".into(), "?".into(), status.clone()));
    }
    let search = qstr(filters.get("q").unwrap_or(&Value::Null));
    let mut like_pat = String::new();
    if !search.is_empty() {
        like_pat = format!("%{}%", search.to_lowercase());
        sql.push_str(" AND lower(p.company) LIKE ?");
    }
    for (col, _ph, val) in &extras {
        if *col == "s.name" {
            sql.push_str(&format!(" AND {} IN (SELECT id FROM partner_statuses WHERE name=?)", col));
        } else {
            sql.push_str(&format!(" AND {}=?", col));
        }
    }
    let mut all: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(yms.clone()), Box::new(yms.clone()), Box::new(today()), Box::new(yms.clone())];
    if !like_pat.is_empty() {
        all.push(Box::new(like_pat.clone()));
    }
    for (_c, _p, v) in &extras {
        all.push(Box::new(v.clone()));
    }
    let refs: Vec<&dyn rusqlite::ToSql> = all.iter().map(|b| b.as_ref()).collect();
    let mut rows = query(conn, &sql, &refs);
    for r in rows.iter_mut() {
        let plan = fnum(r.get("plan_new_clients").unwrap_or(&Value::Null));
        let fact = fnum(r.get("fact_new_clients").unwrap_or(&Value::Null));
        let pct = if plan > 0.0 { (fact / plan * 1000.0).round() / 10.0 } else { 0.0 };
        r.insert("plan_pct".into(), json!(pct));
    }
    rows
}

pub async fn partners_list(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let year = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse::<i64>()
        .unwrap_or(Local::now().format("%Y").to_string().parse().unwrap());
    Ok(Json(arr(partners_with_stats(&conn, year, &q))))
}

pub async fn partner_get(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let year = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse::<i64>()
        .unwrap_or(Local::now().format("%Y").to_string().parse().unwrap());
    let p = query_one(
        &conn,
        "SELECT p.*, s.name AS status_name, t.name AS target_status_name FROM partners p
         LEFT JOIN partner_statuses s ON s.id=p.status_id LEFT JOIN partner_statuses t ON t.id=p.target_status_id WHERE p.id=?1",
        params![id],
    )
    .ok_or((StatusCode::NOT_FOUND, "Партнёр не найден".to_string()))?;
    let history = query(&conn, "SELECT * FROM status_history WHERE partner_id=?1 ORDER BY changed_at DESC", params![id]);
    let metrics = query(&conn, "SELECT * FROM metrics WHERE partner_id=?1 AND substr(ym,1,4)=?2 ORDER BY ym", params![id, year.to_string()]);
    let plans = query(&conn, "SELECT * FROM plans WHERE partner_id=?1 ORDER BY period", params![id]);
    let certs = query(&conn, "SELECT * FROM certifications WHERE partner_id=?1 ORDER BY valid_until DESC", params![id]);
    let tasks = query(&conn, "SELECT * FROM tasks WHERE partner_id=?1 ORDER BY created_at DESC", params![id]);
    let audits = query(&conn, "SELECT * FROM audit_log WHERE entity='partner' AND entity_id=?1 ORDER BY id DESC LIMIT 100", params![id.to_string()]);
    let regions: Vec<Value> = query(&conn, "SELECT DISTINCT region FROM partners WHERE region<>'' ORDER BY region", &[])
        .into_iter().map(|m| json!(qstr(m.get("region").unwrap_or(&Value::Null)))).collect();
    Ok(Json(json!({
        "partner": p, "history": history, "metrics": metrics, "plans": plans,
        "certifications": certs, "tasks": tasks, "audit": audits, "regions": regions
    })))
}

pub async fn partner_create(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    if qstr(body.get("company").unwrap_or(&Value::Null)).trim().is_empty() {
        return Err(e("Название компании обязательно"));
    }
    let mut obj = body.clone();
    obj.remove("id");
    obj.insert("status_date".into(), json!(today()));
    let conn = st.db.get().map_err(err500_wrap)?;
    let id = insert_obj(&conn, "partners", &obj).map_err(err500_wrap)?;
    let st_name = obj
        .get("status_id")
        .and_then(|v| {
            let sid = fnum(v) as i64;
            if sid == 0 {
                None
            } else {
                query_one(&conn, "SELECT name FROM partner_statuses WHERE id=?1", params![sid])
                    .map(|m| qstr(m.get("name").unwrap_or(&Value::Null)))
            }
        })
        .unwrap_or_default();
    if !st_name.is_empty() {
        conn.execute(
            "INSERT INTO status_history(partner_id,from_status,to_status,changed_at,reason) VALUES(?1,'',?2,?3,'Создание карточки')",
            params![id, st_name, today()],
        )
        .map_err(err500_wrap)?;
    }
    if let Some(plan) = body.get("plan_new_clients") {
        let pv = fnum(plan);
        if pv > 0.0 {
            let year = Local::now().format("%Y").to_string();
            conn.execute(
                "INSERT INTO plans(partner_id,period,metric,value) VALUES(?1,?2,'new_clients',?3)",
                params![id, year, pv],
            )
            .map_err(err500_wrap)?;
        }
    }
    audit(&conn, "partner", id.to_string(), "create", &qstr(obj.get("company").unwrap_or(&Value::Null)));
    Ok(Json(json!({"id": id})))
}

pub async fn partner_update(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let old = query_one(&conn, "SELECT p.*, s.name AS status_name FROM partners p LEFT JOIN partner_statuses s ON s.id=p.status_id WHERE p.id=?1", params![id])
        .ok_or((StatusCode::NOT_FOUND, "Партнёр не найден".to_string()))?;
    let mut obj = body.clone();
    obj.remove("id");
    obj.remove("plan_new_clients");
    let new_status_id = obj.get("status_id").map(|v| fnum(v) as i64);
    if new_status_id.is_some() && obj.contains_key("status_id") {
        obj.insert("status_date".into(), json!(today()));
    }
    update_obj(&conn, "partners", id, &obj).map_err(err500_wrap)?;
    // status change
    if let Some(nsid) = new_status_id {
        let old_sid = fnum(old.get("status_id").unwrap_or(&Value::Null)) as i64;
        if nsid != 0 && nsid != old_sid {
            let new_name = query_one(&conn, "SELECT name FROM partner_statuses WHERE id=?1", params![nsid])
                .map(|m| qstr(m.get("name").unwrap_or(&Value::Null)))
                .unwrap_or_default();
            conn.execute(
                "INSERT INTO status_history(partner_id,from_status,to_status,changed_at,comment,reason) VALUES(?1,?2,?3,?4,?5,?6)",
                params![id, qstr(old.get("status_name").unwrap_or(&Value::Null)), new_name, today(),
                qstr(body.get("status_comment").unwrap_or(&Value::Null)), qstr(body.get("status_reason").unwrap_or(&Value::Null))],
            )
            .map_err(err500_wrap)?;
        }
    }
    // plan update
    if let Some(plan) = body.get("plan_new_clients") {
        let pv = fnum(plan);
        let year = qstr(body.get("plan_year").unwrap_or(&Value::Null));
        let year = if year.is_empty() { Local::now().format("%Y").to_string() } else { year };
        conn.execute(
            "INSERT INTO plans(partner_id,period,metric,value) VALUES(?1,?2,'new_clients',?3)
             ON CONFLICT(partner_id,period,metric) DO UPDATE SET value=excluded.value, updated_at=datetime('now')",
            params![id, year, pv],
        )
        .map_err(err500_wrap)?;
        audit(&conn, "partner", id.to_string(), "plan_change", &format!("{} new_clients={}", year, pv));
    }
    audit(&conn, "partner", id.to_string(), "update", &serde_json::to_string(&obj).unwrap_or_default());
    Ok(Json(json!({"ok": true})))
}

pub async fn partner_archive(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let archived = fnum(body.get("archived").unwrap_or(&Value::Null)) as i64;
    let conn = st.db.get().map_err(err500_wrap)?;
    conn.execute("UPDATE partners SET archived=?1, updated_at=datetime('now') WHERE id=?2", params![archived, id])
        .map_err(err500_wrap)?;
    audit(&conn, "partner", id.to_string(), if archived == 1 { "archive" } else { "unarchive" }, "");
    Ok(Json(json!({"ok": true})))
}

// ---------- metrics ----------
pub async fn metrics_get(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let year = qstr(q.get("year").unwrap_or(&Value::Null));
    let rows = if year.is_empty() {
        query(&conn, "SELECT * FROM metrics WHERE partner_id=?1 ORDER BY ym", params![id])
    } else {
        query(&conn, "SELECT * FROM metrics WHERE partner_id=?1 AND substr(ym,1,4)=?2 ORDER BY ym", params![id, year])
    };
    Ok(Json(arr(rows)))
}

pub async fn metrics_put(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let rows = body.get("rows").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut n = 0;
    for r in rows {
        let ym = qstr(r.get("ym").unwrap_or(&Value::Null));
        if !is_valid_ym(&ym) {
            return Err(e(format!("Некорректный период: {}", ym)));
        }
        conn.execute(
            "INSERT INTO metrics(partner_id,ym,new_clients,active_clients,licenses,turnover,md_income,source,correction_reason)
             VALUES(?1,?2,?3,?4,?5,?6,?7,'manual',?8)
             ON CONFLICT(partner_id,ym) DO UPDATE SET new_clients=excluded.new_clients, active_clients=excluded.active_clients,
             licenses=excluded.licenses, turnover=excluded.turnover, md_income=excluded.md_income,
             correction_reason=excluded.correction_reason, updated_at=datetime('now')",
            params![id, ym,
                fnum(r.get("new_clients").unwrap_or(&Value::Null)),
                fnum(r.get("active_clients").unwrap_or(&Value::Null)),
                fnum(r.get("licenses").unwrap_or(&Value::Null)),
                fnum(r.get("turnover").unwrap_or(&Value::Null)),
                fnum(r.get("md_income").unwrap_or(&Value::Null)),
                qstr(r.get("correction_reason").unwrap_or(&Value::Null))],
        )
        .map_err(err500_wrap)?;
        n += 1;
    }
    audit(&conn, "partner", id.to_string(), "metrics_update", &format!("{} строк", n));
    Ok(Json(json!({"ok": true, "rows": n})))
}

pub fn is_valid_ym(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7
        && b[0].is_ascii_digit() && b[1].is_ascii_digit() && b[2].is_ascii_digit() && b[3].is_ascii_digit()
        && b[4] == b'-'
        && b[5].is_ascii_digit() && b[6].is_ascii_digit()
        && s[5..7].parse::<u32>().map(|m| (1..=12).contains(&m)).unwrap_or(false)
}

// ---------- plans ----------
pub async fn plans_put(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let items = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut n = 0;
    for it in items {
        let period = qstr(it.get("period").unwrap_or(&Value::Null));
        let metric = qstr(it.get("metric").unwrap_or(&Value::Null));
        if period.is_empty() || metric.is_empty() {
            continue;
        }
        conn.execute(
            "INSERT INTO plans(partner_id,period,metric,value) VALUES(?1,?2,?3,?4)
             ON CONFLICT(partner_id,period,metric) DO UPDATE SET value=excluded.value, updated_at=datetime('now')",
            params![id, period, metric, fnum(it.get("value").unwrap_or(&Value::Null))],
        )
        .map_err(err500_wrap)?;
        n += 1;
    }
    audit(&conn, "partner", id.to_string(), "plans_update", &format!("{} планов", n));
    Ok(Json(json!({"ok": true})))
}

// ---------- certifications ----------
pub async fn cert_create(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let mut obj = body.clone();
    obj.remove("id");
    let conn = st.db.get().map_err(err500_wrap)?;
    let id = insert_obj(&conn, "certifications", &obj).map_err(err500_wrap)?;
    let pid = qstr(obj.get("partner_id").unwrap_or(&Value::Null));
    if let Some(vu) = obj.get("valid_until") {
        conn.execute(
            "UPDATE partners SET cert_expiry=?1, cert_status=CASE WHEN ?1>=date('now') THEN 'valid' ELSE 'expired' END WHERE id=?2",
            params![qstr(vu), pid.parse::<i64>().unwrap_or(0)],
        )
        .map_err(err500_wrap)?;
    }
    audit(&conn, "certification", id.to_string(), "create", &pid);
    Ok(Json(json!({"id": id})))
}

pub async fn cert_delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    conn.execute("DELETE FROM certifications WHERE id=?1", params![id]).map_err(err500_wrap)?;
    audit(&conn, "certification", id.to_string(), "delete", "");
    Ok(Json(json!({"ok": true})))
}

// ---------- tasks ----------
pub async fn tasks_list(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let mut sql = String::from(
        "SELECT t.*, p.company FROM tasks t LEFT JOIN partners p ON p.id=t.partner_id WHERE 1=1",
    );
    let mut all: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    let pid = qstr(q.get("partner_id").unwrap_or(&Value::Null));
    if !pid.is_empty() && pid != "0" {
        sql.push_str(" AND t.partner_id=?");
        all.push(Box::new(pid.parse::<i64>().unwrap_or(0)));
    }
    let status = qstr(q.get("status").unwrap_or(&Value::Null));
    if !status.is_empty() {
        sql.push_str(" AND t.status=?");
        all.push(Box::new(status));
    }
    match qstr(q.get("view").unwrap_or(&Value::Null)).as_str() {
        "overdue" => sql.push_str(" AND t.due_partner<>'' AND t.due_partner<date('now') AND t.status NOT IN ('done','canceled')"),
        "today" => sql.push_str(" AND t.due_partner=date('now') AND t.status NOT IN ('done','canceled')"),
        "week" => {
            sql.push_str(" AND t.due_partner>=date('now') AND t.due_partner<=date('now','+7 days') AND t.status NOT IN ('done','canceled')");
        }
        "awaiting" => sql.push_str(" AND t.status='awaiting'"),
        "check" => sql.push_str(" AND t.status='check'"),
        _ => {}
    }
    sql.push_str(" ORDER BY CASE t.status WHEN 'done' THEN 1 WHEN 'canceled' THEN 2 ELSE 0 END, COALESCE(NULLIF(t.due_partner,''),'9999')");
    let refs: Vec<&dyn rusqlite::ToSql> = all.iter().map(|b| b.as_ref()).collect();
    Ok(Json(arr(query(&conn, &sql, &refs))))
}

pub async fn task_save(
    State(st): State<AppState>,
    headers: HeaderMap,
    mut obj: Map<String, Value>,
    id: Option<i64>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    obj.remove("id");
    obj.remove("company");
    let conn = st.db.get().map_err(err500_wrap)?;
    match id {
        None => {
            let tid = insert_obj(&conn, "tasks", &obj).map_err(err500_wrap)?;
            conn.execute(
                "INSERT INTO task_history(task_id,new_status) VALUES(?1,?2)",
                params![tid, qstr(obj.get("status").unwrap_or(&Value::String("new".into())) )],
            )
            .ok();
            audit(&conn, "task", tid.to_string(), "create", &qstr(obj.get("title").unwrap_or(&Value::Null)));
            Ok(Json(json!({"id": tid})))
        }
        Some(tid) => {
            let old = query_one(&conn, "SELECT status FROM tasks WHERE id=?1", params![tid]);
            update_obj(&conn, "tasks", tid, &obj).map_err(err500_wrap)?;
            if let Some(newst) = obj.get("status").map(|v| qstr(v)) {
                let oldst = old.map(|m| qstr(m.get("status").unwrap_or(&Value::Null))).unwrap_or_default();
                if newst != oldst {
                    conn.execute(
                        "INSERT INTO task_history(task_id,old_status,new_status) VALUES(?1,?2,?3)",
                        params![tid, oldst, newst],
                    )
                    .ok();
                    if newst == "done" {
                        conn.execute("UPDATE tasks SET done_at=date('now') WHERE id=?1", params![tid]).ok();
                    }
                }
            }
            audit(&conn, "task", tid.to_string(), "update", "");
            Ok(Json(json!({"ok": true})))
        }
    }
}

pub async fn task_update(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    task_save(State(st), headers, body, Some(id)).await
}

pub async fn task_create(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    task_save(State(st), headers, body, None).await
}

pub async fn task_delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    conn.execute("DELETE FROM task_history WHERE task_id=?1", params![id]).ok();
    conn.execute("DELETE FROM tasks WHERE id=?1", params![id]).map_err(err500_wrap)?;
    audit(&conn, "task", id.to_string(), "delete", "");
    Ok(Json(json!({"ok": true})))
}

// ---------- settings ----------
pub async fn settings_get(State(st): State<AppState>, headers: HeaderMap) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let mut map = Map::new();
    for r in query(&conn, "SELECT key,value FROM settings", &[]) {
        map.insert(qstr(r.get("key").unwrap_or(&Value::Null)), json!(qstr(r.get("value").unwrap_or(&Value::Null))));
    }
    Ok(Json(Value::Object(map)))
}

pub async fn settings_put(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    for (k, v) in &body {
        conn.execute(
            "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![k, qstr(v)],
        )
        .map_err(err500_wrap)?;
    }
    audit(&conn, "settings", "", "update", &serde_json::to_string(&body).unwrap_or_default());
    Ok(Json(json!({"ok": true})))
}

pub async fn audit_list(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let limit: i64 = qstr(q.get("limit").unwrap_or(&Value::Null)).parse().unwrap_or(200);
    Ok(Json(arr(query(
        &conn,
        "SELECT a.*, u.username FROM audit_log a LEFT JOIN users u ON u.id=a.user_id ORDER BY a.id DESC LIMIT ?1",
        params![limit],
    ))))
}

pub async fn fin_settings_get(State(st): State<AppState>, headers: HeaderMap) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    Ok(Json(arr(query(&conn, "SELECT * FROM fin_settings ORDER BY valid_from DESC", &[]))))
}

pub async fn fin_settings_add(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let id = insert_obj(&conn, "fin_settings", &body).map_err(err500_wrap)?;
    audit(&conn, "fin_settings", id.to_string(), "create", &serde_json::to_string(&body).unwrap_or_default());
    Ok(Json(json!({"id": id})))
}

pub async fn backup(State(st): State<AppState>, headers: HeaderMap) -> Result<Response, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let tmp = format!("restohub_backup_tmp_{}.db", std::process::id());
    conn.backup(rusqlite::MAIN_DB, &tmp, None).map_err(err500_wrap)?;
    let out = std::fs::read(&tmp).map_err(err500_wrap)?;
    let _ = std::fs::remove_file(&tmp);
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"restohub_backup_{}.db\"", today())),
        ],
        out,
    )
        .into_response())
}

pub async fn restore(
    State(st): State<AppState>,
    headers: HeaderMap,
    mut mp: Multipart,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let mut data: Vec<u8> = Vec::new();
    while let Some(f) = mp.next_field().await.map_err(err500_wrap)? {
        data = f.bytes().await.map_err(err500_wrap)?.to_vec();
    }
    if data.is_empty() {
        return Err(e("Файл пуст"));
    }
    // validate it is a sqlite db
    if &data[0..std::cmp::min(8, data.len())] != b"SQLite f".as_slice() && data.len() > 16 {
        if &data[0..15] != b"SQLite format 3".as_slice() {
            return Err(e("Файл не является базой SQLite"));
        }
    }
    let path = st.db.get().map(|c| {
        c.query_row("PRAGMA database_list", [], |r| {
            let p: Option<String> = r.get(2)?;
            Ok(p.unwrap_or_else(|| "restohub.db".into()))
        })
    });
    let path = path.map_err(err500_wrap)?.unwrap_or_else(|_| "restohub.db".to_string());
    std::fs::write(&path, &data).map_err(err500_wrap)?;
    Ok(Json(json!({"ok": true, "note": "Перезапустите приложение для применения"})))
}

use crate::api::{err500_wrap as err500, e, require, AppState, Err};
use crate::finance::r2;
use crate::db::*;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use chrono::Local;
use rusqlite::params;
use serde_json::{json, Map, Value};

pub async fn stages_list(State(st): State<AppState>, headers: HeaderMap) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    Ok(Json(arr(query(&conn, "SELECT * FROM funnel_stages ORDER BY sort_order", &[]))))
}

pub async fn stage_save(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    if id == 0 {
        let mut obj = body.clone();
        obj.remove("id");
        let sid = insert_obj(&conn, "funnel_stages", &obj).map_err(err500)?;
        audit(&conn, "funnel_stage", sid.to_string(), "create", &qstr(obj.get("name").unwrap_or(&Value::Null)));
        Ok(Json(json!({"id": sid})))
    } else {
        update_obj(&conn, "funnel_stages", id, &body).map_err(err500)?;
        audit(&conn, "funnel_stage", id.to_string(), "update", "");
        Ok(Json(json!({"ok": true})))
    }
}

pub async fn stage_delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let used: i64 = conn
        .query_row("SELECT (SELECT COUNT(*) FROM leads WHERE current_stage_id=?1)+(SELECT COUNT(*) FROM lead_events WHERE stage_id=?1)", params![id], |r| r.get(0))
        .unwrap_or(0);
    if used > 0 {
        return Err(e("Этап используется в воронке"));
    }
    conn.execute("DELETE FROM funnel_stages WHERE id=?1", params![id]).map_err(err500)?;
    Ok(Json(json!({"ok": true})))
}

pub async fn leads_list(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let mut sql = String::from(
        "SELECT l.*, s.name AS stage_name, s.is_loss FROM leads l LEFT JOIN funnel_stages s ON s.id=l.current_stage_id WHERE l.archived=0",
    );
    let mut all: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    let stage = qstr(q.get("stage").unwrap_or(&Value::Null));
    if !stage.is_empty() && stage != "0" {
        sql.push_str(" AND l.current_stage_id=?");
        all.push(Box::new(stage.parse::<i64>().unwrap_or(0)));
    }
    sql.push_str(" ORDER BY COALESCE(NULLIF(l.stage_date,''),'0000') DESC, l.id DESC");
    let refs: Vec<&dyn rusqlite::ToSql> = all.iter().map(|b| b.as_ref()).collect();
    Ok(Json(arr(query(&conn, &sql, &refs))))
}

pub async fn lead_save(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Map<String, Value>,
    id: Option<i64>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let mut obj = body.clone();
    obj.remove("id");
    obj.remove("stage_name");
    match id {
        None => {
            if qstr(obj.get("company").unwrap_or(&Value::Null)).trim().is_empty() {
                return Err(e("Укажите название компании"));
            }
            let lid = insert_obj(&conn, "leads", &obj).map_err(err500)?;
            let sid = fnum(obj.get("current_stage_id").unwrap_or(&Value::Null)) as i64;
            let d = qstr(obj.get("first_contact").unwrap_or(&Value::Null));
            let d = if d.is_empty() { today() } else { d.clone() };
            if sid > 0 {
                conn.execute(
                    "INSERT INTO lead_events(lead_id,stage_id,event_date) VALUES(?1,?2,?3)",
                    params![lid, sid, d],
                )
                .map_err(err500)?;
            }
            audit(&conn, "lead", lid.to_string(), "create", &qstr(obj.get("company").unwrap_or(&Value::Null)));
            Ok(Json(json!({"id": lid})))
        }
        Some(lid) => {
            update_obj(&conn, "leads", lid, &obj).map_err(err500)?;
            let ns = fnum(obj.get("current_stage_id").unwrap_or(&Value::Null)) as i64;
            if ns > 0 {
                let last = conn
                    .query_row("SELECT stage_id FROM lead_events WHERE lead_id=?1 ORDER BY id DESC LIMIT 1", params![lid], |r| r.get::<_, i64>(0))
                    .unwrap_or(0);
                if ns != last {
                    let d = qstr(obj.get("stage_date").unwrap_or(&Value::Null));
                    let d = if d.is_empty() { today() } else { d };
                    conn.execute(
                        "INSERT INTO lead_events(lead_id,stage_id,event_date,comment) VALUES(?1,?2,?3,?4)",
                        params![lid, ns, d, qstr(obj.get("comment").unwrap_or(&Value::Null))],
                    )
                    .map_err(err500)?;
                }
            }
            audit(&conn, "lead", lid.to_string(), "update", "");
            Ok(Json(json!({"ok": true})))
        }
    }
}

pub async fn lead_create(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    lead_save(State(st), headers, b, None).await
}

pub async fn lead_update(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(b): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    lead_save(State(st), headers, b, Some(id)).await
}

pub async fn lead_events(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    Ok(Json(arr(query(
        &conn,
        "SELECT e.*, s.name AS stage_name FROM lead_events e JOIN funnel_stages s ON s.id=e.stage_id WHERE e.lead_id=?1 ORDER BY e.event_date, e.id",
        params![id],
    ))))
}

pub async fn funnel_summary(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let ys = year.to_string();
    let stages = query(&conn, "SELECT * FROM funnel_stages ORDER BY sort_order", &[]);
    let mut out = Vec::new();
    let mut prev_cnt: Option<f64> = None;
    for s in &stages {
        let sid = fnum(s.get("id").unwrap_or(&Value::Null)) as i64;
        let cnt: f64 = conn
            .query_row(
                "SELECT COUNT(DISTINCT lead_id) FROM lead_events WHERE stage_id=?1 AND substr(event_date,1,4)=?2",
                params![sid, ys],
                |r| r.get(0),
            )
            .unwrap_or(0.0);
        let conv = match prev_cnt {
            Some(p) if p > 0.0 => r2(cnt / p * 100.0),
            _ => Value::Null,
        };
        out.push(json!({"id": sid, "name": qstr(s.get("name").unwrap_or(&Value::Null)), "is_loss": s.get("is_loss"), "count": cnt, "conv_from_prev": conv}));
        if fnum(s.get("is_loss").unwrap_or(&Value::Null)) == 0.0 {
            prev_cnt = Some(cnt);
        }
    }
    // среднее время между последовательными этапами
    let mut durations = Vec::new();
    let stage_list: Vec<(i64, String)> = stages
        .iter()
        .filter(|s| fnum(s.get("is_loss").unwrap_or(&Value::Null)) == 0.0)
        .map(|s| (fnum(s.get("id").unwrap_or(&Value::Null)) as i64, qstr(s.get("name").unwrap_or(&Value::Null))))
        .collect();
    for pair in stage_list.windows(2) {
        let (from_id, from_name) = &pair[0];
        let (to_id, to_name) = &pair[1];
        let v: Option<f64> = conn
            .query_row(
                "WITH a AS (SELECT lead_id, MIN(event_date) t1 FROM lead_events WHERE stage_id=?1 GROUP BY lead_id),
                        b AS (SELECT lead_id, MIN(event_date) t2 FROM lead_events WHERE stage_id=?2 GROUP BY lead_id)
                 SELECT AVG(julianday(b.t2)-julianday(a.t1)) FROM a JOIN b ON b.lead_id=a.lead_id WHERE b.t2>=a.t1",
                params![from_id, to_id],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        durations.push(json!({"from": from_name, "to": to_name, "avg_days": v.map(r2).unwrap_or(Value::Null)}));
    }
    // когорты по месяцу первого контакта
    let cohorts = query(
        &conn,
        "SELECT substr(l.first_contact,1,7) AS cohort,
                COUNT(*) AS leads,
                SUM(CASE WHEN EXISTS(SELECT 1 FROM lead_events e2 JOIN funnel_stages s2 ON s2.id=e2.stage_id WHERE e2.lead_id=l.id AND s2.sort_order>=2) THEN 1 ELSE 0 END) AS started_training,
                SUM(CASE WHEN EXISTS(SELECT 1 FROM lead_events e2 JOIN funnel_stages s2 ON s2.id=e2.stage_id WHERE e2.lead_id=l.id AND s2.sort_order>=5) THEN 1 ELSE 0 END) AS signed,
                SUM(CASE WHEN EXISTS(SELECT 1 FROM lead_events e2 JOIN funnel_stages s2 ON s2.id=e2.stage_id WHERE e2.lead_id=l.id AND s2.sort_order>=6) THEN 1 ELSE 0 END) AS bronze,
                SUM(CASE WHEN EXISTS(SELECT 1 FROM lead_events e2 JOIN funnel_stages s2 ON s2.id=e2.stage_id WHERE e2.lead_id=l.id AND s2.sort_order>=8) THEN 1 ELSE 0 END) AS gold
         FROM leads l WHERE l.archived=0 AND l.first_contact>=?1 GROUP BY cohort ORDER BY cohort",
        params![format!("{}-01-01", year)],
    );
    Ok(Json(json!({"year": year, "stages": out, "durations": durations, "cohorts": cohorts})))
}

pub async fn scenarios_list(State(st): State<AppState>, headers: HeaderMap) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let mut rows = query(&conn, "SELECT * FROM scenarios ORDER BY id", &[]);
    for r in rows.iter_mut() {
        if let Ok(v) = serde_json::from_str::<Value>(&qstr(r.get("data").unwrap_or(&Value::Null))) {
            r.insert("data_json".into(), v);
        }
    }
    Ok(Json(arr(rows)))
}

pub async fn scenario_save(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let data = serde_json::to_string(body.get("data").unwrap_or(&json!({}))).unwrap_or_default();
    if id == 0 {
        let sid = conn
            .execute("INSERT INTO scenarios(name,data) VALUES(?1,?2)", params![qstr(body.get("name").unwrap_or(&Value::Null)), data])
            .map_err(err500)?;
        Ok(Json(json!({"id": conn.last_insert_rowid(), "rows": sid})))
    } else {
        conn.execute("UPDATE scenarios SET name=?1, data=?2 WHERE id=?3", params![qstr(body.get("name").unwrap_or(&Value::Null)), data, id])
            .map_err(err500)?;
        Ok(Json(json!({"ok": true})))
    }
}

pub async fn scenario_delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    conn.execute("DELETE FROM scenarios WHERE id=?1", params![id]).map_err(err500)?;
    Ok(Json(json!({"ok": true})))
}

pub fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

use crate::api::{err500_wrap, e, require, AppState, Err};
use crate::db::*;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use chrono::Local;
use rusqlite::params;
use serde_json::{json, Map, Value};

// ---------- expenses ----------
pub async fn expenses_list(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let year = qstr(q.get("year").unwrap_or(&Value::Null));
    let rows = if year.is_empty() {
        query(&conn, "SELECT * FROM expenses ORDER BY date DESC", &[])
    } else {
        query(&conn, "SELECT * FROM expenses WHERE substr(ym,1,4)=?1 ORDER BY date DESC", params![year])
    };
    Ok(Json(arr(rows)))
}

pub async fn expense_save(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Map<String, Value>,
    id: Option<i64>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let date = qstr(body.get("date").unwrap_or(&Value::Null));
    if date.len() < 7 {
        return Err(e("Укажите дату расхода"));
    }
    let mut obj = body.clone();
    obj.remove("id");
    obj.insert("ym".into(), json!(&date[0..7]));
    match id {
        None => {
            let eid = insert_obj(&conn, "expenses", &obj).map_err(err500_wrap)?;
            audit(&conn, "expense", eid.to_string(), "create", &serde_json::to_string(&obj).unwrap_or_default());
            Ok(Json(json!({"id": eid})))
        }
        Some(eid) => {
            update_obj(&conn, "expenses", eid, &obj).map_err(err500_wrap)?;
            audit(&conn, "expense", eid.to_string(), "update", "");
            Ok(Json(json!({"ok": true})))
        }
    }
}

pub async fn expense_create(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    expense_save(State(st), headers, b, None).await
}

pub async fn expense_update(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(b): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    expense_save(State(st), headers, b, Some(id)).await
}

pub async fn expense_delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    conn.execute("DELETE FROM expenses WHERE id=?1", params![id]).map_err(err500_wrap)?;
    audit(&conn, "expense", id.to_string(), "delete", "");
    Ok(Json(json!({"ok": true})))
}

// ---------- finance summary ----------
pub fn months_of(year: i64) -> Vec<String> {
    (1..=12).map(|m| format!("{}-{:02}", year, m)).collect()
}

pub const MS_ALL: &str = "m.partner_id IN (SELECT id FROM partners WHERE archived=0)";

pub fn sql_esc(s: &str) -> String {
    s.replace('\'', "''")
}

pub fn finance_rows(conn: &rusqlite::Connection, year: i64, ms: &str) -> Vec<Map<String, Value>> {
    let mut rows = Vec::new();
    for ym in months_of(year) {
        let income: f64 = conn
            .query_row(
                &format!("SELECT COALESCE(SUM(m.md_income),0) FROM metrics m WHERE {} AND m.ym=?", ms),
                params![ym],
                |r| r.get(0),
            )
            .unwrap_or(0.0);
        let (vat_r, usn_r, salary) = fin_params_for(conn, &ym);
        let fixed: f64 = conn
            .query_row("SELECT COALESCE(SUM(amount),0) FROM expenses WHERE ym=?1 AND kind='fixed'", params![&ym], |r| r.get(0))
            .unwrap_or(0.0);
        let variable: f64 = conn
            .query_row("SELECT COALESCE(SUM(amount),0) FROM expenses WHERE ym=?1 AND kind='variable'", params![&ym], |r| r.get(0))
            .unwrap_or(0.0);
        let vat = income * vat_r;
        let usn = (income - vat) * usn_r;
        let fot = salary + fixed;
        let profit = income - vat - usn - fot - variable;
        rows.push(
            json!({
                "ym": ym, "income": r2(income), "vat": r2(vat), "usn": r2(usn),
                "fot": r2(fot), "extra": r2(variable), "profit": r2(profit),
                "roi": if income > 0.0 { r2(profit / income * 100.0) } else { Value::Null },
                "vat_rate": vat_r, "usn_rate": usn_r,
            })
            .as_object()
            .unwrap()
            .clone(),
        );
    }
    rows
}

pub fn r2(v: f64) -> Value {
    Value::from((v * 100.0).round() / 100.0)
}

pub async fn finance_summary(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let rows = finance_rows(&conn, year, MS_ALL);
    let mut tot = json!({"income":0.0,"vat":0.0,"usn":0.0,"fot":0.0,"extra":0.0,"profit":0.0});
    for r in &rows {
        for k in ["income", "vat", "usn", "fot", "extra", "profit"] {
            let cur = tot[k].as_f64().unwrap_or(0.0) + r[k].as_f64().unwrap_or(0.0);
            tot[k] = r2(cur);
        }
    }
    let income = tot["income"].as_f64().unwrap_or(0.0);
    tot["roi"] = if income > 0.0 { r2(tot["profit"].as_f64().unwrap_or(0.0) / income * 100.0) } else { Value::Null };
    // точка безубыточности по последнему месяцу с данными параметров
    let (vat_r, usn_r, salary) = fin_params_for(&conn, &format!("{}-12", year));
    let fixed_extra: f64 = conn
        .query_row("SELECT COALESCE(SUM(amount),0) FROM expenses WHERE substr(ym,1,4)=?1 AND kind='fixed'", params![year.to_string()], |r| r.get(0))
        .unwrap_or(0.0);
    let month_fixed = fixed_extra / 12.0;
    let denom = (1.0 - vat_r) * (1.0 - usn_r);
    let be = if denom > 0.0 { (salary + month_fixed) / denom } else { 0.0 };
    // доходы по партнёрам
    let by_partner = query(
        &conn,
        "SELECT p.id, p.company, s.name AS status_name,
         COALESCE(SUM(m.turnover),0) AS turnover, COALESCE(SUM(m.md_income),0) AS md_income
         FROM partners p LEFT JOIN metrics m ON m.partner_id=p.id AND substr(m.ym,1,4)=?1
         LEFT JOIN partner_statuses s ON s.id=p.status_id
         WHERE p.archived=0 GROUP BY p.id ORDER BY md_income DESC",
        params![year.to_string()],
    );
    Ok(Json(json!({"year": year, "months": rows, "total": tot, "breakeven_month": r2(be), "by_partner": by_partner})))
}

pub async fn finance_plan_calc(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let target_profit: f64 = qstr(q.get("target_profit").unwrap_or(&Value::Null)).parse().unwrap_or(0.0);
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let (vat_r, usn_r, salary) = fin_params_for(&conn, &format!("{}-12", year));
    let fixed_year: f64 = conn
        .query_row("SELECT COALESCE(SUM(amount),0) FROM expenses WHERE substr(ym,1,4)=?1 AND kind='fixed'", params![year.to_string()], |r| r.get(0))
        .unwrap_or(0.0);
    let variable_year: f64 = conn
        .query_row("SELECT COALESCE(SUM(amount),0) FROM expenses WHERE substr(ym,1,4)=?1 AND kind='variable'", params![year.to_string()], |r| r.get(0))
        .unwrap_or(0.0);
    let costs = salary * 12.0 + fixed_year + variable_year;
    let denom = (1.0 - vat_r) * (1.0 - usn_r);
    let required = if denom > 0.0 { (costs + target_profit) / denom } else { 0.0 };
    Ok(Json(json!({"vat_rate": vat_r, "usn_rate": usn_r, "costs_year": r2(costs), "required_income_year": r2(required)})))
}

// ---------- dashboard ----------
pub async fn dashboard(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let ys = year.to_string();
    let prev: i64 = year - 1;
    let region = qstr(q.get("region").unwrap_or(&Value::Null));
    let status = qstr(q.get("status").unwrap_or(&Value::Null));
    let month = qstr(q.get("month").unwrap_or(&Value::Null));
    let this_year = year == Local::now().format("%Y").to_string().parse::<i64>().unwrap_or(0);
    let sel_month: i64 = match month.parse::<i64>() {
        Ok(m) if (1..=12).contains(&m) => m,
        _ => {
            if this_year {
                Local::now().format("%m").to_string().parse().unwrap_or(12)
            } else {
                12
            }
        }
    };
    let ym_sel = format!("{}-{:02}", year, sel_month);
    let ym_prev_sel = format!("{}-{:02}", prev, sel_month);
    let pscope = format!(
        "SELECT pp.id FROM partners pp LEFT JOIN partner_statuses ss ON ss.id=pp.status_id WHERE pp.archived=0{}{}",
        if region.is_empty() { String::new() } else { format!(" AND pp.region='{}'", sql_esc(&region)) },
        if status.is_empty() { String::new() } else { format!(" AND ss.name='{}'", sql_esc(&status)) },
    );
    let ms = format!("m.partner_id IN ({})", pscope);

    // Блок 1: сеть
    let status_counts = query(
        &conn,
        &format!("SELECT COALESCE(ss.name,'—') AS name, COUNT(*) AS cnt FROM partners pp LEFT JOIN partner_statuses ss ON ss.id=pp.status_id WHERE pp.id IN ({}) GROUP BY ss.name", pscope),
        &[],
    );
    let total_partners: i64 = conn
        .query_row(&format!("SELECT COUNT(*) FROM partners WHERE id IN ({})", pscope), [], |r| r.get(0))
        .unwrap_or(0);
    let active_partners: i64 = conn
        .query_row(
            &format!("SELECT COUNT(DISTINCT m.partner_id) FROM metrics m WHERE {} AND m.ym>=?1 AND m.ym<=?2 AND (m.new_clients>0 OR m.md_income>0)", ms),
            params![format!("{}-01", year), ym_sel], |r| r.get(0)).unwrap_or(0);
    let potential: i64 = conn
        .query_row(
            &format!("SELECT COUNT(*) FROM partners pp JOIN partner_statuses ss ON ss.id=pp.status_id WHERE pp.id IN ({}) AND ss.sort_order=0", pscope),
            [], |r| r.get(0)).unwrap_or(0);

    // Блок 2: клиенты
    let agg = |ym_from: &str, ym_to: &str| -> Map<String, Value> {
        query_one(
            &conn,
            &format!(
                "SELECT COALESCE(SUM(m.new_clients),0) AS new_clients, COALESCE(SUM(m.active_clients),0) AS active_clients,
                 COALESCE(SUM(m.licenses),0) AS licenses, COALESCE(SUM(m.turnover),0) AS turnover, COALESCE(SUM(m.md_income),0) AS md_income
                 FROM metrics m WHERE {} AND m.ym>=?1 AND m.ym<=?2", ms),
            params![ym_from, ym_to],
        )
        .unwrap_or_else(|| json!({"new_clients":0,"active_clients":0,"licenses":0,"turnover":0,"md_income":0}).as_object().unwrap().clone())
    };
    let y = agg(&format!("{}-01", year), &ym_sel);
    let yp = agg(&format!("{}-01", prev), &ym_prev_sel);
    let m_cur = agg(&ym_sel, &ym_sel);
    let q_of = (sel_month - 1) / 3 + 1;
    let cq = agg(&format!("{}-{:02}", year, (q_of - 1) * 3 + 1), &ym_sel);

    // Блок 3: финансы (доход — в рамках фильтра, расходы — отдел целиком)
    let frows = finance_rows(&conn, year, &ms);
    let mut fin = json!({"income":0.0,"vat":0.0,"usn":0.0,"fot":0.0,"extra":0.0,"profit":0.0,"turnover":0.0});
    for r in &frows {
        if qstr(r.get("ym").unwrap_or(&Value::Null)) > ym_sel {
            continue;
        }
        for k in ["income", "vat", "usn", "fot", "extra", "profit"] {
            fin[k] = r2(fin[k].as_f64().unwrap_or(0.0) + r[k].as_f64().unwrap_or(0.0));
        }
    }
    fin["turnover"] = r2(fnum(y.get("turnover").unwrap_or(&Value::Null)));
    let income_f = fin["income"].as_f64().unwrap_or(0.0);
    fin["roi"] = if income_f > 0.0 { r2(fin["profit"].as_f64().unwrap_or(0.0) / income_f * 100.0) } else { Value::Null };

    // Блок 4: планы
    let plan_clients: f64 = conn
        .query_row(&("SELECT COALESCE(SUM(pl.value),0) FROM plans pl JOIN partners pp ON pp.id=pl.partner_id WHERE pl.period=?1 AND pl.metric='new_clients' AND pp.id IN (".to_string() + &pscope + ")"), params![ys], |r| r.get(0))
        .unwrap_or(0.0);
    let plan_turnover: f64 = conn
        .query_row(&("SELECT COALESCE(SUM(pl.value),0) FROM plans pl JOIN partners pp ON pp.id=pl.partner_id WHERE pl.period=?1 AND pl.metric='turnover' AND pp.id IN (".to_string() + &pscope + ")"), params![ys], |r| r.get(0))
        .unwrap_or(0.0);
    let plan_income: f64 = conn
        .query_row(&("SELECT COALESCE(SUM(pl.value),0) FROM plans pl JOIN partners pp ON pp.id=pl.partner_id WHERE pl.period=?1 AND pl.metric='md_income' AND pp.id IN (".to_string() + &pscope + ")"), params![ys], |r| r.get(0))
        .unwrap_or(0.0);

    // Блок 5: контроль
    let overdue_tasks = query(
        &conn,
        &format!("SELECT t.id, t.title, t.due_partner, p.company FROM tasks t LEFT JOIN partners p ON p.id=t.partner_id
         WHERE t.due_partner<>'' AND t.due_partner<date('now') AND t.status NOT IN ('done','canceled')
           AND (t.partner_id IS NULL OR t.partner_id IN ({})) ORDER BY t.due_partner LIMIT 50", pscope),
        &[],
    );
    let no_sales = query(
        &conn,
        &format!("SELECT p.id, p.company FROM partners p WHERE p.id IN ({}) AND p.start_date<>'' AND p.start_date<=date('now','-60 days')
         AND NOT EXISTS(SELECT 1 FROM metrics m WHERE m.partner_id=p.id AND m.ym>=strftime('%Y-%m','now','-2 months')) LIMIT 50", pscope),
        &[],
    );
    let mut filters = Map::new();
    if !region.is_empty() { filters.insert("region".into(), json!(region)); }
    if !status.is_empty() { filters.insert("status".into(), json!(status)); }
    let low_plan: Vec<Value> = crate::api::partners_with_stats(&conn, year, &filters)
        .into_iter()
        .filter(|r| {
            let plan = fnum(r.get("plan_new_clients").unwrap_or(&Value::Null));
            plan > 0.0 && fnum(r.get("plan_pct").unwrap_or(&Value::Null)) < 70.0
        })
        .map(|r| json!({"id": r.get("id"), "company": qstr(r.get("company").unwrap_or(&Value::Null)), "pct": r.get("plan_pct")}))
        .collect();
    let cert_warning = query(
        &conn,
        &format!("SELECT p.id, p.company, p.cert_expiry FROM partners p WHERE p.id IN ({}) AND p.cert_expiry<>'' AND p.cert_expiry<=date('now','+90 days') ORDER BY p.cert_expiry LIMIT 50", pscope),
        &[],
    );

    // графики
    let series = |col: &str, yv: i64| -> Vec<Value> {
        (1..=12)
            .map(|m| {
                let ym = format!("{}-{:02}", yv, m);
                let v: f64 = conn
                    .query_row(
                        &format!("SELECT COALESCE(SUM({}),0) FROM metrics m WHERE {} AND m.ym=?", col, ms),
                        params![ym], |r| r.get(0))
                    .unwrap_or(0.0);
                r2(v)
            })
            .collect()
    };
    let months = months_of(year);
    let profit_series: Vec<Value> = frows.iter().map(|r| r["profit"].clone()).collect();
    let expense_series: Vec<Value> = frows.iter().map(|r| r2(r["fot"].as_f64().unwrap_or(0.0) + r["extra"].as_f64().unwrap_or(0.0))).collect();
    let fin_prev = finance_rows(&conn, prev, &ms);
    let prev_year: Vec<Value> = fin_prev.iter().map(|r| r["income"].clone()).collect();

    Ok(Json(json!({
        "year": year, "month": sel_month,
        "network": {"total": total_partners, "active": active_partners, "potential": potential, "statuses": status_counts},
        "clients": {"new_year": y.get("new_clients"), "new_month": m_cur.get("new_clients"), "new_quarter": cq.get("new_clients"),
                     "active": y.get("active_clients"), "new_prev_year": yp.get("new_clients"),
                     "monthly": series("m.new_clients", year)},
        "finance": fin,
        "finance_series": {"months": months, "income": series("m.md_income", year), "turnover": series("m.turnover", year),
                            "profit": profit_series, "expenses": expense_series, "income_prev_year": prev_year,
                            "months_prev": months_of(prev)},
        "plans": {"clients_plan": r2(plan_clients), "clients_fact": y.get("new_clients"),
                   "turnover_plan": r2(plan_turnover), "turnover_fact": y.get("turnover"),
                   "income_plan": r2(plan_income), "income_fact": y.get("md_income")},
        "control": {"overdue_tasks": overdue_tasks, "no_sales": no_sales, "low_plan": low_plan, "cert_warning": cert_warning},
        "alerts": {"overdue": overdue_tasks.len(), "no_sales": no_sales.len(), "low": low_plan.len(), "certs": cert_warning.len()}
    })))
}

pub async fn finance_compare(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let prev = year - 1;
    let cur = finance_rows(&conn, year, MS_ALL);
    let pr = finance_rows(&conn, prev, MS_ALL);
    let quarters = |rows: &Vec<Map<String, Value>>| -> Vec<Value> {
        (1..=4)
            .map(|qn| {
                let mut acc = json!({"income":0.0,"vat":0.0,"usn":0.0,"fot":0.0,"extra":0.0,"profit":0.0});
                for r in rows {
                    let mth: i64 = qstr(r.get("ym").unwrap_or(&Value::Null)).get(5..7).unwrap_or("01").parse().unwrap_or(1);
                    if (mth - 1) / 3 + 1 == qn {
                        for k in ["income", "vat", "usn", "fot", "extra", "profit"] {
                            acc[k] = r2(acc[k].as_f64().unwrap_or(0.0) + r[k].as_f64().unwrap_or(0.0));
                        }
                    }
                }
                let inc = acc["income"].as_f64().unwrap_or(0.0);
                acc["roi"] = if inc > 0.0 { r2(acc["profit"].as_f64().unwrap_or(0.0) / inc * 100.0) } else { Value::Null };
                acc["q"] = json!(qn);
                acc
            })
            .collect()
    };
    let qc = quarters(&cur);
    let qp = quarters(&pr);
    Ok(Json(json!({
        "year": year, "prev": prev,
        "months_cur": arr(cur), "months_prev": arr(pr),
        "quarters_cur": qc, "quarters_prev": qp
    })))
}

// ---------- analytics ----------
pub async fn analytics(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500_wrap)?;
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let ys = year.to_string();

    let partners = crate::api::partners_with_stats(&conn, year, &Map::new());
    let n_partners = partners.len() as f64;
    let new_this_year: i64 = conn
        .query_row("SELECT COUNT(*) FROM partners WHERE archived=0 AND substr(created_at,1,4)=?1", params![ys], |r| r.get(0))
        .unwrap_or(0);
    let inactive: i64 = conn.query_row("SELECT COUNT(*) FROM partners WHERE archived=1", [], |r| r.get(0)).unwrap_or(0);

    // переходы между статусами
    let transitions = query(
        &conn,
        "SELECT from_status, to_status, COUNT(*) AS cnt FROM status_history WHERE substr(changed_at,1,4)=?1 GROUP BY from_status,to_status",
        params![ys],
    );
    let avg_days_between = |a: &str, b: &str| -> Value {
        let v: Option<f64> = conn
            .query_row(
                "WITH f AS (SELECT partner_id, MIN(changed_at) t1 FROM status_history WHERE to_status=?1 GROUP BY partner_id),
                        s AS (SELECT partner_id, MIN(changed_at) t2 FROM status_history WHERE to_status=?2 GROUP BY partner_id)
                 SELECT AVG(julianday(s.t2)-julianday(f.t1)) FROM f JOIN s ON s.partner_id=f.partner_id WHERE s.t2>=f.t1",
                params![a, b],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        v.map(|x| r2(x)).unwrap_or(Value::Null)
    };
    let conv = |from: &str, to: &str| -> Value {
        let nf: i64 = conn.query_row("SELECT COUNT(DISTINCT partner_id) FROM status_history WHERE to_status=?1", params![from], |r| r.get(0)).unwrap_or(0);
        let nt: i64 = conn.query_row("SELECT COUNT(DISTINCT partner_id) FROM status_history WHERE to_status=?1", params![to], |r| r.get(0)).unwrap_or(0);
        if nf > 0 { r2(nt as f64 / nf as f64 * 100.0) } else { Value::Null }
    };

    // удержание/отток: активные в прошлом году vs в этом
    let active_prev: i64 = conn
        .query_row("SELECT COUNT(DISTINCT m.partner_id) FROM metrics m JOIN partners p ON p.id=m.partner_id AND p.archived=0 WHERE substr(m.ym,1,4)=?1 AND (m.new_clients>0 OR m.md_income>0)", params![(year-1).to_string()], |r| r.get(0)).unwrap_or(0);
    let retained: i64 = conn
        .query_row("SELECT COUNT(DISTINCT m.partner_id) FROM metrics m JOIN partners p ON p.id=m.partner_id AND p.archived=0 WHERE substr(m.ym,1,4)=?1 AND m.partner_id IN (SELECT partner_id FROM metrics WHERE substr(ym,1,4)=?2 AND (new_clients>0 OR md_income>0)) AND (m.new_clients>0 OR m.md_income>0)", params![ys, (year-1).to_string()], |r| r.get(0)).unwrap_or(0);
    let active_now: i64 = conn
        .query_row("SELECT COUNT(DISTINCT m.partner_id) FROM metrics m JOIN partners p ON p.id=m.partner_id AND p.archived=0 WHERE substr(m.ym,1,4)=?1 AND (m.new_clients>0 OR m.md_income>0)", params![ys], |r| r.get(0)).unwrap_or(0);

    let total_income: f64 = conn
        .query_row("SELECT COALESCE(SUM(md_income),0) FROM metrics m JOIN partners p ON p.id=m.partner_id AND p.archived=0 WHERE substr(m.ym,1,4)=?1", params![ys], |r| r.get(0)).unwrap_or(0.0);
    let total_clients: f64 = conn
        .query_row("SELECT COALESCE(SUM(new_clients),0) FROM metrics m JOIN partners p ON p.id=m.partner_id AND p.archived=0 WHERE substr(m.ym,1,4)=?1", params![ys], |r| r.get(0)).unwrap_or(0.0);

    let on_plan: f64 = partners.iter().filter(|r| fnum(r.get("plan_new_clients").unwrap_or(&Value::Null)) > 0.0 && fnum(r.get("plan_pct").unwrap_or(&Value::Null)) >= 100.0).count() as f64;
    let with_plan: f64 = partners.iter().filter(|r| fnum(r.get("plan_new_clients").unwrap_or(&Value::Null)) > 0.0).count() as f64;

    // Health Score
    let weights_s = get_setting(&conn, "health_weights", "{}");
    let w: Map<String, Value> = serde_json::from_str(&weights_s).unwrap_or_else(|_| json!({"plan":30,"trend":15,"regularity":15,"cert":10,"tasks":15,"income_trend":15}).as_object().unwrap().clone());
    let mut health = Vec::new();
    let cert_days: Vec<i64> = get_setting(&conn, "cert_warn_days", "90,30,7")
        .split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let _ = cert_days;
    for p in &partners {
        let pid = fnum(p.get("id").unwrap_or(&Value::Null)) as i64;
        let ms = query(&conn, "SELECT * FROM metrics WHERE partner_id=?1 AND substr(ym,1,4)=?2 ORDER BY ym", params![pid, ys]);
        let mut score = 0.0f64;
        let mut wsum = 0.0f64;
        // план
        let plan = fnum(p.get("plan_new_clients").unwrap_or(&Value::Null));
        if plan > 0.0 {
            let pct = fnum(p.get("plan_pct").unwrap_or(&Value::Null));
            score += w.get("plan").map(fnum).unwrap_or(30.0) * (pct / 100.0).min(1.0);
            wsum += w.get("plan").map(fnum).unwrap_or(30.0);
        }
        if !ms.is_empty() {
            let vals: Vec<f64> = ms.iter().map(|m| fnum(m.get("new_clients").unwrap_or(&Value::Null))).collect();
            let inc: Vec<f64> = ms.iter().map(|m| fnum(m.get("md_income").unwrap_or(&Value::Null))).collect();
            let months_with_data = ms.len();
            // trend: последние 3 мес vs предыдущие
            if vals.len() >= 2 {
                let last: f64 = vals.iter().rev().take(3).sum();
                let n_last = vals.iter().rev().take(3).count() as f64;
                let prev: Vec<&f64> = vals.iter().rev().skip(3).take(3).collect();
                if !prev.is_empty() {
                    let psum: f64 = prev.iter().map(|x| **x).sum();
                    let avg_l = last / n_last;
                    let avg_p = psum / prev.len() as f64;
                    let t = if avg_p > 0.0 { ((avg_l / avg_p).min(2.0) / 2.0) } else if avg_l > 0.0 { 1.0 } else { 0.0 };
                    score += w.get("trend").map(fnum).unwrap_or(15.0) * t;
                    wsum += w.get("trend").map(fnum).unwrap_or(15.0);
                }
            }
            // regularity: доля месяцев с продажами
            let with_sales = vals.iter().filter(|v| **v > 0.0).count() as f64;
            let months_in_year = if ys == Local::now().format("%Y").to_string() {
                Local::now().format("%m").to_string().parse::<f64>().unwrap_or(12.0)
            } else {
                12.0
            };
            let months_eval = months_in_year.min(months_with_data.max(1) as f64).max(1.0);
            let reg = (with_sales / months_eval).min(1.0);
            score += w.get("regularity").map(fnum).unwrap_or(15.0) * reg;
            wsum += w.get("regularity").map(fnum).unwrap_or(15.0);
            // income trend
            let sum_all: f64 = inc.iter().sum();
            if sum_all > 0.0 {
                let half = inc.len() / 2;
                if half > 0 {
                    let a: f64 = inc[..half].iter().sum::<f64>() / half as f64;
                    let b: f64 = inc[half..].iter().sum::<f64>() / (inc.len() - half) as f64;
                    let t = if a > 0.0 { ((b / a).min(2.0) / 2.0) } else { 1.0 };
                    score += w.get("income_trend").map(fnum).unwrap_or(15.0) * t;
                    wsum += w.get("income_trend").map(fnum).unwrap_or(15.0);
                }
            }
        }
        // cert
        let cs = qstr(p.get("cert_status").unwrap_or(&Value::Null));
        if cs == "valid" || cs == "expired" || cs == "none" {
            let cv = match cs.as_str() {
                "valid" => 1.0,
                "expired" => 0.0,
                _ => 0.5,
            };
            score += w.get("cert").map(fnum).unwrap_or(10.0) * cv;
            wsum += w.get("cert").map(fnum).unwrap_or(10.0);
        }
        // tasks
        let (td, tt): (i64, i64) = conn
            .query_row(
                "SELECT SUM(CASE WHEN status='done' THEN 1 ELSE 0 END), COUNT(*) FROM tasks WHERE partner_id=?1",
                params![pid], |r| Ok((r.get::<_, Option<i64>>(0)?.unwrap_or(0), r.get(1)?)))
            .unwrap_or((0, 0));
        if tt > 0 {
            score += w.get("tasks").map(fnum).unwrap_or(15.0) * (td as f64 / tt as f64);
            wsum += w.get("tasks").map(fnum).unwrap_or(15.0);
        }
        health.push(json!({
            "id": pid, "company": qstr(p.get("company").unwrap_or(&Value::Null)),
            "score": if wsum > 0.0 { r2(score / wsum * 100.0) } else { Value::Null },
            "data_available": wsum > 0.0
        }));
    }

    let top: Vec<Value> = {
        let mut v: Vec<&Map<String, Value>> = partners.iter().collect();
        v.sort_by(|a, b| fnum(b.get("md_income_year").unwrap_or(&Value::Null)).total_cmp(&fnum(a.get("md_income_year").unwrap_or(&Value::Null))));
        v.iter().take(10)
            .map(|p| json!({"id": p.get("id"), "company": qstr(p.get("company").unwrap_or(&Value::Null)),
                            "md_income": p.get("md_income_year"), "plan_pct": p.get("plan_pct")}))
            .collect()
    };

    Ok(Json(json!({
        "year": year,
        "partners": {"total": partners.len(), "new_this_year": new_this_year, "inactive_archived": inactive,
                     "active": active_now, "avg_clients_per_partner": if active_now > 0 { r2(total_clients / active_now as f64) } else { Value::Null },
                     "avg_income_per_partner": if active_now > 0 { r2(total_income / active_now as f64) } else { Value::Null }},
        "transitions": transitions,
        "top_partners": top,
        "conversions": {
            "potential_to_bronze": conv("Potential", "Bronze"),
            "bronze_to_silver": conv("Bronze", "Silver"),
            "silver_to_gold": conv("Silver", "Gold"),
            "avg_days_potential_bronze": avg_days_between("Potential", "Bronze"),
            "avg_days_bronze_silver": avg_days_between("Bronze", "Silver"),
            "avg_days_silver_gold": avg_days_between("Silver", "Gold")
        },
        "retention": {"active_prev": active_prev, "retained": retained,
                       "retention_pct": if active_prev > 0 { r2(retained as f64 / active_prev as f64 * 100.0) } else { Value::Null },
                       "churn_pct": if active_prev > 0 { r2((active_prev - retained) as f64 / active_prev as f64 * 100.0) } else { Value::Null }},
        "plan_compliance": {"with_plan": with_plan as i64, "on_plan": on_plan as i64,
                             "pct": if with_plan > 0.0 { r2(on_plan / with_plan * 100.0) } else { Value::Null }},
        "health": health
    })))
}

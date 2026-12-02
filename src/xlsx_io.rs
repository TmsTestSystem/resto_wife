use crate::api::{err500_wrap as err500, e, is_valid_ym, require, AppState, Err};
use crate::db::*;
use crate::finance::finance_rows;
use axum::extract::{Multipart, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use calamine::{Reader, Xlsx};
use chrono::Local;
use rusqlite::params;
use rust_xlsxwriter::{Format, Workbook};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use sha2::{Digest, Sha256};

fn xlsx_resp(name: &str, mut wb: Workbook) -> Result<Response, Err> {
    let bytes = wb.save_to_buffer().map_err(err500)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}.xlsx\"", name)),
        ],
        bytes,
    )
        .into_response())
}

fn header_fmt() -> Format {
    Format::new().set_bold().set_font_color(rust_xlsxwriter::Color::White).set_background_color(rust_xlsxwriter::Color::RGB(0xB71C1C))
}

pub async fn export_partners(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Response, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let rows = crate::api::partners_with_stats(&conn, year, &Map::new());
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Реестр субдилеров").ok();
    let heads = ["ID","Компания","Город","Регион","Контактное лицо","Телефон","Email","Ответственный","Дата договора","Дата начала","Статус","Дата статуса","Целевой статус","Сертификат до","План клиентов","Факт клиентов","Выполнение, %","Просроч. задач","Комментарий"];
    for (c, h) in heads.iter().enumerate() {
        ws.write_string(0, c as u16, *h).map_err(err500)?;
    }
    for (r, p) in rows.iter().enumerate() {
        let g = |k: &str| qstr(p.get(k).unwrap_or(&Value::Null));
        let cells: Vec<String> = vec![
            qstr(p.get("id").unwrap_or(&Value::Null)), g("company"), g("city"), g("region"), g("contact_person"),
            g("phone"), g("email"), g("manager"), g("contract_date"), g("start_date"), g("status_name"), g("status_date"),
            g("target_status_name"), g("cert_expiry"),
            p.get("plan_new_clients").and_then(|v| v.as_f64()).map(|f| f.to_string()).unwrap_or_default(),
            p.get("fact_new_clients").and_then(|v| v.as_f64()).map(|f| f.to_string()).unwrap_or_default(),
            p.get("plan_pct").and_then(|v| v.as_f64()).map(|f| f.to_string()).unwrap_or_default(),
            qstr(p.get("overdue_tasks").unwrap_or(&Value::Null)), g("comment"),
        ];
        for (c, v) in cells.iter().enumerate() {
            ws.write_string((r + 1) as u32, c as u16, v).map_err(err500)?;
        }
    }
    xlsx_resp(&format!("restohub_partners_{}", year), wb)
}

pub async fn export_metrics(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Response, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let year = qstr(q.get("year").unwrap_or(&Value::Null));
    let year = if year.is_empty() { Local::now().format("%Y").to_string() } else { year };
    let rows = query(
        &conn,
        "SELECT m.ym, p.company, m.new_clients, m.active_clients, m.licenses, m.turnover, m.md_income
         FROM metrics m JOIN partners p ON p.id=m.partner_id WHERE substr(m.ym,1,4)=?1 ORDER BY p.company, m.ym",
        params![year],
    );
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Показатели").ok();
    for (c, h) in ["Период (ГГГГ-ММ)","Субдилер","Новые клиенты","Активные клиенты","Лицензии","Оборот","Доход $МД"].iter().enumerate() {
        ws.write_string(0, c as u16, *h).ok();
    }
    for (r, m) in rows.iter().enumerate() {
        ws.write_string((r + 1) as u32, 0, qstr(m.get("ym").unwrap_or(&Value::Null))).ok();
        ws.write_string((r + 1) as u32, 1, qstr(m.get("company").unwrap_or(&Value::Null))).ok();
        for (c, &k) in ["new_clients", "active_clients", "licenses", "turnover", "md_income"].iter().enumerate() {
            ws.write_number((r + 1) as u32, (c + 2) as u16, fnum(m.get(k).unwrap_or(&Value::Null))).ok();
        }
    }
    xlsx_resp(&format!("restohub_metrics_{}", year), wb)
}

pub async fn export_finance(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Response, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let rows = finance_rows(&conn, year, crate::finance::MS_ALL);
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Финансы").ok();
    for (c, h) in ["Месяц","Доход $МД","НДС","УСН","ФОТ","Доп. расходы","Прибыль","Рентабельность, %"].iter().enumerate() {
        ws.write_string(0, c as u16, *h).ok();
    }
    let mut tot = [0f64; 6];
    for (r, m) in rows.iter().enumerate() {
        ws.write_string((r + 1) as u32, 0, qstr(m.get("ym").unwrap_or(&Value::Null))).ok();
        for (c, &k) in ["income", "vat", "usn", "fot", "extra", "profit"].iter().enumerate() {
            let v = m.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
            tot[c] += v;
            ws.write_number((r + 1) as u32, (c + 1) as u16, v).ok();
        }
        match m.get("roi").and_then(|v| v.as_f64()) {
            Some(v) => { ws.write_number((r + 1) as u32, 7, v).ok(); }
            None => { ws.write_string((r + 1) as u32, 7, "—").ok(); }
        }
    }
    ws.write_string((rows.len() + 1) as u32, 0, "Итого").ok();
    for c in 0..6 {
        ws.write_number((rows.len() + 1) as u32, (c + 1) as u16, (tot[c] * 100.0).round() / 100.0).ok();
    }
    let _ = header_fmt();
    xlsx_resp(&format!("restohub_finance_{}", year), wb)
}

pub async fn export_full_report(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Response, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let mut wb = Workbook::new();
    // лист 1: реестр
    {
        let ws = wb.add_worksheet();
        ws.set_name("Реестр").ok();
        let rows = crate::api::partners_with_stats(&conn, year, &Map::new());
        for (c, h) in ["ID","Компания","Статус","Регион","План","Факт","Выполн.,%"].iter().enumerate() {
            ws.write_string(0, c as u16, *h).ok();
        }
        for (r, p) in rows.iter().enumerate() {
            ws.write_number((r + 1) as u32, 0, fnum(p.get("id").unwrap_or(&Value::Null))).ok();
            ws.write_string((r + 1) as u32, 1, qstr(p.get("company").unwrap_or(&Value::Null))).ok();
            ws.write_string((r + 1) as u32, 2, qstr(p.get("status_name").unwrap_or(&Value::Null))).ok();
            ws.write_string((r + 1) as u32, 3, qstr(p.get("region").unwrap_or(&Value::Null))).ok();
            ws.write_number((r + 1) as u32, 4, fnum(p.get("plan_new_clients").unwrap_or(&Value::Null))).ok();
            ws.write_number((r + 1) as u32, 5, fnum(p.get("fact_new_clients").unwrap_or(&Value::Null))).ok();
            ws.write_number((r + 1) as u32, 6, fnum(p.get("plan_pct").unwrap_or(&Value::Null))).ok();
        }
    }
    // лист 2: финансы
    {
        let ws = wb.add_worksheet();
        ws.set_name("Финансы").ok();
        for (c, h) in ["Месяц","Доход $МД","НДС","УСН","ФОТ","Доп.расходы","Прибыль"].iter().enumerate() {
            ws.write_string(0, c as u16, *h).ok();
        }
        for (r, m) in finance_rows(&conn, year, crate::finance::MS_ALL).iter().enumerate() {
            ws.write_string((r + 1) as u32, 0, qstr(m.get("ym").unwrap_or(&Value::Null))).ok();
            for (c, &k) in ["income", "vat", "usn", "fot", "extra", "profit"].iter().enumerate() {
                ws.write_number((r + 1) as u32, (c + 1) as u16, m.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0)).ok();
            }
        }
    }
    // лист 3: сертификаты
    {
        let ws = wb.add_worksheet();
        ws.set_name("Сертификаты").ok();
        for (c, h) in ["Компания","Выдан","Действует до","Статус"].iter().enumerate() {
            ws.write_string(0, c as u16, *h).ok();
        }
        let rows = query(
            &conn,
            "SELECT p.company, c.issued_at, c.valid_until, CASE WHEN c.valid_until='' OR c.valid_until IS NULL THEN '—' WHEN c.valid_until>=date('now') THEN 'действует' ELSE 'просрочен' END st
             FROM certifications c JOIN partners p ON p.id=c.partner_id ORDER BY c.valid_until",
            &[],
        );
        for (r, m) in rows.iter().enumerate() {
            for (c, &k) in ["company", "issued_at", "valid_until", "st"].iter().enumerate() {
                ws.write_string((r + 1) as u32, c as u16, qstr(m.get(k).unwrap_or(&Value::Null))).ok();
            }
        }
    }
    // лист 4: просроченные задачи
    {
        let ws = wb.add_worksheet();
        ws.set_name("Просроченные задачи").ok();
        for (c, h) in ["Задача","Партнёр","Срок","Статус"].iter().enumerate() {
            ws.write_string(0, c as u16, *h).ok();
        }
        let rows = query(
            &conn,
            "SELECT t.title, COALESCE(p.company,'') comp, t.due_partner, t.status FROM tasks t LEFT JOIN partners p ON p.id=t.partner_id
             WHERE t.due_partner<>'' AND t.due_partner<date('now') AND t.status NOT IN ('done','canceled') ORDER BY t.due_partner",
            &[],
        );
        for (r, m) in rows.iter().enumerate() {
            for (c, &k) in ["title", "comp", "due_partner", "status"].iter().enumerate() {
                ws.write_string((r + 1) as u32, c as u16, qstr(m.get(k).unwrap_or(&Value::Null))).ok();
            }
        }
    }
    xlsx_resp(&format!("restohub_report_{}", year), wb)
}


pub async fn export_plans(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Response, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let rows = crate::api::partners_with_stats(&conn, year, &Map::new());
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Планы и факты").ok();
    for (c, h) in ["ID","Субдилер","Статус",
        "Клиенты: план","Клиенты: факт","Клиенты: выполн.,%","Клиенты: прогноз",
        "Лицензии: план","Лицензии: факт","Лицензии: выполн.,%",
        "Оборот: план","Оборот: факт","Оборот: выполн.,%",
        "Доход $МД: план","Доход $МД: факт","Доход $МД: выполн.,%"].iter().enumerate() {
        ws.write_string(0, c as u16, *h).ok();
    }
    let months_elapsed = if year as usize == Local::now().format("%Y").to_string().parse::<usize>().unwrap_or(0) {
        Local::now().format("%m").to_string().parse::<f64>().unwrap_or(1.0)
    } else { 12.0 };
    for (r, p) in rows.iter().enumerate() {
        let pid = fnum(p.get("id").unwrap_or(&Value::Null)) as i64;
        let get_plan = |metric: &str| -> f64 {
            conn.query_row("SELECT COALESCE(value,0) FROM plans WHERE partner_id=?1 AND period=?2 AND metric=?3",
                params![pid, year.to_string(), metric], |row| row.get(0)).unwrap_or(0.0)
        };
        let facts: (f64, f64, f64, f64) = conn.query_row(
            "SELECT COALESCE(SUM(new_clients),0),COALESCE(SUM(licenses),0),COALESCE(SUM(turnover),0),COALESCE(SUM(md_income),0) FROM metrics WHERE partner_id=?1 AND substr(ym,1,4)=?2",
            params![pid, year.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))).unwrap_or((0.0,0.0,0.0,0.0));
        let plan_new = get_plan("new_clients");
        let plan_lic = get_plan("licenses");
        let plan_turn = get_plan("turnover");
        let plan_inc = get_plan("md_income");
        let pct = |f: f64, pl: f64| -> String { if pl > 0.0 { format!("{:.1}", f / pl * 100.0) } else { String::new() } };
        let fc = if months_elapsed > 0.0 { facts.0 / months_elapsed * 12.0 } else { 0.0 };
        let cells: Vec<String> = vec![
            pid.to_string(), qstr(p.get("company").unwrap_or(&Value::Null)), qstr(p.get("status_name").unwrap_or(&Value::Null)),
            (if plan_new>0.0 {plan_new.to_string()} else {String::new()}), facts.0.to_string(), pct(facts.0, plan_new), format!("{:.1}", fc),
            (if plan_lic>0.0 {plan_lic.to_string()} else {String::new()}), facts.1.to_string(), pct(facts.1, plan_lic),
            (if plan_turn>0.0 {plan_turn.to_string()} else {String::new()}), facts.2.to_string(), pct(facts.2, plan_turn),
            (if plan_inc>0.0 {plan_inc.to_string()} else {String::new()}), facts.3.to_string(), pct(facts.3, plan_inc),
        ];
        for (c, v) in cells.iter().enumerate() {
            ws.write_string((r + 1) as u32, c as u16, v).ok();
        }
    }
    xlsx_resp(&format!("restohub_plans_{}", year), wb)
}

pub async fn export_funnel(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Map<String, Value>>,
) -> Result<Response, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let year: i64 = qstr(q.get("year").unwrap_or(&Value::Null))
        .parse()
        .unwrap_or_else(|_| Local::now().format("%Y").to_string().parse().unwrap());
    let stages = query(&conn, "SELECT s.*, COUNT(DISTINCT e.lead_id) AS cnt FROM funnel_stages s
        LEFT JOIN lead_events e ON e.stage_id=s.id AND substr(e.event_date,1,4)=?1
        GROUP BY s.id ORDER BY s.sort_order", params![year.to_string()]);
    let mut wb = Workbook::new();
    {
        let ws = wb.add_worksheet();
        ws.set_name("Этапы").ok();
        for (c, hh) in ["Этап","Кол-во за год","Конверсия от пред.,%"].iter().enumerate() {
            ws.write_string(0, c as u16, *hh).ok();
        }
        let mut prev: Option<f64> = None;
        for (r, s) in stages.iter().enumerate() {
            let cnt = fnum(s.get("cnt").unwrap_or(&Value::Null));
            let is_loss = fnum(s.get("is_loss").unwrap_or(&Value::Null));
            let conv = if is_loss == 0.0 { match prev { Some(p) if p > 0.0 => format!("{:.1}", cnt / p * 100.0), _ => String::new() } } else { String::new() };
            if is_loss == 0.0 { prev = Some(cnt); }
            ws.write_string((r + 1) as u32, 0, qstr(s.get("name").unwrap_or(&Value::Null))).ok();
            ws.write_number((r + 1) as u32, 1, cnt).ok();
            ws.write_string((r + 1) as u32, 2, conv).ok();
        }
    }
    {
        let ws = wb.add_worksheet();
        ws.set_name("Лиды").ok();
        for (c, hh) in ["Компания","Регион","Контакт","Источник","Первый контакт","Текущий этап","Дата этапа","Причина отказа","Следующий шаг","Менеджер","Комментарий"].iter().enumerate() {
            ws.write_string(0, c as u16, *hh).ok();
        }
        let leads = query(&conn, "SELECT l.*, s.name AS stage_name FROM leads l LEFT JOIN funnel_stages s ON s.id=l.current_stage_id WHERE l.archived=0 ORDER BY l.id", &[]);
        for (r, m) in leads.iter().enumerate() {
            for (c, k) in ["company","region","contact","source","first_contact","stage_name","stage_date","reject_reason","next_step","manager","comment"].iter().enumerate() {
                ws.write_string((r + 1) as u32, c as u16, qstr(m.get(*k).unwrap_or(&Value::Null))).ok();
            }
        }
    }
    xlsx_resp(&format!("restohub_funnel_{}", year), wb)
}

// ---------- import ----------
fn alias(s: &str) -> String {
    s.trim().to_lowercase().replace(['.', '(', ')', '"', '»', '«'], "").to_string()
}

fn map_headers(kind: &str, heads: &[String]) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let dict: &[(&str, &[&str])] = match kind {
        "partners" => &[
            ("id", &["id", "код", "идентификатор"]),
            ("company", &["компания", "название", "субдилер", "партнёр", "партнер", "компания субдилера"]),
            ("city", &["город"]),
            ("region", &["регион"]),
            ("contact_person", &["контактное лицо", "контакт", "фио", "контактный лицо"]),
            ("phone", &["телефон", "тел"]),
            ("email", &["email", "почта", "электронная почта"]),
            ("manager", &["ответственный", "менеджер", "ответственный менеджер"]),
            ("contract_date", &["дата договора", "договор"]),
            ("start_date", &["дата начала", "начало работы", "дата начала работы"]),
            ("status", &["статус"]),
            ("target_status", &["целевой статус"]),
            ("cert_expiry", &["сертификат до", "дата окончания сертификата", "окончание сертификата"]),
            ("plan_new_clients", &["план клиентов", "план", "годовая цель", "план новых клиентов"]),
            ("comment", &["комментарий", "примечание"]),
        ],
        "metrics" => &[
            ("id", &["id", "id субдилера", "код"]),
            ("company", &["субдилер", "компания", "партнёр", "партнер"]),
            ("ym", &["период", "месяц", "год-месяц", "ym", "дата"]),
            ("year", &["год"]),
            ("month", &["месяц №", "месяц_no"]),
            ("new_clients", &["новые клиенты", "новых клиентов", "клиенты"]),
            ("active_clients", &["активные клиенты"]),
            ("licenses", &["лицензии"]),
            ("turnover", &["оборот"]),
            ("md_income", &["доход мд", "доход $мд", "доход $md", "доход мастера", "md"]),
        ],
        _ => &[],
    };
    for (h_idx, h) in heads.iter().enumerate() {
        let ha = alias(h);
        for (field, names) in dict {
            if names.iter().any(|n| alias(n) == ha) && !m.contains_key(*field) {
                m.insert(field.to_string(), h_idx.to_string());
            }
        }
    }
    m
}

pub async fn import_preview(
    State(st): State<AppState>,
    headers: HeaderMap,
    mut mp: Multipart,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let mut kind = String::new();
    let mut data: Vec<u8> = Vec::new();
    let mut fname = String::new();
    while let Some(f) = mp.next_field().await.map_err(err500)? {
        match f.name().unwrap_or("") {
            "kind" => kind = f.text().await.unwrap_or_default(),
            "file" => {
                fname = f.file_name().unwrap_or("file.xlsx").to_string();
                data = f.bytes().await.map_err(err500)?.to_vec();
            }
            _ => {}
        }
    }
    if data.is_empty() || kind != "partners" && kind != "metrics" {
        return Err(e("Загрузите XLSX-файл и выберите тип данных"));
    }
    let mut book = Xlsx::new(std::io::Cursor::new(&data[..]))
        .map_err(|_| (StatusCode::BAD_REQUEST, "Не удалось прочитать файл. Ожидается формат .xlsx".to_string()))?;
    let sheet_name = book.sheet_names().first().cloned().ok_or((StatusCode::BAD_REQUEST, "В файле нет листов".to_string()))?;
    let range: calamine::Range<calamine::Data> = book
        .worksheet_range(&sheet_name)
        .map_err(|_| (StatusCode::BAD_REQUEST, "Не удалось прочитать лист".to_string()))?;
    let mut rows_it = range.rows();
    let head_row: Vec<calamine::Data> = rows_it.next().map(|r| r.to_vec()).unwrap_or_default();
    let heads: Vec<String> = head_row.iter().map(|c| c.to_string()).collect();
    let colmap = map_headers(&kind, &heads);
    if colmap.is_empty() {
        return Err(e("Не удалось распознать столбцы. Проверьте заголовки первого ряда."));
    }
    let colidx = |k: &str| colmap.get(k).and_then(|v| v.parse::<usize>().ok());

    let conn = st.db.get().map_err(err500)?;
    let statuses: HashMap<String, i64> = query(&conn, "SELECT id,name FROM partner_statuses", &[])
        .into_iter()
        .map(|s| (qstr(s.get("name").unwrap_or(&Value::Null)).to_lowercase(), fnum(s.get("id").unwrap_or(&Value::Null)) as i64))
        .collect();
    let names: HashMap<String, i64> = query(&conn, "SELECT id,company FROM partners", &[])
        .into_iter()
        .map(|s| (qstr(s.get("company").unwrap_or(&Value::Null)).to_lowercase(), fnum(s.get("id").unwrap_or(&Value::Null)) as i64))
        .collect();

    fn cell(c: &calamine::Data) -> String {
        c.to_string().trim().to_string()
    }
    let mut parsed: Vec<Value> = Vec::new();
    let mut errors: Vec<Value> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut row_no = 1;
    let mut existing_partner_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut existing_metric_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (ridx, row) in rows_it.enumerate() {
        row_no = ridx + 2;
        let get = |k: &str| -> String {
            colidx(k).map(|i| cell(row.get(i).unwrap_or(&calamine::Data::Empty))).unwrap_or_default()
        };
        if kind == "partners" {
            let company = get("company");
            if company.is_empty() {
                continue;
            }
            let idv = get("id").parse::<i64>().ok();
            let known = match idv {
                Some(i) => names.values().any(|v| *v == i),
                None => names.contains_key(&company.to_lowercase()),
            };
            let dup = if !seen.insert(format!("p:{}", company.to_lowercase())) {
                errors.push(json!({"row": row_no, "error": "Дубль в файле: такая компания уже встречается выше"}));
                true
            } else {
                false
            };
            parsed.push(json!({
                "row": row_no, "id": idv, "company": company, "city": get("city"), "region": get("region"),
                "contact_person": get("contact_person"), "phone": get("phone"), "email": get("email"),
                "manager": get("manager"), "contract_date": norm_date(&get("contract_date")),
                "start_date": norm_date(&get("start_date")), "status": get("status"),
                "target_status": get("target_status"), "cert_expiry": norm_date(&get("cert_expiry")),
                "plan_new_clients": fnum_str(&get("plan_new_clients")).0, "comment": get("comment"),
                "exists": known, "dup": dup
            }));
        } else {
            let mut ym = get("ym");
            if ym.len() == 10 && &ym[4..5] == "-" {
                ym.truncate(7); // ГГГГ-ММ-ДД
            }
            if ym.len() == 6 && ym.chars().all(|c| c.is_ascii_digit()) {
                ym = format!("{}-{}", &ym[0..4], &ym[4..6]);
            }
            if !is_valid_ym(&ym) {
                if get("year").is_empty() || get("month").is_empty() {
                    if !get("company").is_empty() || !ym.is_empty() {
                        errors.push(json!({"row": row_no, "error": format!("Некорректный период '{}'. Формат: 2026-01", ym)}));
                    }
                    continue;
                }
                ym = format!("{}-{:0>2}", fnum_str(&get("year")).0 as i64, fnum_str(&get("month")).0 as i64);
                if !is_valid_ym(&ym) {
                    errors.push(json!({"row": row_no, "error": "Некорректные год/месяц"}));
                    continue;
                }
            }
            let idv = get("id").parse::<i64>().ok();
            let company = get("company");
            let pid = match idv {
                Some(i) if names.values().any(|v| *v == i) => {
                    let by_name = names.get(&company.to_lowercase()).copied();
                    if let Some(n) = by_name {
                        if n != i && !company.is_empty() {
                            errors.push(json!({"row": row_no, "error": format!("ID {} и название '{}' ссылаются на разных субдилеров. Использован ID.", i, company)}));
                        }
                    }
                    Some(i)
                }
                _ => names.get(&company.to_lowercase()).copied(),
            };
            match pid {
                None => {
                    if company.is_empty() {
                        continue;
                    }
                    errors.push(json!({"row": row_no, "error": format!("Субдилер '{}' не найден в базе. Укажите ID или создайте партнёра в реестре.", company)}));
                }
                Some(p) => {
                    let key = format!("{}:{}", p, ym);
                    let dup_in_file = !seen.insert(key.clone());
                    let exists_in_db = existing_metric_keys.contains(&key)
                        || query_one(&conn, "SELECT 1 FROM metrics WHERE partner_id=?1 AND ym=?2", params![p, &ym]).is_some();
                    if exists_in_db {
                        existing_metric_keys.insert(key.clone());
                    }
                    if dup_in_file {
                        errors.push(json!({"row": row_no, "error": "Дубль в файле: этот субдилер и период уже есть выше"}));
                    }
                    parsed.push(json!({
                        "row": row_no, "partner_id": p, "company": company, "ym": ym,
                        "new_clients": fnum_str(&get("new_clients")).0, "active_clients": fnum_str(&get("active_clients")).0,
                        "licenses": fnum_str(&get("licenses")).0, "turnover": fnum_str(&get("turnover")).0,
                        "md_income": fnum_str(&get("md_income")).0, "exists": exists_in_db
                    }));
                }
            }
        }
    }
    let _ = &mut existing_partner_ids;
    let file_hash = hex::encode(Sha256::digest(&data));
    let already: bool = query_one(&conn, "SELECT 1 FROM import_history WHERE file_hash=?1", params![&file_hash]).is_some();
    let _ = statuses;
    Ok(Json(json!({
        "kind": kind, "file_name": fname, "file_hash": file_hash, "sheet": sheet_name,
        "headers": heads, "mapped": colmap, "rows": parsed, "errors": errors,
        "rows_count": parsed.len(), "already_imported": already
    })))
}

fn norm_date(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    // дд.мм.гггг -> гггг-мм-дд
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() == 3 && parts[0].len() == 2 && parts[1].len() == 2 && parts[2].len() == 4 {
        return format!("{}-{}-{}", parts[2], parts[1], parts[0]);
    }
    if s.len() == 10 && &s[4..5] == "-" {
        return s.to_string();
    }
    s.to_string()
}

fn fnum_str(s: &str) -> (f64, bool) {
    let cleaned = s.replace(' ', "").replace('\u{a0}', "").replace(",", ".");
    if cleaned.is_empty() {
        return (0.0, false);
    }
    match cleaned.parse::<f64>() {
        Ok(v) => (v, true),
        Err(_) => (0.0, false),
    }
}

pub async fn import_commit(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    let kind = qstr(body.get("kind").unwrap_or(&Value::Null));
    let file_hash = qstr(body.get("file_hash").unwrap_or(&Value::Null));
    let file_name = qstr(body.get("file_name").unwrap_or(&Value::Null));
    let force = fnum(body.get("force").unwrap_or(&Value::Null)) != 0.0;
    if !force {
        if let Some(h) = query_one(&conn, "SELECT imported_at FROM import_history WHERE file_hash=?1", params![&file_hash]) {
            return Err(e(format!(
                "Этот файл уже импортировался ({}). Повторный импорт приведёт к перезаписи. Подтвердите принудительный импорт.",
                qstr(h.get("imported_at").unwrap_or(&Value::Null))
            )));
        }
    }
    let rows = body.get("rows").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let statuses: HashMap<String, i64> = query(&conn, "SELECT id,name FROM partner_statuses", &[])
        .into_iter()
        .map(|s| (qstr(s.get("name").unwrap_or(&Value::Null)).to_lowercase(), fnum(s.get("id").unwrap_or(&Value::Null)) as i64))
        .collect();
    let mut n = 0usize;
    let mut created = 0usize;
    if kind == "partners" {
        for r in &rows {
            let mut obj = Map::new();
            for k in ["company", "city", "region", "contact_person", "phone", "email", "manager", "contract_date", "start_date", "comment"] {
                obj.insert(k.into(), r.get(k).cloned().unwrap_or(Value::String(String::new())));
            }
            obj.insert("cert_expiry".into(), json!(qstr(r.get("cert_expiry").unwrap_or(&Value::Null))));
            obj.insert("cert_status".into(), json!(""));
            let sname = qstr(r.get("status").unwrap_or(&Value::Null)).to_lowercase();
            let sid = statuses.get(&sname).copied();
            obj.insert("status_id".into(), match sid { Some(s) => json!(s), None => Value::Null });
            let tname = qstr(r.get("target_status").unwrap_or(&Value::Null)).to_lowercase();
            obj.insert("target_status_id".into(), match statuses.get(&tname).copied() { Some(s) => json!(s), None => Value::Null });
            let existing_id = r.get("id").and_then(|v| v.as_i64()).filter(|i| {
                query_one(&conn, "SELECT 1 FROM partners WHERE id=?1", params![i]).is_some()
            }).or_else(|| {
                let cname = qstr(r.get("company").unwrap_or(&Value::Null)).to_lowercase();
                query_one(&conn, "SELECT id FROM partners WHERE lower(company)=?1 ORDER BY id LIMIT 1", params![cname])
                    .and_then(|m| m.get("id").and_then(|v| v.as_i64()))
            });
            let pid = match existing_id {
                Some(i) => {
                    update_obj(&conn, "partners", i, &obj).map_err(err500)?;
                    i
                }
                None => {
                    obj.insert("status_date".into(), json!(crate::api::today()));
                    let i = insert_obj(&conn, "partners", &obj).map_err(err500)?;
                    created += 1;
                    if let Some(s) = sid {
                        let name = query_one(&conn, "SELECT name FROM partner_statuses WHERE id=?1", params![s])
                            .map(|m| qstr(m.get("name").unwrap_or(&Value::Null))).unwrap_or_default();
                        conn.execute(
                            "INSERT INTO status_history(partner_id,from_status,to_status,changed_at,reason) VALUES(?1,'',?2,?3,'Импорт')",
                            params![i, name, crate::api::today()],
                        ).ok();
                    }
                    i
                }
            };
            let plan = fnum(r.get("plan_new_clients").unwrap_or(&Value::Null));
            if plan > 0.0 {
                let year = Local::now().format("%Y").to_string();
                conn.execute(
                    "INSERT INTO plans(partner_id,period,metric,value) VALUES(?1,?2,'new_clients',?3)
                     ON CONFLICT(partner_id,period,metric) DO UPDATE SET value=excluded.value",
                    params![pid, year, plan],
                ).ok();
            }
            n += 1;
        }
    } else if kind == "metrics" {
        for r in &rows {
            let pid = fnum(r.get("partner_id").unwrap_or(&Value::Null)) as i64;
            let ym = qstr(r.get("ym").unwrap_or(&Value::Null));
            if pid == 0 || !is_valid_ym(&ym) {
                continue;
            }
            conn.execute(
                "INSERT INTO metrics(partner_id,ym,new_clients,active_clients,licenses,turnover,md_income,source)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,'import')
                 ON CONFLICT(partner_id,ym) DO UPDATE SET new_clients=excluded.new_clients, active_clients=excluded.active_clients,
                 licenses=excluded.licenses, turnover=excluded.turnover, md_income=excluded.md_income, updated_at=datetime('now')",
                params![pid, ym,
                    fnum(r.get("new_clients").unwrap_or(&Value::Null)),
                    fnum(r.get("active_clients").unwrap_or(&Value::Null)),
                    fnum(r.get("licenses").unwrap_or(&Value::Null)),
                    fnum(r.get("turnover").unwrap_or(&Value::Null)),
                    fnum(r.get("md_income").unwrap_or(&Value::Null))],
            ).map_err(err500)?;
            n += 1;
        }
    } else {
        return Err(e("Неизвестный тип импорта"));
    }
    conn.execute(
        "INSERT INTO import_history(file_hash,file_name,kind,rows_count) VALUES(?1,?2,?3,?4)",
        params![file_hash, file_name, kind, n as i64],
    ).map_err(err500)?;
    audit(&conn, "import", file_hash, "import", &format!("{}: {} строк, создано {}", kind, n, created));
    Ok(Json(json!({"ok": true, "rows": n, "created": created})))
}

pub async fn import_history(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, Err> {
    require(&st, &headers)?;
    let conn = st.db.get().map_err(err500)?;
    Ok(Json(arr(query(&conn, "SELECT * FROM import_history ORDER BY id DESC LIMIT 50", &[]))))
}

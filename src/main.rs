mod api;
mod db;
mod finance;
mod funnel;
mod xlsx_io;

use api::AppStateInner;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::Router;
use rust_embed::Embed;
use std::sync::Arc;

#[derive(Embed)]
#[folder = "static/"]
struct Assets;

async fn static_handler(req: axum::extract::Request) -> Response {
    let path = req.uri().path().trim_start_matches('/').to_string();
    let path = path.as_str();
    let path = if path.is_empty() { "index.html" } else { path };
    match Assets::get(path) {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_text_plain();
            ([(header::CONTENT_TYPE, mime.as_ref().to_string())], content.data).into_response()
        }
        None => match Assets::get("index.html") {
            Some(c) => (
                [(header::CONTENT_TYPE, "text/html; charset=utf-8".to_string())],
                c.data,
            )
                .into_response(),
            None => (StatusCode::NOT_FOUND, "not found").into_response(),
        },
    }
}

async fn whoami(State(st): State<api::AppState>, headers: HeaderMap) -> Response {
    match api::user_from_headers(&st, &headers) {
        Some(u) => axum::Json(serde_json::json!({"authed": true, "username": db::qstr(u.get("username").unwrap_or(&serde_json::Value::Null))})).into_response(),
        None => axum::Json(serde_json::json!({"authed": false})).into_response(),
    }
}

#[tokio::main]
async fn main() {
    let db_path = std::env::args().nth(1).unwrap_or_else(|| "restohub.db".to_string());
    let db = db::init_pool(&db_path);
    db::setup(&db);
    let state: api::AppState = Arc::new(AppStateInner { db });

    let app = Router::new()
        .route("/api/login", post(api::login))
        .route("/api/logout", post(api::logout))
        .route("/api/me", get(api::me))
        .route("/api/whoami", get(whoami))
        .route("/api/password", post(api::change_password))
        .route("/api/partners", get(api::partners_list).post(api::partner_create))
        .route("/api/partners/:id", get(api::partner_get).put(api::partner_update))
        .route("/api/partners/:id/archive", post(api::partner_archive))
        .route("/api/partners/:id/metrics", get(api::metrics_get).post(api::metrics_put))
        .route("/api/partners/:id/plans", put(api::plans_put))
        .route("/api/certifications", post(api::cert_create))
        .route("/api/certifications/:id", delete(api::cert_delete))
        .route("/api/tasks", get(api::tasks_list).post(api::task_create))
        .route("/api/tasks/:id", put(api::task_update).delete(api::task_delete))
        .route("/api/statuses", get(api::statuses_list).post(api::statuses_add))
        .route("/api/statuses/:id", delete(api::statuses_delete))
        .route("/api/settings", get(api::settings_get).put(api::settings_put))
        .route("/api/audit", get(api::audit_list))
        .route("/api/fin-settings", get(api::fin_settings_get).post(api::fin_settings_add))
        .route("/api/backup", get(api::backup))
        .route("/api/restore", post(api::restore))
        .route("/api/expenses", get(finance::expenses_list).post(finance::expense_create))
        .route("/api/expenses/:id", put(finance::expense_update).delete(finance::expense_delete))
        .route("/api/finance/summary", get(finance::finance_summary))
        .route("/api/finance/compare", get(finance::finance_compare))
        .route("/api/finance/plan-calc", get(finance::finance_plan_calc))
        .route("/api/dashboard", get(finance::dashboard))
        .route("/api/analytics", get(finance::analytics))
        .route("/api/stages", get(funnel::stages_list).post(funnel::stage_save))
        .route("/api/stages/:id", put(funnel::stage_save).delete(funnel::stage_delete))
        .route("/api/leads", get(funnel::leads_list).post(funnel::lead_create))
        .route("/api/leads/:id", put(funnel::lead_update))
        .route("/api/leads/:id/events", get(funnel::lead_events))
        .route("/api/funnel/summary", get(funnel::funnel_summary))
        .route("/api/scenarios", get(funnel::scenarios_list).post(funnel::scenario_save))
        .route("/api/scenarios/:id", put(funnel::scenario_save).delete(funnel::scenario_delete))
        .route("/api/export/partners", get(xlsx_io::export_partners))
        .route("/api/export/metrics", get(xlsx_io::export_metrics))
        .route("/api/export/finance", get(xlsx_io::export_finance))
        .route("/api/export/report", get(xlsx_io::export_full_report))
        .route("/api/export/plans", get(xlsx_io::export_plans))
        .route("/api/export/funnel", get(xlsx_io::export_funnel))
        .route("/api/import/preview", post(xlsx_io::import_preview))
        .route("/api/import/commit", post(xlsx_io::import_commit))
        .route("/api/import/history", get(xlsx_io::import_history))
        .fallback(static_handler)
        .with_state(state);

    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8090);
    let addr = format!("0.0.0.0:{}", port);
    println!("RestoHub Partner Dashboard запущен: http://localhost:{}", port);
    println!("Логин по умолчанию: admin / admin123 (смените пароль в Настройках)");
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

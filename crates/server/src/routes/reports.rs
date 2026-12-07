//! Task reports: filters, summary, per-person breakdown and overdue reasons,
//! as JSON (shown in the apps) or exported as Excel (.xlsx) or CSV.
//!
//! Who may run them: roles from REPORT_MIN_ROLE up (default Managers).
//! What they cover: administrators — every task; everyone else — tasks they
//! created, are assigned to or are a viewer of.

use crate::{
    auth::TokenUser,
    db,
    error::{AppError, AppResult},
    routes::tasks::fmt_deadline,
    state::AppState,
};
use axum::{
    body::Body,
    extract::{Query, State},
    http::header,
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use prime_shared::Role;
use rust_xlsxwriter::{Color, Format, Workbook};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use std::collections::{BTreeMap, HashMap};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/reports/tasks", get(task_report))
}

#[derive(Deserialize, Default)]
pub struct ReportQuery {
    /// Deadline from / to (epoch ms). Both optional.
    from: Option<i64>,
    to: Option<i64>,
    /// Only tasks assigned to this user.
    user_id: Option<String>,
    /// Only tasks created by this user.
    creator_id: Option<String>,
    /// pending | ongoing | overdue | completed
    status: Option<String>,
    /// Only tasks that are overdue now or were completed late.
    overdue_only: Option<bool>,
    /// json (default) | xlsx | csv
    format: Option<String>,
}

#[derive(Serialize, Clone)]
struct Row {
    id: String,
    title: String,
    priority: String,
    status: String,
    created_by: String,
    assignees: Vec<String>,
    #[serde(skip)]
    assignee_ids: Vec<String>,
    created_at: i64,
    deadline: i64,
    completed_at: Option<i64>,
    completed_by: Option<String>,
    /// true = completed on time, false = completed late / overdue now, None = still open and not late.
    on_time: Option<bool>,
    days_late: Option<f64>,
    overdue_reason: Option<String>,
}

#[derive(Serialize, Default)]
struct Summary {
    total: i64,
    pending: i64,
    ongoing: i64,
    overdue: i64,
    completed: i64,
    completed_on_time: i64,
    completed_late: i64,
    /// % of all tasks that are completed.
    completion_rate: f64,
    /// % of completed tasks that were completed by the deadline.
    on_time_rate: f64,
    /// Average hours from creation to completion.
    avg_completion_hours: f64,
}

#[derive(Serialize, Default, Clone)]
struct PersonStats {
    user_id: String,
    name: String,
    assigned: i64,
    completed: i64,
    on_time: i64,
    late: i64,
    overdue_open: i64,
    open: i64,
}

#[derive(Serialize)]
struct Report {
    generated_at: i64,
    generated_by: String,
    scope: &'static str,
    filters: BTreeMap<String, String>,
    summary: Summary,
    people: Vec<PersonStats>,
    tasks: Vec<Row>,
}

#[derive(FromRow)]
struct TaskRow {
    id: String,
    title: String,
    priority: String,
    status: String,
    created_by_name: String,
    created_at: i64,
    deadline: i64,
    completed_at: Option<i64>,
    completed_by_name: Option<String>,
    overdue_reason: Option<String>,
}

fn min_role(st: &AppState) -> Role {
    Role::parse(&st.config.report_min_role).unwrap_or(Role::Manager)
}

async fn task_report(State(st): State<AppState>, TokenUser(me): TokenUser, Query(q): Query<ReportQuery>) -> AppResult<Response> {
    if me.role.rank() < min_role(&st).rank() {
        return Err(AppError::forbidden("Your role can't run reports"));
    }
    let report = build(&st, &me, &q).await?;
    let stamp = fmt_deadline(report.generated_at).chars().take(10).collect::<String>();
    match q.format.as_deref().unwrap_or("json") {
        "json" => Ok(Json(report).into_response()),
        "csv" => Ok(file_response(to_csv(&report).into_bytes(), "text/csv; charset=utf-8", &format!("PrimeProjects24-task-report-{stamp}.csv"))),
        "xlsx" => Ok(file_response(
            to_xlsx(&report).map_err(|e| anyhow::anyhow!("excel: {e}"))?,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            &format!("PrimeProjects24-task-report-{stamp}.xlsx"),
        )),
        _ => Err(AppError::bad("format must be json, xlsx or csv")),
    }
}

fn file_response(bytes: Vec<u8>, mime: &str, name: &str) -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\""))
        .body(Body::from(bytes))
        .expect("valid response")
}

async fn build(st: &AppState, me: &crate::auth::AuthUser, q: &ReportQuery) -> AppResult<Report> {
    let all = me.role.sees_all_tasks();
    if let Some(s) = &q.status {
        if !["pending", "ongoing", "overdue", "completed"].contains(&s.as_str()) {
            return Err(AppError::bad("Unknown status"));
        }
    }
    let rows: Vec<TaskRow> = sqlx::query_as(
        "SELECT t.id, t.title, t.priority, t.status, cu.full_name AS created_by_name, t.created_at, t.deadline,
                t.completed_at, du.full_name AS completed_by_name, t.overdue_reason
           FROM tasks t
           JOIN users cu ON cu.id = t.created_by
           LEFT JOIN users du ON du.id = t.completed_by
          WHERE t.deleted_at IS NULL
            AND (?1 = 1 OR t.created_by = ?2
                 OR t.id IN (SELECT task_id FROM task_assignees WHERE user_id = ?2)
                 OR t.id IN (SELECT task_id FROM task_watchers WHERE user_id = ?2))
            AND (?3 IS NULL OR t.deadline >= ?3)
            AND (?4 IS NULL OR t.deadline <= ?4)
            AND (?5 IS NULL OR t.id IN (SELECT task_id FROM task_assignees WHERE user_id = ?5))
            AND (?6 IS NULL OR t.created_by = ?6)
            AND (?7 IS NULL OR t.status = ?7)
          ORDER BY t.deadline",
    )
    .bind(all)
    .bind(&me.id)
    .bind(q.from)
    .bind(q.to)
    .bind(&q.user_id)
    .bind(&q.creator_id)
    .bind(&q.status)
    .fetch_all(&st.db)
    .await?;

    // Assignees of all these tasks in one query.
    let ids = serde_json::to_string(&rows.iter().map(|r| &r.id).collect::<Vec<_>>()).map_err(anyhow::Error::from)?;
    let pairs: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT a.task_id, u.id, u.full_name FROM task_assignees a JOIN users u ON u.id = a.user_id
          WHERE a.task_id IN (SELECT value FROM json_each(?)) ORDER BY u.full_name COLLATE NOCASE",
    )
    .bind(&ids)
    .fetch_all(&st.db)
    .await?;
    let mut assignees: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (t, id, name) in pairs {
        assignees.entry(t).or_default().push((id, name));
    }

    let now = db::now_ms();
    let mut tasks: Vec<Row> = rows
        .into_iter()
        .map(|t| {
            let late_ms = match t.completed_at {
                Some(c) => c - t.deadline,
                None => now - t.deadline,
            };
            let on_time = match (t.status.as_str(), t.completed_at) {
                ("completed", Some(_)) => Some(late_ms <= 0),
                _ if late_ms > 0 => Some(false),
                _ => None,
            };
            let people = assignees.remove(&t.id).unwrap_or_default();
            Row {
                days_late: (late_ms > 0 && on_time == Some(false)).then(|| (late_ms as f64 / db::DAY_MS as f64 * 10.0).round() / 10.0),
                assignee_ids: people.iter().map(|p| p.0.clone()).collect(),
                assignees: people.into_iter().map(|p| p.1).collect(),
                id: t.id,
                title: t.title,
                priority: t.priority,
                status: t.status,
                created_by: t.created_by_name,
                created_at: t.created_at,
                deadline: t.deadline,
                completed_at: t.completed_at,
                completed_by: t.completed_by_name,
                on_time,
                overdue_reason: t.overdue_reason,
            }
        })
        .collect();
    if q.overdue_only == Some(true) {
        tasks.retain(|r| r.on_time == Some(false));
    }

    // Summary
    let mut s = Summary { total: tasks.len() as i64, ..Default::default() };
    let mut completion_hours = Vec::new();
    for r in &tasks {
        match r.status.as_str() {
            "pending" => s.pending += 1,
            "ongoing" => s.ongoing += 1,
            "overdue" => s.overdue += 1,
            _ => {
                s.completed += 1;
                if r.on_time == Some(true) {
                    s.completed_on_time += 1
                } else {
                    s.completed_late += 1
                }
                if let Some(c) = r.completed_at {
                    completion_hours.push((c - r.created_at) as f64 / 3_600_000.0);
                }
            }
        }
    }
    let pct = |a: i64, b: i64| if b == 0 { 0.0 } else { (a as f64 * 1000.0 / b as f64).round() / 10.0 };
    s.completion_rate = pct(s.completed, s.total);
    s.on_time_rate = pct(s.completed_on_time, s.completed);
    s.avg_completion_hours = if completion_hours.is_empty() {
        0.0
    } else {
        (completion_hours.iter().sum::<f64>() / completion_hours.len() as f64 * 10.0).round() / 10.0
    };

    // Per person (assignees)
    let mut people: BTreeMap<String, PersonStats> = BTreeMap::new();
    for r in &tasks {
        for (id, name) in r.assignee_ids.iter().zip(&r.assignees) {
            let p = people.entry(id.clone()).or_insert_with(|| PersonStats { user_id: id.clone(), name: name.clone(), ..Default::default() });
            p.assigned += 1;
            if r.status == "completed" {
                p.completed += 1;
                if r.on_time == Some(true) {
                    p.on_time += 1
                } else {
                    p.late += 1
                }
            } else {
                p.open += 1;
                if r.on_time == Some(false) {
                    p.overdue_open += 1
                }
            }
        }
    }
    let mut people: Vec<PersonStats> = people.into_values().collect();
    people.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    let mut filters = BTreeMap::new();
    if let Some(v) = q.from {
        filters.insert("Deadline from".into(), fmt_deadline(v));
    }
    if let Some(v) = q.to {
        filters.insert("Deadline to".into(), fmt_deadline(v));
    }
    for (label, id) in [("Assigned to", &q.user_id), ("Created by", &q.creator_id)] {
        if let Some(id) = id {
            let n: Option<(String,)> = sqlx::query_as("SELECT full_name FROM users WHERE id = ?").bind(id).fetch_optional(&st.db).await?;
            filters.insert(label.into(), n.map(|x| x.0).unwrap_or_else(|| id.clone()));
        }
    }
    if let Some(v) = &q.status {
        filters.insert("Status".into(), v.clone());
    }
    if q.overdue_only == Some(true) {
        filters.insert("Only".into(), "overdue / completed late".into());
    }
    Ok(Report {
        generated_at: now,
        generated_by: me.full_name.clone(),
        scope: if all { "All tasks" } else { "Tasks you created, are assigned to or follow" },
        filters,
        summary: s,
        people,
        tasks,
    })
}

// ---------------------------------------------------------------- exports

fn on_time_label(r: &Row) -> &'static str {
    match (r.status.as_str(), r.on_time) {
        ("completed", Some(true)) => "On time",
        ("completed", _) => "Late",
        (_, Some(false)) => "Overdue",
        _ => "Open",
    }
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn to_csv(r: &Report) -> String {
    let mut out = String::from(
        "\u{feff}Title,Priority,Status,On time,Days late,Assignees,Created by,Created,Deadline,Completed,Completed by,Overdue reason\r\n",
    );
    for t in &r.tasks {
        let cols = [
            t.title.clone(),
            t.priority.clone(),
            t.status.clone(),
            on_time_label(t).into(),
            t.days_late.map(|d| d.to_string()).unwrap_or_default(),
            t.assignees.join("; "),
            t.created_by.clone(),
            fmt_deadline(t.created_at),
            fmt_deadline(t.deadline),
            t.completed_at.map(fmt_deadline).unwrap_or_default(),
            t.completed_by.clone().unwrap_or_default(),
            t.overdue_reason.clone().unwrap_or_default(),
        ];
        out.push_str(&cols.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    out
}

fn to_xlsx(r: &Report) -> Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    let mut wb = Workbook::new();
    let maroon = Color::RGB(0x8A2A2B);
    let head = Format::new().set_bold().set_font_color(Color::White).set_background_color(maroon);
    let title = Format::new().set_bold().set_font_size(16).set_font_color(maroon);
    let bold = Format::new().set_bold();
    let wrap = Format::new().set_text_wrap();

    // Summary sheet
    let ws = wb.add_worksheet();
    ws.set_name("Summary")?;
    ws.write_string_with_format(0, 0, "PrimeProjects24 — Task report", &title)?;
    ws.write_string(1, 0, format!("Generated {} by {}", fmt_deadline(r.generated_at), r.generated_by))?;
    ws.write_string(2, 0, format!("Covers: {}", r.scope))?;
    let mut row = 3;
    for (k, v) in &r.filters {
        ws.write_string(row, 0, format!("{k}: {v}"))?;
        row += 1;
    }
    row += 1;
    let s = &r.summary;
    let items: [(&str, f64); 11] = [
        ("Tasks", s.total as f64),
        ("Pending", s.pending as f64),
        ("Ongoing", s.ongoing as f64),
        ("Overdue (open)", s.overdue as f64),
        ("Completed", s.completed as f64),
        ("Completed on time", s.completed_on_time as f64),
        ("Completed late", s.completed_late as f64),
        ("Completion rate %", s.completion_rate),
        ("On-time rate % (of completed)", s.on_time_rate),
        ("Average time to complete (hours)", s.avg_completion_hours),
        ("People", r.people.len() as f64),
    ];
    for (k, v) in items {
        ws.write_string_with_format(row, 0, k, &bold)?;
        ws.write_number(row, 1, v)?;
        row += 1;
    }
    ws.set_column_width(0, 34)?;
    ws.set_column_width(1, 14)?;

    // Tasks sheet
    let ws = wb.add_worksheet();
    ws.set_name("Tasks")?;
    let heads = ["Title", "Priority", "Status", "On time", "Days late", "Assignees", "Created by", "Created", "Deadline", "Completed", "Completed by", "Overdue reason"];
    for (c, h) in heads.iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *h, &head)?;
    }
    for (i, t) in r.tasks.iter().enumerate() {
        let row = i as u32 + 1;
        ws.write_string(row, 0, &t.title)?;
        ws.write_string(row, 1, &t.priority)?;
        ws.write_string(row, 2, &t.status)?;
        ws.write_string(row, 3, on_time_label(t))?;
        if let Some(d) = t.days_late {
            ws.write_number(row, 4, d)?;
        }
        ws.write_string(row, 5, t.assignees.join(", "))?;
        ws.write_string(row, 6, &t.created_by)?;
        ws.write_string(row, 7, fmt_deadline(t.created_at))?;
        ws.write_string(row, 8, fmt_deadline(t.deadline))?;
        ws.write_string(row, 9, t.completed_at.map(fmt_deadline).unwrap_or_default())?;
        ws.write_string(row, 10, t.completed_by.clone().unwrap_or_default())?;
        ws.write_string_with_format(row, 11, t.overdue_reason.clone().unwrap_or_default(), &wrap)?;
    }
    for (c, w) in [40, 10, 12, 10, 10, 30, 20, 22, 22, 22, 20, 50].iter().enumerate() {
        ws.set_column_width(c as u16, *w)?;
    }
    ws.set_freeze_panes(1, 0)?;
    if !r.tasks.is_empty() {
        ws.autofilter(0, 0, r.tasks.len() as u32, heads.len() as u16 - 1)?;
    }

    // People sheet
    let ws = wb.add_worksheet();
    ws.set_name("People")?;
    let heads = ["Person", "Assigned", "Completed", "On time", "Late", "Open", "Overdue (open)", "On-time rate %"];
    for (c, h) in heads.iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *h, &head)?;
    }
    for (i, p) in r.people.iter().enumerate() {
        let row = i as u32 + 1;
        ws.write_string(row, 0, &p.name)?;
        for (c, v) in [p.assigned, p.completed, p.on_time, p.late, p.open, p.overdue_open].iter().enumerate() {
            ws.write_number(row, c as u16 + 1, *v as f64)?;
        }
        let rate = if p.completed == 0 { 0.0 } else { (p.on_time as f64 * 1000.0 / p.completed as f64).round() / 10.0 };
        ws.write_number(row, 7, rate)?;
    }
    ws.set_column_width(0, 28)?;
    ws.set_freeze_panes(1, 0)?;
    wb.save_to_buffer()
}

#[cfg(test)]
mod tests {
    use super::csv_field;
    #[test]
    fn csv_quoting() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
    }
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod camera;
mod speech;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;
use tower::ServiceExt;

#[derive(Serialize)]
struct ApiReply {
    status: u16,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

async fn dispatch(
    router: Router,
    method: &str,
    path: &str,
    body: Option<Value>,
    session_token: Option<&str>,
) -> Result<ApiReply, String> {
    if !path.starts_with("/api/")
        || path.contains("..")
        || !matches!(method, "GET" | "POST" | "PUT")
    {
        return Err("Only local API requests are supported".into());
    }
    let bytes = match body {
        Some(value) => serde_json::to_vec(&value).map_err(|e| e.to_string())?,
        None => Vec::new(),
    };
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("Request exceeds 8 MiB".into());
    }
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json");
    if let Some(token) = session_token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let request = builder.body(Body::from(bytes)).map_err(|e| e.to_string())?;
    let response = match router.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(key, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (key.to_string(), value.to_string()))
        })
        .collect();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .map_err(|e| e.to_string())?
        .to_vec();
    Ok(ApiReply {
        status,
        headers,
        body,
    })
}

#[tauri::command]
async fn api_request(
    method: String,
    path: String,
    body: Option<Value>,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<ApiReply, String> {
    dispatch(
        router.inner().clone(),
        &method,
        &path,
        body,
        session_token.as_deref(),
    )
    .await
}

async fn save_reply(
    app: tauri::AppHandle,
    reply: ApiReply,
    filename: String,
) -> Result<Option<String>, String> {
    if !(200..300).contains(&reply.status) {
        return Err(format!("Unable to export file (status {})", reply.status));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let selected = app
            .dialog()
            .file()
            .set_file_name(&filename)
            .blocking_save_file();
        let Some(selected) = selected else {
            return Ok(None);
        };
        let path = selected.into_path().map_err(|e| e.to_string())?;
        use std::io::Write;
        // Stage privately beside the destination so replacement also drops old permissions.
        let directory = path.parent().ok_or("Invalid export path")?;
        let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
        file.write_all(&reply.body).map_err(|e| e.to_string())?;
        file.persist(&path).map_err(|e| e.to_string())?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn export_file_name(name: &str, format: &str) -> Result<String, String> {
    if !(1..=100).contains(&name.len())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || !matches!(format, "json" | "csv" | "edi")
    {
        return Err("Invalid export name".into());
    }
    Ok(format!("enamel-{name}.{format}"))
}

#[tauri::command]
async fn save_practice_export(
    app: tauri::AppHandle,
    name: String,
    format: String,
    content: String,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let filename = export_file_name(&name, &format)?;
    if content.len() > 32 * 1024 * 1024 {
        return Err("Export exceeds 32 MB. Narrow the selection.".into());
    }
    let mut reply = dispatch(
        router.inner().clone(),
        "GET",
        "/api/auth/me",
        None,
        session_token.as_deref(),
    )
    .await?;
    reply.body = content.into_bytes();
    save_reply(app, reply, filename).await
}

#[tauri::command]
async fn save_backup(
    app: tauri::AppHandle,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let reply = dispatch(
        router.inner().clone(),
        "GET",
        "/api/backup",
        None,
        session_token.as_deref(),
    )
    .await?;
    save_reply(app, reply, "enamel-backup.sqlite3".into()).await
}

async fn protected_reply(
    router: Router,
    body: Value,
    token: Option<&str>,
) -> Result<ApiReply, String> {
    let reply = dispatch(router, "POST", "/api/recovery/protected", Some(body), token).await?;
    if reply.status != 200 {
        let error = serde_json::from_slice::<Value>(&reply.body)
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_owned));
        return Err(error.unwrap_or_else(|| {
            "Cannot create this protected backup. Check the administrator session.".into()
        }));
    }
    if !reply.body.starts_with(b"age-encryption.org/v1\n") {
        return Err("Missing protected file header.".into());
    }
    Ok(reply)
}
fn persist_fresh(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let directory = path.parent().ok_or("Invalid export path.")?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist_noclobber(path).map_err(|e| {
        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
            "Choose a new path. The selected file already exists.".to_string()
        } else {
            e.to_string()
        }
    })?;
    Ok(())
}
#[tauri::command]
async fn save_protected_backup(
    app: tauri::AppHandle,
    session_token: Option<String>,
    body: Value,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let router = router.inner().clone();
    let reply = protected_reply(router.clone(), body, session_token.as_deref()).await?;
    let selected = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_file_name("enamel-backup.sqlite3.age")
            .blocking_save_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(selected) = selected else {
        return Ok(None);
    };
    let path = selected.into_path().map_err(|e| e.to_string())?;
    // A long-running native file picker can outlive the original session.
    if dispatch(
        router,
        "GET",
        "/api/recovery/history",
        None,
        session_token.as_deref(),
    )
    .await?
    .status
        != 200
    {
        return Err("Sign in as administrator and prepare another protected copy.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        persist_fresh(&path, &reply.body)?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

async fn record_copy_reply(
    router: Router,
    id: i64,
    token: Option<&str>,
) -> Result<ApiReply, String> {
    if id <= 0 {
        return Err("Record copy ID must be positive".into());
    }
    let reply = dispatch(
        router,
        "GET",
        &format!("/api/copies/{id}/archive"),
        None,
        token,
    )
    .await?;
    if reply.status != 200
        || reply.headers.get("content-type").map(String::as_str) != Some("application/zip")
        || !reply.body.starts_with(b"PK\x03\x04")
    {
        return Err("Unable to prepare this record copy. Check its approval and review the selected records again.".into());
    }
    Ok(reply)
}
async fn portal_file_reply(
    router: Router,
    index: usize,
    token: Option<&str>,
) -> Result<(ApiReply, String), String> {
    let reply = dispatch(
        router,
        "POST",
        "/api/portal/action",
        Some(serde_json::json!({"action":"open_file","index":index})),
        token,
    )
    .await?;
    checked_file(reply, "enamel-file")
}
async fn specialist_file_reply(
    router: Router,
    index: usize,
    token: Option<&str>,
) -> Result<(ApiReply, String), String> {
    let reply = dispatch(
        router,
        "POST",
        "/api/specialist/action",
        Some(serde_json::json!({"action":"open_file","index":index})),
        token,
    )
    .await?;
    checked_file(reply, "enamel-specialist")
}
#[tauri::command]
async fn save_specialist_file(
    app: tauri::AppHandle,
    index: usize,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let (reply, name) =
        specialist_file_reply(router.inner().clone(), index, session_token.as_deref()).await?;
    save_reply(app, reply, name).await
}
async fn insurance_card_reply(
    router: Router,
    body: Value,
    token: Option<&str>,
) -> Result<ApiReply, String> {
    let reply = dispatch(
        router,
        "POST",
        "/api/insurance-cards/open",
        Some(body),
        token,
    )
    .await?;
    let (reply, filename) = checked_file(reply, "enamel-insurance-card")?;
    if !filename.ends_with(".pdf") {
        return Err("Choose an approved PDF card.".to_string());
    }
    Ok(reply)
}
#[tauri::command]
async fn save_insurance_card(
    app: tauri::AppHandle,
    body: Value,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    // Check the grant after the picker returns, so a withdrawal or sign-out
    // while the file dialog is open prevents the export.
    let location = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_file_name("enamel-insurance-card.pdf")
            .blocking_save_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(item) = location else {
        return Ok(None);
    };
    let path = item.into_path().map_err(|e| e.to_string())?;
    let checked =
        insurance_card_reply(router.inner().clone(), body, session_token.as_deref()).await?;
    tauri::async_runtime::spawn_blocking(move || {
        persist_fresh(&path, &checked.body)?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

async fn upload_reply(
    router: Router,
    body: Value,
    token: Option<&str>,
) -> Result<(ApiReply, String), String> {
    let reply = dispatch(router, "POST", "/api/uploads/open", Some(body), token).await?;
    checked_file(reply, "enamel-incoming")
}
#[tauri::command]
async fn save_pending_upload(
    app: tauri::AppHandle,
    body: Value,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let (reply, name) =
        upload_reply(router.inner().clone(), body, session_token.as_deref()).await?;
    save_reply(app, reply, name).await
}
fn checked_file(reply: ApiReply, stem: &str) -> Result<(ApiReply, String), String> {
    if reply.status != 200 || reply.body.len() > 5 * 1024 * 1024 {
        return Err("Check the current patient file and access.".into());
    }
    let extension = match reply.headers.get("content-type").map(String::as_str) {
        Some("image/png") if reply.body.starts_with(b"\x89PNG\r\n\x1a\n") => "png",
        Some("image/jpeg") if reply.body.starts_with(&[0xff, 0xd8, 0xff]) => "jpg",
        Some("application/pdf") if reply.body.starts_with(b"%PDF-") => "pdf",
        _ => return Err("Unsupported patient file.".into()),
    };
    Ok((reply, format!("{stem}.{extension}")))
}
#[tauri::command]
async fn save_portal_file(
    app: tauri::AppHandle,
    index: usize,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let (reply, name) =
        portal_file_reply(router.inner().clone(), index, session_token.as_deref()).await?;
    save_reply(app, reply, name).await
}
async fn letter_reply(
    router: Router,
    body: Value,
    token: Option<&str>,
) -> Result<ApiReply, String> {
    let reply = dispatch(router, "POST", "/api/letters/word", Some(body), token).await?;
    if reply.status != 200
        || reply.headers.get("content-type").map(String::as_str)
            != Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document")
        || !reply.body.starts_with(b"PK\x03\x04")
    {
        return Err("Review the letters and their destinations before saving.".into());
    }
    Ok(reply)
}
#[tauri::command]
async fn save_letters(
    app: tauri::AppHandle,
    body: Value,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let reply = letter_reply(router.inner().clone(), body, session_token.as_deref()).await?;
    save_reply(app, reply, "enamel-correspondence.docx".into()).await
}
async fn transfer_reply(
    router: Router,
    body: Value,
    token: Option<&str>,
) -> Result<ApiReply, String> {
    let reply = dispatch(router, "POST", "/api/transfer/export", Some(body), token).await?;
    if reply.status != 200
        || reply.headers.get("content-type").map(String::as_str) != Some("application/zip")
        || !reply.body.starts_with(b"PK\x03\x04")
    {
        return Err("Review the practice transfer again before saving.".into());
    }
    Ok(reply)
}
#[tauri::command]
async fn save_transfer(
    app: tauri::AppHandle,
    body: Value,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let reply = transfer_reply(router.inner().clone(), body, session_token.as_deref()).await?;
    save_reply(app, reply, "enamel-practice-transfer.zip".into()).await
}

async fn referral_reply(
    router: Router,
    body: Value,
    token: Option<&str>,
) -> Result<ApiReply, String> {
    let reply = dispatch(router, "POST", "/api/consults/archive", Some(body), token).await?;
    if reply.status != 200
        || reply.headers.get("content-type").map(String::as_str) != Some("application/zip")
        || !reply.body.starts_with(b"PK\x03\x04")
    {
        return Err("Review the approved referral packet before saving.".into());
    }
    Ok(reply)
}
#[tauri::command]
async fn save_referral(
    app: tauri::AppHandle,
    body: Value,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let reply = referral_reply(router.inner().clone(), body, session_token.as_deref()).await?;
    save_reply(app, reply, "enamel-referral.zip".into()).await
}
#[tauri::command]
async fn save_claim_attachment(
    app: tauri::AppHandle,
    id: i64,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let reply =
        claim_attachment_reply(router.inner().clone(), id, session_token.as_deref()).await?;
    save_reply(app, reply, format!("enamel-attachments-{id}.zip")).await
}
async fn claim_attachment_reply(
    router: Router,
    id: i64,
    token: Option<&str>,
) -> Result<ApiReply, String> {
    if id <= 0 {
        return Err("Choose an approved attachment.".into());
    }
    let reply = dispatch(
        router,
        "GET",
        &format!("/api/evidence/{id}/archive"),
        None,
        token,
    )
    .await?;
    if reply.status != 200
        || reply.headers.get("content-type").map(String::as_str) != Some("application/zip")
        || !reply.body.starts_with(b"PK\x03\x04")
    {
        return Err(
            "The selected package is unavailable. Check the approval and clinical records.".into(),
        );
    }
    Ok(reply)
}

#[tauri::command]
async fn save_record_copy(
    app: tauri::AppHandle,
    id: i64,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let reply = record_copy_reply(router.inner().clone(), id, session_token.as_deref()).await?;
    save_reply(app, reply, format!("enamel-record-{id}.zip")).await
}

#[tauri::command]
async fn save_document(
    app: tauri::AppHandle,
    id: i64,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    if id <= 0 {
        return Err("Document ID must be positive".into());
    }
    let reply = dispatch(
        router.inner().clone(),
        "GET",
        &format!("/api/documents/{id}/file"),
        None,
        session_token.as_deref(),
    )
    .await?;
    let extension = match reply.headers.get("content-type").map(String::as_str) {
        Some("image/png") => "png",
        Some("image/jpeg") => "jpg",
        Some("application/pdf") => "pdf",
        Some("application/dicom") => "dcm",
        _ => "bin",
    };
    let name = format!("enamel-document-{id}.{extension}");
    save_reply(app, reply, name).await
}

fn rendered_png(content_base64: &str, what: &str) -> Result<ApiReply, String> {
    if content_base64.len() > 28 * 1024 * 1024 {
        return Err(format!("Rendered {what} exceeds 20 MiB"));
    }
    let body = STANDARD
        .decode(content_base64)
        .map_err(|_| "Invalid image encoding".to_string())?;
    if body.len() > 20 * 1024 * 1024 || !body.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(format!("Rendered {what} must be PNG and at most 20 MiB"));
    }
    Ok(ApiReply {
        status: 200,
        headers: BTreeMap::from([("content-type".into(), "image/png".into())]),
        body,
    })
}

async fn rendered_reply(
    router: Router,
    id: i64,
    session_token: Option<&str>,
    content_base64: &str,
) -> Result<ApiReply, String> {
    if id <= 0 {
        return Err("Document ID must be positive".into());
    }
    let source = dispatch(
        router,
        "GET",
        &format!("/api/documents/{id}/file"),
        None,
        session_token,
    )
    .await?;
    if source.status != 200 {
        return Err(format!("Image access denied (status {})", source.status));
    }
    if !matches!(
        source.headers.get("content-type").map(String::as_str),
        Some("image/png" | "image/jpeg")
    ) {
        return Err("Only image documents can be rendered".into());
    }
    rendered_png(content_base64, "image")
}
#[tauri::command]
async fn save_rendered_image(
    app: tauri::AppHandle,
    id: i64,
    content_base64: String,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let reply = rendered_reply(
        router.inner().clone(),
        id,
        session_token.as_deref(),
        &content_base64,
    )
    .await?;
    save_reply(app, reply, format!("enamel-image-{id}-rendered.png")).await
}

async fn sheet_reply(
    router: Router,
    selection: Value,
    token: Option<&str>,
    content_base64: &str,
) -> Result<(ApiReply, String), String> {
    let reply = rendered_png(content_base64, "series")?;
    let check = dispatch(
        router,
        "POST",
        "/api/care/images/sheet",
        Some(selection),
        token,
    )
    .await?;
    if check.status != 200 {
        let message = serde_json::from_slice::<Value>(&check.body)
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "Image selection is unavailable".into());
        return Err(message);
    }
    let v: Value = serde_json::from_slice(&check.body).map_err(|e| e.to_string())?;
    let id = v["series_id"].as_u64().ok_or("Missing series identifier")?;
    let version = v["version"].as_u64().ok_or("Missing series version")?;
    Ok((reply, format!("enamel-series-{id}-v{version}.png")))
}
#[tauri::command]
async fn save_series_sheet(
    app: tauri::AppHandle,
    selection: Value,
    content_base64: String,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let (reply, name) = sheet_reply(
        router.inner().clone(),
        selection,
        session_token.as_deref(),
        &content_base64,
    )
    .await?;
    save_reply(app, reply, name).await
}

async fn chart_rendered_reply(
    router: Router,
    id: i64,
    token: Option<&str>,
    content_base64: &str,
) -> Result<ApiReply, String> {
    if id <= 0 {
        return Err("Annotation ID must be positive".into());
    }
    let source = dispatch(
        router,
        "GET",
        &format!("/api/chart-annotations/{id}/export-context"),
        None,
        token,
    )
    .await?;
    if source.status != 200 {
        return Err(format!("Chart access denied (status {})", source.status));
    }
    rendered_png(content_base64, "chart")
}
#[tauri::command]
async fn save_rendered_chart(
    app: tauri::AppHandle,
    id: i64,
    content_base64: String,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let reply = chart_rendered_reply(
        router.inner().clone(),
        id,
        session_token.as_deref(),
        &content_base64,
    )
    .await?;
    save_reply(app, reply, format!("enamel-chart-{id}.png")).await
}

async fn report_reply(
    router: Router,
    name: &str,
    query: &str,
    token: Option<&str>,
) -> Result<ApiReply, String> {
    if !["production", "aging", "recalls", "payment-plans"].contains(&name)
        || query.len() > 4096
        || query.contains(['#', '?', '\r', '\n'])
    {
        return Err("Invalid report request".into());
    }
    // Format is owned by this export command, not a caller-selected response type.
    let mut fields = Vec::new();
    for field in query.split('&').filter(|field| !field.is_empty()) {
        let key = field.split('=').next().unwrap_or("");
        if ![
            "date_from",
            "date_to",
            "as_of",
            "provider",
            "patient_id",
            "offset",
            "limit",
        ]
        .contains(&key)
        {
            return Err("Unsupported report parameter".into());
        }
        fields.push(field);
    }
    fields.push("format=csv");
    let reply = dispatch(
        router,
        "GET",
        &format!("/api/reports/{name}?{}", fields.join("&")),
        None,
        token,
    )
    .await?;
    if reply.status != 200 {
        return Err(format!("Report export failed (status {})", reply.status));
    }
    if !reply
        .headers
        .get("content-type")
        .is_some_and(|value| value.starts_with("text/csv"))
    {
        return Err("Report did not return CSV".into());
    }
    Ok(reply)
}
#[tauri::command]
async fn save_report(
    app: tauri::AppHandle,
    name: String,
    query: String,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let reply = report_reply(
        router.inner().clone(),
        &name,
        &query,
        session_token.as_deref(),
    )
    .await?;
    save_reply(app, reply, format!("enamel-{name}.csv")).await
}

async fn form_reply(router: Router, id: i64, token: Option<&str>) -> Result<ApiReply, String> {
    if id <= 0 {
        return Err("Form ID must be positive".into());
    }
    let reply = dispatch(
        router,
        "GET",
        &format!("/api/patient-forms/{id}/export"),
        None,
        token,
    )
    .await?;
    if reply.status != 200 {
        return Err(format!("Form export failed (status {})", reply.status));
    }
    if !reply
        .headers
        .get("content-type")
        .is_some_and(|v| v.starts_with("application/json"))
    {
        return Err("Form export did not return JSON".into());
    }
    Ok(reply)
}
#[tauri::command]
async fn save_form(
    app: tauri::AppHandle,
    id: i64,
    session_token: Option<String>,
    router: State<'_, Router>,
) -> Result<Option<String>, String> {
    let reply = form_reply(router.inner().clone(), id, session_token.as_deref()).await?;
    save_reply(app, reply, format!("enamel-finalized-form-{id}.json")).await
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            std::fs::create_dir_all(&directory)?;
            let demo = std::env::args().any(|arg| arg == "--demo");
            let router = enamel::open_app(&directory.join("enamel.sqlite3"), demo)
                .map_err(std::io::Error::other)?;
            app.manage(router);
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main"
                && matches!(
                    event,
                    tauri::WindowEvent::Focused(false)
                        | tauri::WindowEvent::Destroyed
                        | tauri::WindowEvent::CloseRequested { .. }
                )
            {
                speech::interrupt();
                camera::interrupt();
            }
        })
        .invoke_handler(tauri::generate_handler![
            api_request,
            speech::local_speech,
            camera::local_camera,
            save_backup,
            save_protected_backup,
            save_document,
            save_portal_file,
            save_specialist_file,
            save_pending_upload,
            save_insurance_card,
            save_record_copy,
            save_claim_attachment,
            save_referral,
            save_letters,
            save_transfer,
            save_rendered_image,
            save_rendered_chart,
            save_series_sheet,
            save_report,
            save_practice_export,
            save_form
        ])
        .run(tauri::generate_context!())
        .expect("Run Enamel desktop");
}

#[cfg(test)]
mod tests {
    #[test]
    fn practice_export_names_are_local_files_with_known_types() {
        assert_eq!(
            super::export_file_name("claims-2", "json").unwrap(),
            "enamel-claims-2.json"
        );
        assert_eq!(
            super::export_file_name("test-837d-2", "edi").unwrap(),
            "enamel-test-837d-2.edi"
        );
        for (name, kind) in [
            ("folder/claims", "csv"),
            ("..", "json"),
            ("file", "app"),
            ("", "csv"),
        ] {
            assert!(super::export_file_name(name, kind).is_err());
        }
    }
    use super::*;
    #[tokio::test]
    async fn bridge_restricts_paths_methods_and_request_size() {
        for (method, path) in [
            ("DELETE", "/api/patients/1"),
            ("GET", "/"),
            ("GET", "https://example.com/api/state"),
            ("GET", "/api/../state"),
        ] {
            assert!(
                dispatch(Router::new(), method, path, None, None)
                    .await
                    .is_err()
            );
        }
        assert!(
            dispatch(
                Router::new(),
                "POST",
                "/api/patients",
                Some(Value::String("x".repeat(8 * 1024 * 1024))),
                None
            )
            .await
            .is_err()
        );
    }
    async fn send(router: &Router, path: &str, data: Value, token: Option<&str>) -> Value {
        let r = dispatch(
            router.clone(),
            if data.is_null() { "GET" } else { "POST" },
            path,
            (!data.is_null()).then_some(data),
            token,
        )
        .await
        .unwrap();
        let out: Value = serde_json::from_slice(&r.body).unwrap();
        assert!((200..300).contains(&r.status), "{path} {out}");
        out
    }

    #[tokio::test]
    async fn bridge_saves_only_the_released_card_pdf_and_rejects_it_after_withdrawal() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let app = enamel::open_app(&dir.path().join("cards.sqlite3"), true).unwrap();
        let auth=send(&app,"/api/auth/bootstrap",json!({"username":"cardadmin","display_name":"Test admin","password":"Example-card-passphrase-64"}),None).await;
        let token = auth["token"].as_str();
        let plan = send(
            &app,
            "/api/insurance_plans",
            json!({"carrier":"Example","plan_name":"Dental"}),
            token,
        )
        .await;
        let member=send(&app,"/api/enrollments",json!({"patient_id":1,"plan_id":plan["id"],"subscriber_name":"Alex Rivera","subscriber_id":"SAMPLE","effective_date":"2020-01-01"}),token).await;
        let hdr = b"%PDF-1.7\nFictional only\n%%EOF\n";
        let doc=send(&app,"/api/documents",json!({"patient_id":1,"name":"Fictional card.pdf","category":"Insurance","media_type":"application/pdf","content_base64":STANDARD.encode(hdr)}),token).await;
        let view = send(
            &app,
            "/api/insurance-cards/board",
            json!({"patient_id":1}),
            token,
        )
        .await;
        let target = &view["targets"][0];
        let event=send(&app,"/api/insurance-cards/sign",json!({"action":"release","scope":"enrollment","target_id":member["id"],"patient_id":1,"target_stamp":target["stamp"],"front":{"document_id":doc["id"],"revision":doc["revision"]},"through":view["today"],"request_id":"example-card-desktop-release","reviewed":true,"confirm":true}),token).await;
        let open = json!({"patient_id":1,"scope":"enrollment","target_id":member["id"],"release_id":event["id"],"side":"front"});
        assert!(
            insurance_card_reply(app.clone(), open.clone(), None)
                .await
                .is_err()
        );
        let result = insurance_card_reply(app.clone(), open.clone(), token)
            .await
            .unwrap();
        assert_eq!(result.body, hdr);
        send(&app,"/api/insurance-cards/sign",json!({"action":"withdraw","scope":"enrollment","target_id":member["id"],"patient_id":1,"target_stamp":target["stamp"],"previous_id":event["id"],"reason":"closed","request_id":"example-card-desktop-withdraw","confirm":true}),token).await;
        assert!(insurance_card_reply(app, open, token).await.is_err());
    }

    #[tokio::test]
    async fn bridge_protected_copy_requires_admin_and_never_overwrites_a_destination() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let router = enamel::open_app(&dir.path().join("source.sqlite3"), true).unwrap();
        let auth=send(&router,"/api/auth/bootstrap",json!({"username":"recovery","display_name":"Recovery test","password":"Fake example login #247"}),None).await;
        let token = auth["token"].as_str();
        let secret = "Demonstration passphrase only";
        let body = json!({"passphrase":secret,"repeat":secret,"confirm":true});
        assert!(
            protected_reply(router.clone(), body.clone(), None)
                .await
                .is_err()
        );
        assert!(
            protected_reply(router.clone(), json!({}), token)
                .await
                .is_err()
        );
        let reply = protected_reply(router, body, token).await.unwrap();
        assert!(reply.body.starts_with(b"age-encryption.org/v1\n"));
        assert!(
            !reply
                .body
                .windows(secret.len())
                .any(|w| w == secret.as_bytes())
        );
        let path = dir.path().join("fresh.sqlite3.age");
        persist_fresh(&path, &reply.body).unwrap();
        assert!(persist_fresh(&path, b"other").is_err());
        assert_eq!(std::fs::read(path).unwrap(), reply.body);
    }
    #[tokio::test]
    async fn bridge_limits_referral_archive_to_current_approval() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let router = enamel::open_app(&dir.path().join("referral-test.sqlite3"), true).unwrap();
        let auth=send(&router,"/api/auth/bootstrap",json!({"username":"referrals","display_name":"Example Admin","password":"Fictional-clinic-passphrase!"}),None).await;
        let token = auth["token"].as_str();
        let state = send(&router, "/api/state", Value::Null, token).await;
        let today = &state["appointments"][0]["start"].as_str().unwrap()[..10];
        let r=send(&router,"/api/care/referrals",json!({"patient_id":1,"direction":"outgoing","contact":"Dr. Two","specialty":"Clinic","reason":"Visit","due_date":today}),token).await;
        let data = b"%PDF-1.4\nfictional";
        let d=send(&router,"/api/documents",json!({"patient_id":1,"name":"Details.pdf","media_type":"application/pdf","content_base64":STANDARD.encode(data)}),token).await;
        let q = json!({"patient_id":1,"referral_id":r["id"],"revision":1,"sender":"Office","callback":"Sample","through":today,
       "files":[{"document_id":d["id"],"revision":1,"title":"Selected file"}],"service_ids":[],"include_phone":false,"subject":"Review","message":"Fictional exchange"});
        let p = send(&router, "/api/consults/preview", q.clone(), token).await;
        let case=send(&router,"/api/consults/prepare",json!({"plan":q,"digest":p["digest"],"authority":"Test","recipient":"Dr. Two","originals_checked":true,"request_id":"desktop-consult-001","confirm":true}),token).await;
        let input = json!({"patient_id":1,"packet_id":case["id"],"digest":p["digest"]});
        assert!(
            referral_reply(router.clone(), input.clone(), None)
                .await
                .is_err()
        );
        let reply = referral_reply(router.clone(), input.clone(), token)
            .await
            .unwrap();
        assert!(reply.body.windows(11).any(|v| v == b"letter.html"));
        let pass=send(&router,"/api/consults/issue",json!({"patient_id":1,"packet_id":case["id"],"recipient":"Dr. Two","digest":p["digest"],"confirm":true}),token).await;
        let session = send(
            &router,
            "/api/specialist/enter",
            json!({"pass":pass["pass"],"recipient":"Dr. Two"}),
            None,
        )
        .await;
        let user = session["token"].as_str();
        assert!(
            specialist_file_reply(router.clone(), 0, token)
                .await
                .is_err()
        );
        assert!(
            specialist_file_reply(router.clone(), 1, user)
                .await
                .is_err()
        );
        let (file, name) = specialist_file_reply(router.clone(), 0, user)
            .await
            .unwrap();
        assert_eq!(file.body, data);
        assert_eq!(name, "enamel-specialist.pdf");
        send(&router,"/api/consults/delivery",json!({"packet_id":case["id"],"patient_id":1,"status":"withdrawn","note":"Correction","confirm":true,"request_id":"desktop-withdraw-01"}),token).await;
        assert!(
            specialist_file_reply(router.clone(), 0, user)
                .await
                .is_err()
        );
        assert!(referral_reply(router, input, token).await.is_err());
    }
    #[tokio::test]
    async fn bridge_rechecks_claim_attachment_approval_and_payload() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let router = enamel::open_app(&dir.path().join("clinical-test.sqlite3"), true).unwrap();
        let auth=send(&router,"/api/auth/bootstrap",json!({"username":"attachments","display_name":"Example Admin","password":"Fictional-claim-passphrase!"}),None).await;
        let token = auth["token"].as_str();
        let p = send(
            &router,
            "/api/insurance_plans",
            json!({"carrier":"Example","plan_name":"Fictional"}),
            token,
        )
        .await;
        let e=send(&router,"/api/enrollments",json!({"patient_id":1,"plan_id":p["id"],"subscriber_name":"Alex Rivera","subscriber_id":"DEMO1","effective_date":"2020-01-01"}),token).await;
        send(&router, "/api/procedures/3/complete", json!({}), token).await;
        let c = send(
            &router,
            "/api/claims/create",
            json!({"patient_id":1,"enrollment_id":e["id"],"procedure_ids":[3]}),
            token,
        )
        .await;
        let work = send(&router, "/api/evidence/work", Value::Null, token).await;
        let req=send(&router,"/api/evidence/event",json!({"claim_id":c["id"],"patient_id":1,"digest":work["rows"][0]["digest"],"status":"requested","needs":["narrative"],"assignee_id":1,"due_date":work["today"],"confirm":true,"request_id":"desktop-request-1","note":"Fictional example"}),token).await;
        let work = send(&router, "/api/evidence/work", Value::Null, token).await;
        let mut input = json!({"claim_id":c["id"],"patient_id":1,"digest":work["rows"][0]["digest"],"event_id":req["id"],"selection":{"documents":[],"narrative":{"text":"Signed desktop fixture"}}});
        let view = send(&router, "/api/evidence/preview", input.clone(), token).await;
        input["packet_digest"] = view["packet_digest"].clone();
        input["confirm"] = json!(true);
        input["request_id"] = json!("desktop-proposal-1");
        send(&router, "/api/evidence/propose", input, token).await;
        let work = send(&router, "/api/evidence/work", Value::Null, token).await;
        let row = &work["rows"][0];
        let decision=send(&router,"/api/evidence/decision",json!({"patient_id":1,"claim_id":c["id"],"digest":row["digest"],"event_id":row["event_id"],"packet_digest":view["packet_digest"],"recipient":"Example recipient","note":"Checked","status":"approved","request_id":"desktop-attachment-approval","confirm":true}),token).await;
        let id = decision["id"].as_i64().unwrap();
        assert!(
            claim_attachment_reply(router.clone(), -1, token)
                .await
                .is_err()
        );
        assert!(
            claim_attachment_reply(router.clone(), id, None)
                .await
                .is_err()
        );
        assert!(
            claim_attachment_reply(router.clone(), req["id"].as_i64().unwrap(), token)
                .await
                .is_err()
        );
        let archive = claim_attachment_reply(router, id, token).await.unwrap();
        assert!(archive.body.windows(11).any(|s| s == b"packet.html"));
        assert!(
            archive
                .body
                .windows(22)
                .any(|s| s == b"Signed desktop fixture")
        );
    }
    #[tokio::test]
    async fn bridge_runs_core_patient_workflow_without_http_server() {
        let path = std::env::temp_dir().join(format!(
            "enamel-desktop-test-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let router = enamel::open_app(&path, false).unwrap();
        let denied = dispatch(router.clone(), "GET", "/api/state", None, None)
            .await
            .unwrap();
        assert_eq!(denied.status, 401);
        let setup = dispatch(router.clone(), "POST", "/api/auth/bootstrap", Some(serde_json::json!({"username":"desktop-test","display_name":"Desktop test admin","password":"Fictional-test-passphrase-937!"})), None).await.unwrap();
        assert_eq!(setup.status, 200);
        let auth: Value = serde_json::from_slice(&setup.body).unwrap();
        let token = auth["token"].as_str().unwrap();
        let created = dispatch(
            router.clone(),
            "POST",
            "/api/patients",
            Some(serde_json::json!({"name":"Desktop test"})),
            Some(token),
        )
        .await
        .unwrap();
        assert_eq!(created.status, 201);
        let response = dispatch(router.clone(), "GET", "/api/state", None, Some(token))
            .await
            .unwrap();
        let state: Value = serde_json::from_slice(&response.body).unwrap();
        assert!(
            state["patients"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["name"] == "Desktop test")
        );
        let backup = dispatch(router.clone(), "GET", "/api/backup", None, Some(token))
            .await
            .unwrap();
        assert_eq!(backup.status, 200);
        assert!(backup.body.starts_with(b"SQLite format 3\0"));
        let patient: Value = serde_json::from_slice(&created.body).unwrap();
        let draft = serde_json::json!({"patient_ids":[patient["id"]],"draft":{"method":"mail","purpose":"general","subject":"Demo letter","body":"Hello {name}"}});
        let change = dispatch(
            router.clone(),
            "PUT",
            &format!("/api/patients/{}", patient["id"]),
            Some(serde_json::json!({"address":"1 Example Road"})),
            Some(token),
        )
        .await
        .unwrap();
        assert_eq!(change.status, 200);
        let preview = dispatch(
            router.clone(),
            "POST",
            "/api/letters/preview",
            Some(draft.clone()),
            Some(token),
        )
        .await
        .unwrap();
        assert_eq!(preview.status, 200);
        let ready: Value = serde_json::from_slice(&preview.body).unwrap();
        let prepare=dispatch(router.clone(),"POST","/api/letters/prepare",Some(serde_json::json!({"query":draft,"selected":[{"patient_id":patient["id"],"digest":ready["ready"][0]["digest"]}],"confirm":true,"request_id":"desktop-letter-save-1"})),Some(token)).await.unwrap();
        assert_eq!(prepare.status, 200);
        let updated = dispatch(router.clone(), "GET", "/api/state", None, Some(token))
            .await
            .unwrap();
        let latest: Value = serde_json::from_slice(&updated.body).unwrap();
        let ids = serde_json::json!({"letter_ids":[latest["patient_letters"][0]["id"]]});
        assert!(
            letter_reply(router.clone(), ids.clone(), None)
                .await
                .is_err()
        );
        let doc = letter_reply(router.clone(), ids.clone(), Some(token))
            .await
            .unwrap();
        assert!(doc.body.starts_with(b"PK\x03\x04"));
        let moved = dispatch(
            router.clone(),
            "PUT",
            &format!("/api/patients/{}", patient["id"]),
            Some(serde_json::json!({"address":"2 Other Place"})),
            Some(token),
        )
        .await
        .unwrap();
        assert_eq!(moved.status, 200);
        assert!(
            letter_reply(router.clone(), ids, Some(token))
                .await
                .is_err()
        );
        let original = b"\x89PNG\r\n\x1a\noriginal-transport-fixture";
        let uploaded = dispatch(router.clone(), "POST", "/api/documents", Some(serde_json::json!({"patient_id":patient["id"],"name":"Fixture","media_type":"image/png","content_base64":STANDARD.encode(original)})), Some(token)).await.unwrap();
        assert_eq!(uploaded.status, 201);
        let document: Value = serde_json::from_slice(&uploaded.body).unwrap();
        let id = document["id"].as_i64().unwrap();
        let release=dispatch(router.clone(),"POST","/api/sharing/prepare",Some(serde_json::json!({
            "patient_id":patient["id"],"patient":{"name":patient["name"],"dob":patient["dob"]},"title":"Display",
            "through":latest["patient_letters"][0]["copy"]["issued"],"files":[{"document_id":id,"revision":1,"title":"Image"}],
            "reviewed_originals":true,"confirm":true,"request_id":"test-view-patient-file"
        })),Some(token)).await.unwrap();
        assert_eq!(
            release.status,
            200,
            "{}",
            String::from_utf8_lossy(&release.body)
        );
        let release: Value = serde_json::from_slice(&release.body).unwrap();
        let pass=dispatch(router.clone(),"POST","/api/portal/issue",Some(serde_json::json!({"patient_id":patient["id"],"form_ids":[],"show_balance":false,"share_id":release["id"],"allow_uploads":true})),Some(token)).await.unwrap();
        assert_eq!(pass.status, 200);
        let pass: Value = serde_json::from_slice(&pass.body).unwrap();
        let enter = dispatch(
            router.clone(),
            "POST",
            "/api/portal/enter",
            Some(serde_json::json!({"pass":pass["pass"]})),
            None,
        )
        .await
        .unwrap();
        assert_eq!(enter.status, 200);
        let view: Value = serde_json::from_slice(&enter.body).unwrap();
        let user = view["token"].as_str();
        assert!(
            portal_file_reply(router.clone(), 0, Some(token))
                .await
                .is_err()
        );
        assert!(portal_file_reply(router.clone(), 1, user).await.is_err());
        let (saved, name) = portal_file_reply(router.clone(), 0, user).await.unwrap();
        assert_eq!(saved.body, original);
        assert_eq!(name, "enamel-file.png");
        let sample = b"%PDF-1.4\nFictional insurance\n%%EOF";
        let sent=dispatch(router.clone(),"POST","/api/portal/action",Some(serde_json::json!({"action":"upload_file","kind":"insurance","title":"Sample","media_type":"application/pdf","content_base64":STANDARD.encode(sample),"request_id":"desktop-upload-test-id","confirm":true})),user).await.unwrap();
        assert_eq!(sent.status, 200);
        let refreshed = dispatch(router.clone(), "GET", "/api/state", None, Some(token))
            .await
            .unwrap();
        let s: Value = serde_json::from_slice(&refreshed.body).unwrap();
        let pending = &s["patient_uploads"][0];
        let open = serde_json::json!({"patient_id":patient["id"],"upload_id":pending["id"],"digest":pending["digest"]});
        assert!(
            upload_reply(router.clone(), open.clone(), user)
                .await
                .is_err()
        );
        let (file, filename) = upload_reply(router.clone(), open, Some(token))
            .await
            .unwrap();
        assert_eq!(file.body, sample);
        assert_eq!(filename, "enamel-incoming.pdf");
        let exit = dispatch(
            router.clone(),
            "POST",
            "/api/portal/action",
            Some(serde_json::json!({"action":"exit"})),
            user,
        )
        .await
        .unwrap();
        assert_eq!(exit.status, 200);
        assert!(portal_file_reply(router.clone(), 0, user).await.is_err());
        let rendered = STANDARD.encode(b"\x89PNG\r\n\x1a\nrendered-transport-fixture");
        assert!(
            rendered_reply(router.clone(), id, None, &rendered)
                .await
                .is_err()
        );
        assert!(
            rendered_reply(
                router.clone(),
                id,
                Some(token),
                &STANDARD.encode(b"not a png")
            )
            .await
            .is_err()
        );
        let export = rendered_reply(router.clone(), id, Some(token), &rendered)
            .await
            .unwrap();
        assert_eq!(export.body, STANDARD.decode(&rendered).unwrap());
        let s=dispatch(router.clone(),"POST","/api/care/images/series",Some(serde_json::json!({"patient_id":patient["id"],"request_id":"desktop-sheet-0001","service_date":"2021-01-01","title":"Test mount","provider":"Demo","status":"draft","columns":1,"slots":[{"label":"Position","document_id":id,"document_revision":1,"rotation":0,"flip_x":false}]})),Some(token)).await.unwrap();
        assert_eq!(s.status, 201, "{}", String::from_utf8_lossy(&s.body));
        let snapshot: Value = serde_json::from_slice(&s.body).unwrap();
        let selection = serde_json::json!({"patient_id":patient["id"],"series_id":snapshot["id"],"files":[{"slot":0,"document_id":id,"overlay_id":null}],"markups":false,"labels":false,"confirm":true});
        assert!(
            sheet_reply(router.clone(), selection.clone(), None, &rendered)
                .await
                .is_err()
        );
        assert!(
            sheet_reply(router.clone(), selection.clone(), Some(token), "no")
                .await
                .is_err()
        );
        let (sheet, name) = sheet_reply(router.clone(), selection.clone(), Some(token), &rendered)
            .await
            .unwrap();
        assert_eq!(sheet.body, export.body);
        assert_eq!(name, format!("enamel-series-{}-v1.png", snapshot["id"]));
        let mut wrong = selection;
        wrong["files"][0]["document_id"] = serde_json::json!(-1);
        assert!(
            sheet_reply(router.clone(), wrong, Some(token), &rendered)
                .await
                .is_err()
        );

        let download = dispatch(
            router.clone(),
            "GET",
            &format!("/api/documents/{id}/file"),
            None,
            Some(token),
        )
        .await
        .unwrap();
        assert_eq!(download.body, original);
        assert!(
            report_reply(router.clone(), "production", "", None)
                .await
                .is_err()
        );
        assert!(
            report_reply(router.clone(), "../state", "", Some(token))
                .await
                .is_err()
        );
        assert!(
            report_reply(router.clone(), "production", "format=json", Some(token))
                .await
                .is_err()
        );
        let csv = report_reply(router.clone(), "production", "", Some(token))
            .await
            .unwrap();
        assert_eq!(csv.status, 200);
        assert!(csv.headers["content-type"].starts_with("text/csv"));
        assert!(!csv.body.is_empty());
        let template_reply=dispatch(router.clone(),"POST","/api/form-templates/create",Some(serde_json::json!({"title":"Fictional native test","kind":"intake","body":"Software test content","fields":[]})),Some(token)).await.unwrap();
        assert_eq!(template_reply.status, 201);
        let template: Value = serde_json::from_slice(&template_reply.body).unwrap();
        let draft_reply = dispatch(
            router.clone(),
            "POST",
            "/api/patient-forms/create",
            Some(serde_json::json!({"patient_id":patient["id"],"template_id":template["id"]})),
            Some(token),
        )
        .await
        .unwrap();
        assert_eq!(draft_reply.status, 201);
        let draft: Value = serde_json::from_slice(&draft_reply.body).unwrap();
        let form_id = draft["id"].as_i64().unwrap();
        assert!(
            form_reply(router.clone(), form_id, Some(token))
                .await
                .is_err()
        );
        let signed=dispatch(router.clone(),"POST",&format!("/api/patient-forms/{form_id}/finalize"),Some(serde_json::json!({"revision":1,"signer_name":"Fictional declared signer","signer_role":"patient","signature_method":"typed","strokes":[],"acknowledged":true})),Some(token)).await.unwrap();
        assert_eq!(signed.status, 200);
        assert!(form_reply(router.clone(), form_id, None).await.is_err());
        let exported = form_reply(router.clone(), form_id, Some(token))
            .await
            .unwrap();
        let artifact: Value = serde_json::from_slice(&exported.body).unwrap();
        let transfer = serde_json::json!({"sections":["roster"]});
        let pending = dispatch(
            router.clone(),
            "POST",
            "/api/transfer/preview",
            Some(transfer.clone()),
            Some(token),
        )
        .await
        .unwrap();
        let pending: Value = serde_json::from_slice(&pending.body).unwrap();
        let approved =
            serde_json::json!({"selection":transfer,"digest":pending["digest"],"confirmed":true});
        assert!(
            transfer_reply(router.clone(), approved.clone(), None)
                .await
                .is_err()
        );
        let csv_bundle = transfer_reply(router.clone(), approved, Some(token))
            .await
            .unwrap();
        assert_eq!(csv_bundle.headers["content-type"], "application/zip");
        let selection = serde_json::json!({"patient_id":patient["id"],"sections":["forms","originals"],"recipient":"Example patient","purpose":"Fixture request","document_ids":[id],"exclude":[]});
        let preview = dispatch(
            router.clone(),
            "POST",
            "/api/copies/preview",
            Some(selection.clone()),
            Some(token),
        )
        .await
        .unwrap();
        assert_eq!(preview.status, 200);
        let review: Value = serde_json::from_slice(&preview.body).unwrap();
        assert_eq!(review["preview"]["counts"]["forms"], 1);
        let approved=dispatch(router.clone(),"POST","/api/copies/approve",Some(serde_json::json!({"request_id":"desktop-fixture-copy","confirmed":true,"digest":review["digest"],"selection":selection})),Some(token)).await.unwrap();
        assert_eq!(approved.status, 201);
        let row: Value = serde_json::from_slice(&approved.body).unwrap();
        let copy_id = row["id"].as_i64().unwrap();
        assert!(
            record_copy_reply(router.clone(), copy_id, None)
                .await
                .is_err()
        );
        let archive = record_copy_reply(router.clone(), copy_id, Some(token))
            .await
            .unwrap();
        assert_eq!(archive.headers["content-type"], "application/zip");
        assert!(archive.body.windows(original.len()).any(|a| a == original));
        assert_eq!(artifact["valid"], true);
        assert_eq!(artifact["sha256"].as_str().unwrap().len(), 64);
        assert!(
            artifact["canonical_payload"]
                .as_str()
                .unwrap()
                .contains("Fictional declared signer")
        );

        let patient_record: Value = serde_json::from_slice(&created.body).unwrap();
        let captured = dispatch(router.clone(), "POST", "/api/chart-annotations/capture", Some(serde_json::json!({"frame":{"patient_id":patient_record["id"],"view":"mouth","dentition":"permanent","layers":[]}})), Some(token)).await.unwrap();
        assert_eq!(captured.status, 200);
        let capture: Value = serde_json::from_slice(&captured.body).unwrap();
        let saved=dispatch(router.clone(),"POST","/api/chart-annotations/save",Some(serde_json::json!({"frame":capture["snapshot"]["frame"],"fingerprint":capture["fingerprint"],"strokes":[],"labels":[{"x":0.1,"y":0.1,"color":"black","text":"Fixture"}],"note":"Chart export fixture"})),Some(token)).await.unwrap();
        assert_eq!(saved.status, 201);
        let annotation: Value = serde_json::from_slice(&saved.body).unwrap();
        let annotation_id = annotation["id"].as_i64().unwrap();
        let png = STANDARD.encode(b"\x89PNG\r\n\x1a\nfixture");
        assert!(
            chart_rendered_reply(router.clone(), annotation_id, None, &png)
                .await
                .is_err()
        );
        assert!(
            chart_rendered_reply(router.clone(), 99999, Some(token), &png)
                .await
                .is_err()
        );
        assert!(
            chart_rendered_reply(router.clone(), annotation_id, Some(token), "invalid")
                .await
                .is_err()
        );
        assert!(
            chart_rendered_reply(
                router.clone(),
                annotation_id,
                Some(token),
                &STANDARD.encode(b"<svg/>")
            )
            .await
            .is_err()
        );
        let reply = chart_rendered_reply(router.clone(), annotation_id, Some(token), &png)
            .await
            .unwrap();
        assert_eq!(reply.headers["content-type"], "image/png");
        drop(router);
        std::fs::remove_file(path).unwrap();
    }
}

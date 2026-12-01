use crate::{
    model::{Attachment, Attribute, Definition, Item, Place, Snapshot},
    query::{item_detail_json, item_json, places_json, search},
    store::{is_conflict, Store, SCHEMA_VERSION},
};
use anyhow::{ensure, Context, Result};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::any,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::PathBuf, sync::Arc};
#[derive(Clone)]
pub struct App {
    pub store: Arc<Store>,
    pub data: PathBuf,
}
impl App {
    pub fn open(path: PathBuf) -> Result<Self> {
        fs::create_dir_all(&path)?;
        let store = Arc::new(Store::open(&path.join("inventory.redb"))?);
        Ok(Self { store, data: path })
    }
}
fn error(status: u16, message: &str) -> Response {
    (
        StatusCode::from_u16(status).unwrap(),
        Json(json!({"error":message})),
    )
        .into_response()
}
fn state_json(s: &Snapshot) -> Value {
    json!({"version":env!("CARGO_PKG_VERSION"),"schema_version":SCHEMA_VERSION,"public_fields":s.public_fields,"drafts":s.drafts,"files":s.files,"attachments":s.attachments,"attributes":s.attributes,"definitions":s.definitions,"items":s.items.iter().map(|(k,v)|(k.clone(),item_json(s,v))).collect::<BTreeMap<_,_>>(),"places":places_json(s)})
}
fn label(s: &Snapshot, kind: &str, id: &str) -> Result<Value> {
    let (name, code) = match kind {
        "item" => {
            let i = s.items.get(id).context("物料或资料条目不存在")?;
            (i.name.clone(), format!("P-{}", id[..8].to_uppercase()))
        }
        "place" | "container" => {
            let p = s.places.get(id).context("位置不存在")?;
            ensure!(
                (kind == "container") == p.model_id.is_some(),
                "标签目标类型与对象不一致"
            );
            (s.place_path(id), format!("L-{}", id[..8].to_uppercase()))
        }
        _ => anyhow::bail!("标签对象类型无效"),
    };
    Ok(
        json!({"entity_type":kind,"id":id,"name":name,"code":code,"uri":format!("inventory:{kind}:{id}")}),
    )
}
fn dispatch(app: &App, method: &str, path: &str, b: Value) -> Result<Value> {
    if path == "/api/reference-cycles" && method == "GET" {
        return Ok(json!({ "cycles": app.store.snapshot()?.reference_cycles() }));
    }
    if path == "/api/state" && method == "GET" {
        return Ok(state_json(&app.store.snapshot()?));
    }
    if path == "/api/attributes" && method == "GET" {
        return Ok(json!(app.store.snapshot()?.attributes));
    }
    if path == "/api/definitions" && method == "GET" {
        return Ok(json!(app.store.snapshot()?.definitions));
    }
    if path == "/api/public-fields" {
        match method {
            "GET" => return Ok(json!(app.store.snapshot()?.public_fields)),
            "PUT" => {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct PublicFieldSelection {
                    fields: BTreeMap<String, bool>,
                    expected: BTreeMap<String, bool>,
                }
                let update: PublicFieldSelection = serde_json::from_value(b)?;
                app.store
                    .save_public_fields(update.fields, update.expected)?;
                return Ok(json!({"saved": true}));
            }
            _ => {}
        }
    }
    if method == "POST" {
        match path {
            "/api/definitions/removal-preview" => {
                let request: crate::category_removal::DefinitionId = serde_json::from_value(b)?;
                return Ok(json!(crate::category_removal::preview(
                    &app.store.snapshot()?,
                    &request.id
                )?));
            }
            "/api/definitions/remove" => {
                return Ok(json!(crate::category_removal::remove(
                    &app.store,
                    serde_json::from_value(b)?
                )?));
            }
            "/api/classify/preview" => {
                let request = serde_json::from_value(b)?;
                return Ok(json!(crate::classify::preview(
                    &app.store.snapshot()?,
                    &request
                )?));
            }
            "/api/classify" => {
                let request = serde_json::from_value(b)?;
                return Ok(json!(crate::classify::apply(&app.store, &request)?));
            }
            _ => {}
        }
    }
    if path == "/api/query" && method == "POST" {
        return search(&app.store.snapshot()?, b);
    }
    let segments = path.trim_matches('/').split('/').collect::<Vec<_>>();
    if segments.len() == 3 && segments[..2] == ["api", "items"] && method == "GET" {
        let s = app.store.snapshot()?;
        return Ok(item_detail_json(
            &s,
            s.items.get(segments[2]).context("条目不存在")?,
        ));
    }
    if path == "/api/labels" && method == "POST" {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Targets {
            targets: Vec<Target>,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Target {
            kind: String,
            id: String,
        }
        let request: Targets = serde_json::from_value(b)?;
        ensure!(
            !request.targets.is_empty() && request.targets.len() <= 500,
            "请选择 1～500 个标签对象"
        );
        let s = app.store.snapshot()?;
        return Ok(
            json!({"schema":"component-stock.labels","version":1,"items":request.targets.iter().map(|t|label(&s,&t.kind,&t.id)).collect::<Result<Vec<_>>>()?}),
        );
    }
    if path == "/api/attachments" && ["POST", "PUT"].contains(&method) {
        return Ok(serde_json::to_value(
            app.store.attach(serde_json::from_value::<Attachment>(b)?)?,
        )?);
    }
    if method == "POST" {
        match path {
            "/api/organize/save" => {
                return Ok(json!(app.store.save_draft(serde_json::from_value(b)?)?))
            }
            "/api/organize/apply" => {
                return Ok(json!(app.store.apply_batch(serde_json::from_value(b)?)?))
            }
            "/api/organize/discard" => {
                return Ok(json!(app
                    .store
                    .discard_draft(serde_json::from_value(b)?)?))
            }
            _ => {}
        }
    }
    let create = method == "POST";
    if path == "/api/attributes" && ["POST", "PUT"].contains(&method) {
        return Ok(serde_json::to_value(app.store.save_attribute(
            serde_json::from_value::<Attribute>(b)?,
            create,
        )?)?);
    }
    if path == "/api/definitions" && ["POST", "PUT"].contains(&method) {
        return Ok(serde_json::to_value(app.store.save_definition(
            serde_json::from_value::<Definition>(b)?,
            create,
        )?)?);
    }
    if path == "/api/items" && ["POST", "PUT"].contains(&method) {
        let mut item: Item = serde_json::from_value(b.clone())?;
        if !create
            && ["public_values", "own_fields", "references"]
                .iter()
                .any(|key| b.get(key).is_none())
        {
            let snapshot = app.store.snapshot()?;
            let old = snapshot.items.get(&item.id).context("条目不存在")?;
            crate::model::revision(item.revision, old.revision)?;
            if b.get("public_values").is_none() {
                item.public_values.clone_from(&old.public_values);
            }
            if b.get("own_fields").is_none() {
                item.own_fields.clone_from(&old.own_fields);
            }
            if b.get("references").is_none() {
                item.references.clone_from(&old.references);
            }
        }
        return Ok(json!(app.store.save_item(item, create)?));
    }
    if path == "/api/places" && ["POST", "PUT"].contains(&method) {
        return Ok(serde_json::to_value(
            app.store
                .save_place(serde_json::from_value::<Place>(b)?, create)?,
        )?);
    }
    if path == "/api/quantities" && method == "PUT" {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            item_id: String,
            revision: u64,
            quantities: BTreeMap<String, u64>,
        }
        let q: Request = serde_json::from_value(b)?;
        return Ok(serde_json::to_value(app.store.quantities(
            &q.item_id,
            q.revision,
            q.quantities,
        )?)?);
    }
    anyhow::bail!("接口不存在")
}
// The page and its dependencies ship in the same executable as the API.
fn frontend_asset(path: &str) -> Option<(&'static str, &'static str)> {
    macro_rules! files {
        ($($name:literal),+ $(,)?) => {
            &[$((concat!("/", $name), include_str!(concat!("../static/", $name)))),+]
        };
    }
    const SCRIPTS: &[(&str, &str)] = files!(
        "files.js",
        "organize.js",
        "catalog.js",
        "place-editor.js",
        "item-editor.js",
        "value-picker.js",
        "references.js",
        "intake.js",
        "app.js",
    );
    const STYLES: &[(&str, &str)] = files!(
        "style.css",
        "catalog-editor.css",
        "item-editor.css",
        "value-picker.css"
    );
    if path == "/" {
        return Some((
            "text/html; charset=utf-8",
            include_str!("../static/index.html"),
        ));
    }
    let (assets, mime) = match path.rsplit_once('.')?.1 {
        "js" => (SCRIPTS, "application/javascript; charset=utf-8"),
        "css" => (STYLES, "text/css; charset=utf-8"),
        _ => return None,
    };
    assets
        .iter()
        .find(|(url, _)| *url == path)
        .map(|(_, body)| (mime, *body))
}

async fn handler(
    State(app): State<App>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path().to_owned();
    if method == Method::GET {
        if let Some((mime, s)) = frontend_asset(&path) {
            return (
                [
                    ("content-type", mime),
                    ("cache-control", "no-store"),
                    ("x-content-type-options", "nosniff"),
                ],
                s,
            )
                .into_response();
        }
    }
    if let Some(origin) = headers.get("origin") {
        let host = headers
            .get("host")
            .and_then(|h| h.to_str().ok())
            .unwrap_or("");
        let okay = origin
            .to_str()
            .ok()
            .and_then(|s| url::Url::parse(s).ok())
            .is_some_and(|u| &u[url::Position::BeforeHost..url::Position::AfterPort] == host);
        if !okay {
            return error(403, "不允许跨站访问");
        }
    }
    if path == "/api/files" && method == Method::POST {
        let params = uri.query().unwrap_or("").to_owned();
        let request: Result<crate::files::Upload> = (|| {
            let mut obj = serde_json::Map::new();
            for (k, v) in url::form_urlencoded::parse(params.as_bytes()) {
                ensure!(!obj.contains_key(k.as_ref()), "上传参数重复");
                obj.insert(k.into_owned(), Value::String(v.into_owned()));
            }
            Ok(serde_json::from_value(Value::Object(obj))?)
        })();
        let request = match request {
            Ok(v) => v,
            Err(e) => return error(400, &e.to_string()),
        };
        return match tokio::task::spawn_blocking(move || {
            crate::files::upload(&app.store, &app.data, request, &body)
        })
        .await
        {
            Ok(Ok(f)) => Json(json!(f)).into_response(),
            Ok(Err(e)) => error(400, &e.to_string()),
            Err(_) => error(500, "文件保存失败"),
        };
    }
    if method == Method::GET && path.starts_with("/api/files/") && path.ends_with("/content") {
        let id = path
            .trim_start_matches("/api/files/")
            .trim_end_matches("/content")
            .to_owned();
        return match tokio::task::spawn_blocking(move || {
            crate::files::read(&app.store, &app.data, &id)
        })
        .await
        {
            Ok(Ok((f, bytes))) => {
                let filename = f.relative_path.rsplit('/').next().unwrap();
                let encoded =
                    url::form_urlencoded::byte_serialize(filename.as_bytes()).collect::<String>();
                (
                    [
                        ("content-type", "application/octet-stream".to_owned()),
                        (
                            "content-disposition",
                            format!("attachment; filename*=UTF-8''{encoded}"),
                        ),
                        ("cache-control", "no-store".to_owned()),
                        ("x-content-type-options", "nosniff".to_owned()),
                    ],
                    bytes,
                )
                    .into_response()
            }
            Ok(Err(e)) => error(404, &e.to_string()),
            Err(_) => error(500, "文件读取失败"),
        };
    }
    if body.len() > 2 * 1024 * 1024 {
        return error(413, "JSON 请求不能超过 2 MiB");
    }
    if path == "/mcp" {
        return crate::mcp::handle(app, method, headers, body).await;
    }
    let b = if body.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice::<Value>(&body) {
            Ok(v) if v.is_object() => v,
            _ => return error(400, "请求必须是 JSON 对象"),
        }
    };
    let r = tokio::task::spawn_blocking(move || dispatch(&app, method.as_str(), &path, b)).await;
    match r {
        Ok(Ok(v)) => ([("cache-control", "no-store")], Json(v)).into_response(),
        Ok(Err(e)) => error(if is_conflict(&e) { 409 } else { 400 }, &format!("{e:#}")),
        Err(e) => {
            eprintln!("请求处理失败: {e}");
            error(500, "服务内部错误，请查看部署设备日志")
        }
    }
}
pub fn router(app: App) -> Router {
    Router::new()
        .fallback(any(handler))
        .layer(DefaultBodyLimit::max(crate::files::MAX_UPLOAD))
        .with_state(app)
}

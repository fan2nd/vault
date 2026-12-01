mod mcp_catalog_write;
mod mcp_organization;
mod mcp_selection;
mod mcp_transport;
mod request_receipts;
mod schema_six_fixture;
mod unclassified_fields;

use super::{
    api::{router, App},
    model::{Attribute, Binding, Cell, Definition, Item, Place},
    store::Store,
};
use axum::{
    body::{to_bytes, Body},
    http::Request,
};
use redb::{TableDefinition, WriteTransaction};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf};
use tower::ServiceExt;
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("stock-test-{}", uuid::Uuid::new_v4())))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn rows(tx: &WriteTransaction, name: &str, data: &[(&str, Value)]) {
    let mut table = tx
        .open_table(TableDefinition::<&str, &str>::new(name))
        .unwrap();
    for (key, value) in data {
        table.insert(*key, value.to_string().as_str()).unwrap();
    }
}

fn pairs(tx: &WriteTransaction, name: &str, data: &[((&str, &str), Value)]) {
    let mut table = tx
        .open_table(TableDefinition::<(&str, &str), &str>::new(name))
        .unwrap();
    for (key, value) in data {
        table.insert(*key, value.to_string().as_str()).unwrap();
    }
}

fn def(s: &Store, name: &str, fields: Vec<Attribute>) -> Definition {
    s.save_definition(
        Definition {
            id: String::new(),
            name: name.into(),
            fields: fields
                .into_iter()
                .map(|a| Binding {
                    retired: false,
                    binding_id: String::new(),
                    label: String::new(),
                    attribute_id: a.id,
                    required: false,
                    visible: true,
                })
                .collect(),
            revision: 0,
        },
        true,
    )
    .unwrap()
}
fn item(s: &Store, d: &Definition, kind: &str, name: &str) -> Item {
    s.save_item(
        serde_json::from_value(json!({"name":name,"definition_id":d.id,"kind":kind})).unwrap(),
        true,
    )
    .unwrap()
}
fn place(s: &Store, name: &str, parent: Option<String>, model: Option<String>) -> Place {
    s.save_place(
        Place {
            id: String::new(),
            name: name.into(),
            parent_id: parent,
            model_id: model,
            revision: 0,
        },
        true,
    )
    .unwrap()
}
fn field(s: &Store, kind: &str, target: &str) -> Attribute {
    s.save_attribute(
        Attribute {
            status: Default::default(),
            id: String::new(),
            name: "参数".into(),
            kind: kind.into(),
            multiple: true,
            revision: 0,
            unit: String::new(),
            target: target.into(),
            options: vec![],
        },
        true,
    )
    .unwrap()
}
async fn request(app: &App, method: &str, path: &str, body: Value) -> (u16, Value) {
    let response = router(app.clone())
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 3_000_000).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}
#[test]
fn zero_multiple_locations_persist_and_invalid_batch_rolls_back() {
    let t = Temp::new();
    {
        let s = Store::open(&t.0.join("inventory.redb")).unwrap();
        let d = def(&s, "阻容", vec![]);
        let i = item(&s, &d, "material", "10k 0603");
        let a = place(&s, "A", None, None);
        let b = place(&s, "B", None, None);
        let q = BTreeMap::from([(a.id.clone(), 0), (b.id.clone(), 27)]);
        let i = s.quantities(&i.id, i.revision, q.clone()).unwrap();
        assert_eq!(s.snapshot().unwrap().total(&i), 27);
        let mut invalid = q;
        invalid.insert(uuid::Uuid::new_v4().to_string(), 10);
        assert!(s.quantities(&i.id, i.revision, invalid).is_err());
        assert_eq!(s.snapshot().unwrap().items[&i.id], i);
    }
    let reopened = Store::open(&t.0.join("inventory.redb")).unwrap();
    let snap = reopened.snapshot().unwrap();
    let i = snap.items.values().next().unwrap();
    assert_eq!(snap.total(i), 27);
    assert!(i.quantities.values().any(|q| *q == 0));
}
#[test]
fn container_instances_and_hierarchy_cycle() {
    let t = Temp::new();
    let s = Store::open(&t.0.join("inventory.redb")).unwrap();
    let d = def(&s, "收纳盒", vec![]);
    let mut i = item(&s, &d, "material", "24格盒");
    i.container = true;
    let i = s.save_item(i, false).unwrap();
    let mut root = place(&s, "工作台", None, None);
    let a = place(&s, "盒1", Some(root.id.clone()), Some(i.id.clone()));
    place(&s, "盒2", Some(root.id.clone()), Some(i.id.clone()));
    let slot = place(&s, "01", Some(a.id.clone()), None);
    root.parent_id = Some(slot.id.clone());
    assert!(s.save_place(root, false).is_err());
    let snap = s.snapshot().unwrap();
    assert_eq!(snap.total(&i), 2);
    assert_eq!(snap.place_path(&slot.id), "工作台 / 盒1 / 01");
    assert!(s.quantities(&i.id, i.revision, BTreeMap::new()).is_err());
}

#[test]
fn item_details_and_stock_save_atomically_and_reject_stale_drafts() {
    let t = Temp::new();
    let s = Store::open(&t.0.join("inventory.redb")).unwrap();
    let d = def(&s, "电阻", vec![]);
    let p = place(&s, "抽屉", None, None);
    let mut draft: Item = serde_json::from_value(json!({
        "kind":"material", "name":"10k", "definition_id":d.id,
        "quantities":{p.id.clone():0}
    }))
    .unwrap();
    let saved = s.save_item(draft.clone(), true).unwrap();
    assert_eq!(saved.quantities[&p.id], 0);
    draft = saved.clone();
    draft.name = "10k 1%".into();
    draft.quantities.insert(p.id.clone(), 12);
    let updated = s.save_item(draft, false).unwrap();
    assert_eq!(updated.revision, saved.revision + 1);
    assert!(s.save_item(saved, false).is_err());
    let mut invalid = updated.clone();
    invalid.name = "不应写入".into();
    invalid
        .quantities
        .insert(uuid::Uuid::new_v4().to_string(), 2);
    assert!(s.save_item(invalid, false).is_err());
    let snapshot = s.snapshot().unwrap();
    assert_eq!(snapshot.items[&updated.id].name, "10k 1%");
    assert_eq!(snapshot.items[&updated.id].quantities[&p.id], 12);
}
#[test]
fn extensible_reference_roles_survive_rename_and_guard_schema() {
    let t = Temp::new();
    let s = Store::open(&t.0.join("inventory.redb")).unwrap();
    let makers = def(&s, "厂商", vec![]);
    let mut a = item(&s, &makers, "list", "甲");
    let b = item(&s, &makers, "list", "乙");
    let f = field(&s, "reference", &makers.id);
    let mut boards = def(&s, "开发板", vec![f.clone()]);
    let mut board = item(&s, &boards, "material", "开发板A");
    board.values.insert(
        f.id.clone(),
        vec![
            Cell {
                value: json!(a.id),
                role: "芯片厂商".into(),
            },
            Cell {
                value: json!(b.id),
                role: "板卡厂商".into(),
            },
        ],
    );
    let board = s.save_item(board, false).unwrap();
    a.name = "甲（新名称）".into();
    s.save_item(a, false).unwrap();
    assert_eq!(
        s.snapshot().unwrap().items[&board.id].values[&f.id].len(),
        2
    );
    let mut changed = f.clone();
    changed.multiple = false;
    assert!(s.save_attribute(changed, false).is_err());
    boards.fields.clear();
    assert!(s.save_definition(boards, false).is_err());
    let mut bad = board.clone();
    bad.values.get_mut(&f.id).unwrap()[0].value = json!(board.id);
    assert!(s.save_item(bad, false).is_err());
}
#[tokio::test]
async fn mcp_catalog_advertises_distinct_read_and_write_tools_without_keys() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    assert!(!t.0.join("admin-key").exists());
    assert!(!t.0.join("reader-key").exists());
    assert_eq!(request(&app, "GET", "/api/state", json!({})).await.0, 200);
    let (code, d) = request(&app, "POST", "/api/definitions", json!({"name":"电阻"})).await;
    assert_eq!(code, 200);
    let (code, i) = request(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"material","name":"1k","definition_id":d["id"]}),
    )
    .await;
    assert_eq!(code, 200);
    let before = app.store.snapshot().unwrap();
    let(_,r)=request(&app,"POST","/mcp",json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"write_item","arguments":{"id":i["id"],"name":"changed"}}})).await;
    assert_eq!(r["error"]["code"], -32602);
    assert_eq!(app.store.snapshot().unwrap(), before);
    let (_, tools) = request(
        &app,
        "POST",
        "/mcp",
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    )
    .await;
    let names = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["name"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    let core_queries = [
        "search_items",
        "get_item",
        "list_attributes",
        "list_public_fields",
        "list_definitions",
        "list_places",
    ];
    let listed = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(names.len(), listed.len(), "tool names must be unique");
    assert!(core_queries.iter().all(|name| names.contains(name)));
    assert!(names.contains("update_item"));
    for tool in listed {
        let read_only = tool["annotations"]["readOnlyHint"].as_bool().unwrap();
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object");
        if tool["name"] == "update_item" {
            assert!(!read_only);
        }
        if !core_queries.contains(&tool["name"].as_str().unwrap()) {
            continue;
        }
        assert!(read_only);
        let mut args = json!({});
        if let Some(required) = schema["required"].as_array() {
            for property in required {
                let property = property.as_str().unwrap();
                assert!(schema["properties"].get(property).is_some());
                assert_eq!(property, "id");
                args[property] = i["id"].clone();
            }
        }
        let (_, reply) = request(
            &app,
            "POST",
            "/mcp",
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                   "params": {"name": tool["name"], "arguments": args}}),
        )
        .await;
        assert!(reply.get("error").is_none(), "{reply}");
        assert_ne!(reply["result"]["isError"], true, "{reply}");
        assert!(reply["result"]["content"][0]["text"].is_string(), "{reply}");
    }
    assert_eq!(app.store.snapshot().unwrap(), before);
}
#[tokio::test]
async fn concurrent_quantity_edits_have_one_winner() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let d = def(&app.store, "电阻", vec![]);
    let i = item(&app.store, &d, "material", "1k");
    let p = place(&app.store, "A", None, None);
    let q1 = json!({"item_id":i.id,"revision":i.revision,"quantities":{p.id.clone():1}});
    let q2 = json!({"item_id":i.id,"revision":i.revision,"quantities":{p.id.clone():2}});
    let (a, b) = tokio::join!(
        request(&app, "PUT", "/api/quantities", q1),
        request(&app, "PUT", "/api/quantities", q2)
    );
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    assert_eq!(
        app.store.snapshot().unwrap().items[&i.id].revision,
        i.revision + 1
    );
}
#[tokio::test]
async fn numeric_filter_requires_one_matching_value_and_excludes_missing() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let f = field(&app.store, "number", "");
    let d = def(&app.store, "芯片", vec![f.clone()]);
    item(&app.store, &d, "material", "未知");
    let mut i = item(&app.store, &d, "material", "多值");
    i.values.insert(
        f.id.clone(),
        vec![
            Cell {
                value: json!(1),
                role: String::new(),
            },
            Cell {
                value: json!(10),
                role: String::new(),
            },
        ],
    );
    app.store.save_item(i, false).unwrap();
    let (_, r) = request(
        &app,
        "POST",
        "/api/query",
        json!({"filters":[{"field_id":f.id,"min":3,"max":8}]}),
    )
    .await;
    assert_eq!(r["total"], 0);
    let (_, r) = request(
        &app,
        "POST",
        "/api/query",
        json!({"filters":[{"field_id":f.id,"min":8,"max":12}]}),
    )
    .await;
    assert_eq!(r["total"], 1);
}
#[tokio::test]
async fn labels_contain_stable_identity_without_printer_dependency() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let p = place(&app.store, "A", None, None);
    let (status, r) = request(
        &app,
        "POST",
        "/api/labels",
        json!({"targets":[{"kind":"place","id":p.id}]}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(r["items"][0]["id"], p.id);
    assert_eq!(r["schema"], "component-stock.labels");
    assert_eq!(
        request(
            &app,
            "POST",
            "/api/labels",
            json!({"targets":[{"kind":"container","id":p.id}]})
        )
        .await
        .0,
        400
    );
}
#[tokio::test]
async fn negative_fractional_and_unknown_fields_are_rejected() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let d = def(&app.store, "电容", vec![]);
    let i = item(&app.store, &d, "material", "100nF");
    let p = place(&app.store, "A", None, None);
    for n in [json!(-1), json!(0.5)] {
        assert_eq!(
            request(
                &app,
                "PUT",
                "/api/quantities",
                json!({"item_id":i.id,"revision":i.revision,"quantities":{p.id.clone():n}})
            )
            .await
            .0,
            400
        );
    }
    let mut bad = i;
    bad.values.insert(
        uuid::Uuid::new_v4().to_string(),
        vec![Cell {
            value: json!(1),
            role: String::new(),
        }],
    );
    assert!(app.store.save_item(bad, false).is_err());
}

#[test]
fn shared_attribute_has_one_definition_and_independent_kind_settings() {
    let t = Temp::new();
    let s = Store::open(&t.0.join("inventory.redb")).unwrap();
    let mut voltage = field(&s, "number", "");
    voltage.name = "额定电压".into();
    voltage.unit = "V".into();
    let voltage = s.save_attribute(voltage, false).unwrap();
    let a = def(&s, "电机", vec![voltage.clone()]);
    let mut b = def(&s, "模块", vec![voltage.clone()]);
    b.fields[0].visible = false;
    b.fields[0].required = true;
    let b = s.save_definition(b, false).unwrap();
    let mut motor = item(&s, &a, "material", "M1");
    motor.values.insert(
        voltage.id.clone(),
        vec![Cell {
            value: json!(12),
            role: String::new(),
        }],
    );
    let motor = s.save_item(motor, false).unwrap();
    let mut renamed = voltage.clone();
    renamed.name = "额定输入电压".into();
    let renamed = s.save_attribute(renamed, false).unwrap();
    let snap = s.snapshot().unwrap();
    assert_eq!(snap.attributes.len(), 1);
    assert_eq!(
        snap.definitions[&a.id].fields[0].attribute_id,
        snap.definitions[&b.id].fields[0].attribute_id
    );
    assert!(snap.definitions[&a.id].fields[0].visible);
    assert!(!snap.definitions[&b.id].fields[0].visible);
    assert_eq!(snap.items[&motor.id].values[&voltage.id][0].value, 12);
    let mut incompatible = renamed;
    incompatible.unit = "mV".into();
    assert!(s.save_attribute(incompatible, false).is_err());
    let mut stale = voltage;
    stale.name = "旧页面修改".into();
    assert!(crate::store::is_conflict(
        &s.save_attribute(stale, false).unwrap_err()
    ));
}
#[test]
fn binding_changes_are_atomic_and_values_cannot_bypass_kind() {
    let t = Temp::new();
    let s = Store::open(&t.0.join("inventory.redb")).unwrap();
    let f = field(&s, "text", "");
    let g = field(&s, "number", "");
    let mut d = def(&s, "电阻", vec![f.clone()]);
    let i = item(&s, &d, "material", "R1");
    d.fields.push(Binding {
        retired: false,
        binding_id: String::new(),
        label: String::new(),
        attribute_id: g.id.clone(),
        required: true,
        visible: true,
    });
    assert!(s.save_definition(d.clone(), false).is_err());
    assert_eq!(s.snapshot().unwrap().definitions[&d.id].fields.len(), 1);
    let mut bad = i.clone();
    bad.values.insert(
        g.id,
        vec![Cell {
            value: json!(1),
            role: String::new(),
        }],
    );
    assert!(s.save_item(bad, false).is_err());
    d.fields.pop();
    d.fields.push(d.fields[0].clone());
    assert!(s.save_definition(d, false).is_err());
    assert_eq!(s.snapshot().unwrap().items[&i.id], i);
}
#[test]
fn typed_properties_validate_ranges_urls_dates_options_and_multi_values() {
    let t = Temp::new();
    let s = Store::open(&t.0.join("inventory.redb")).unwrap();
    let mut attrs = vec![];
    for kind in [
        "text", "number", "range", "boolean", "date", "option", "url",
    ] {
        let mut a = Attribute {
            status: Default::default(),
            id: String::new(),
            name: kind.into(),
            kind: kind.into(),
            multiple: true,
            unit: String::new(),
            target: String::new(),
            options: vec![],
            revision: 0,
        };
        if kind == "option" {
            a.options = vec!["A".into(), "B".into()]
        }
        attrs.push(s.save_attribute(a, true).unwrap());
    }
    let d = def(&s, "参数测试", attrs.clone());
    let mut i = item(&s, &d, "material", "器件");
    let values = [
        json!("中文名称"),
        json!(0),
        json!({"min":-20,"max":85}),
        json!(false),
        json!("2024-02-29"),
        json!("B"),
        json!("https://example.com/spec.pdf"),
    ];
    for (a, v) in attrs.iter().zip(values) {
        i.values.insert(
            a.id.clone(),
            vec![Cell {
                value: v,
                role: String::new(),
            }],
        );
    }
    let good = s.save_item(i, false).unwrap();
    let invalid = [
        json!(false),
        json!("12V"),
        json!({"min":20,"max":10}),
        json!("false"),
        json!("2025-02-29"),
        json!("C"),
        json!("javascript:alert(1)"),
    ];
    for (a, v) in attrs.iter().zip(invalid) {
        let mut bad = good.clone();
        bad.values.get_mut(&a.id).unwrap()[0].value = v;
        assert!(
            s.save_item(bad, false).is_err(),
            "{} accepted wrong type",
            a.kind
        );
    }
    assert_eq!(s.snapshot().unwrap().items[&good.id], good);
}
#[test]
fn arbitrary_complex_objects_keep_identity_and_nested_references() {
    let t = Temp::new();
    let s = Store::open(&t.0.join("inventory.redb")).unwrap();
    let names = field(&s, "text", "");
    let orgs = def(&s, "组织", vec![names.clone()]);
    let mut org = item(&s, &orgs, "list", "示例厂商");
    org.values.insert(
        names.id.clone(),
        vec![
            Cell {
                value: json!("历史中文名"),
                role: String::new(),
            },
            Cell {
                value: json!("Former English Name"),
                role: String::new(),
            },
        ],
    );
    let mut org = s.save_item(org, false).unwrap();
    let maker = field(&s, "reference", &orgs.id);
    let packages = def(&s, "封装", vec![maker.clone()]);
    let mut pkg = item(&s, &packages, "list", "定制封装");
    pkg.values.insert(
        maker.id.clone(),
        vec![Cell {
            value: json!(org.id),
            role: "制造商".into(),
        }],
    );
    let pkg = s.save_item(pkg, false).unwrap();
    let package = field(&s, "reference", &packages.id);
    let parts = def(&s, "芯片", vec![package.clone()]);
    let mut part = item(&s, &parts, "material", "芯片A");
    part.values.insert(
        package.id.clone(),
        vec![Cell {
            value: json!(pkg.id),
            role: String::new(),
        }],
    );
    let part = s.save_item(part, false).unwrap();
    org.name = "新名称".into();
    s.save_item(org.clone(), false).unwrap();
    let snap = s.snapshot().unwrap();
    let pkg_id = snap.items[&part.id].values[&package.id][0]
        .value
        .as_str()
        .unwrap();
    let org_id = snap.items[pkg_id].values[&maker.id][0]
        .value
        .as_str()
        .unwrap();
    assert_eq!(org_id, org.id);
    assert_eq!(snap.items[org_id].name, "新名称");
    assert_eq!(snap.items[org_id].values[&names.id].len(), 2);
}
fn schema_entries(tx: &redb::ReadTransaction) -> BTreeMap<String, u64> {
    use redb::ReadableTable;
    let meta = tx
        .open_table(TableDefinition::<&str, u64>::new("meta"))
        .unwrap();
    meta.iter()
        .unwrap()
        .map(|r| {
            let (k, v) = r.unwrap();
            (k.value().to_owned(), v.value())
        })
        .collect()
}

#[test]
fn old_and_official_schema_one_are_distinguished_by_physical_layout() {
    use redb::{Database, TableHandle};
    let temp = Temp::new();
    let path = temp.0.join("inventory.redb");
    std::fs::create_dir_all(&temp.0).unwrap();
    let def_id = new_id();
    let item_id = new_id();
    let def = json!({"id":def_id,"kind":"material","name":"旧种类","fields":[],"revision":1});
    let item =
        json!({"id":item_id,"definition_id":def_id,"name":"旧记录","values":{},"revision":2});
    {
        let db = Database::create(&path).unwrap();
        let tx = db.begin_write().unwrap();
        tx.open_table(TableDefinition::<&str, u64>::new("meta"))
            .unwrap()
            .insert("schema", 1)
            .unwrap();
        rows(&tx, "definitions", &[(&def_id, def.clone())]);
        rows(&tx, "items", &[(&item_id, item.clone())]);
        rows(&tx, "places", &[]);
        tx.commit().unwrap();
    }
    let error = Store::open(&path).err().expect("reject legacy schema 1");
    assert!(
        format!("{error:#}").contains("数据库格式不兼容"),
        "{error:#}"
    );
    let db = Database::open(&path).unwrap();
    let tx = db.begin_read().unwrap();
    let names: std::collections::BTreeSet<_> = tx
        .list_tables()
        .unwrap()
        .map(|t| t.name().to_owned())
        .collect();
    assert_eq!(
        names,
        ["definitions", "items", "meta", "places"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    );
    assert_eq!(schema_entries(&tx), BTreeMap::from([("schema".into(), 1)]));
    for (table, key, value) in [("definitions", def_id, def), ("items", item_id, item)] {
        let rows = tx
            .open_table(TableDefinition::<&str, &str>::new(table))
            .unwrap();
        assert_eq!(
            rows.get(key.as_str()).unwrap().unwrap().value(),
            value.to_string()
        );
    }
}

#[test]
fn unversioned_tables_and_future_schemas_are_preserved() {
    use redb::{Database, TableDefinition};
    const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
    const RECORDS: TableDefinition<&str, &str> = TableDefinition::new("records");
    let future_version = 7; // First unsupported pre-1.0 schema.
    for (has_meta, version) in [(false, None), (true, None), (true, Some(future_version))] {
        let t = Temp::new();
        std::fs::create_dir_all(&t.0).unwrap();
        let path = t.0.join("inventory.redb");
        {
            let db = Database::create(&path).unwrap();
            let tx = db.begin_write().unwrap();
            tx.open_table(RECORDS)
                .unwrap()
                .insert("before", "original")
                .unwrap();
            if has_meta {
                let mut meta = tx.open_table(META).unwrap();
                meta.insert("other", 9).unwrap();
                if let Some(v) = version {
                    meta.insert("schema", v).unwrap();
                }
            }
            tx.commit().unwrap();
        }
        let error = Store::open(&path)
            .err()
            .expect("startup should refuse this fixture");
        let expected = if version.is_some() {
            "数据库格式不兼容"
        } else {
            "缺少版本标记"
        };
        assert!(error.to_string().contains(expected), "{error:#}");
        let db = Database::open(&path).unwrap();
        let tx = db.begin_read().unwrap();
        assert_eq!(
            tx.list_tables().unwrap().count(),
            if has_meta { 2 } else { 1 }
        );
        assert_eq!(
            tx.open_table(RECORDS)
                .unwrap()
                .get("before")
                .unwrap()
                .unwrap()
                .value(),
            "original"
        );
        if has_meta {
            let meta = tx.open_table(META).unwrap();
            assert_eq!(meta.get("other").unwrap().unwrap().value(), 9);
            assert_eq!(meta.get("schema").unwrap().map(|v| v.value()), version);
        }
    }
}

#[test]
fn new_database_uses_a_single_version_key_and_reopens_normalized_records() {
    let temp = Temp::new();
    let path = temp.0.join("inventory.redb");
    let store = Store::open(&path).unwrap();
    let attr = field(&store, "number", "");
    let d = def(&store, "电阻", vec![attr.clone()]);
    let mut i = item(&store, &d, "material", "样品");
    let cell = Cell {
        value: json!(0),
        role: String::new(),
    };
    i.values.insert(d.fields[0].binding_id.clone(), vec![cell]);
    let i = store.save_item(i, false).unwrap();
    drop(store);

    let db = redb::Database::open(&path).unwrap();
    let tx = db.begin_read().unwrap();
    assert_eq!(schema_entries(&tx), BTreeMap::from([("schema".into(), 1)]));
    let records = tx
        .open_table(TableDefinition::<&str, &str>::new("records"))
        .unwrap();
    let head: Value =
        serde_json::from_str(records.get(i.id.as_str()).unwrap().unwrap().value()).unwrap();
    for derived in ["values", "quantities", "definition_id"] {
        assert!(head.get(derived).is_none());
    }
    let categories = tx
        .open_table(TableDefinition::<(&str, &str), ()>::new(
            "record_categories",
        ))
        .unwrap();
    assert!(categories
        .get((i.id.as_str(), d.id.as_str()))
        .unwrap()
        .is_some());
    let kinds = tx
        .open_table(TableDefinition::<&str, &str>::new("kinds"))
        .unwrap();
    let head: Value =
        serde_json::from_str(kinds.get(d.id.as_str()).unwrap().unwrap().value()).unwrap();
    assert!(head.get("fields").is_none());
    let values = tx
        .open_table(TableDefinition::<(&str, &str, &str), &str>::new(
            "kind_values",
        ))
        .unwrap();
    assert!(values
        .get((
            i.id.as_str(),
            d.id.as_str(),
            d.fields[0].binding_id.as_str()
        ))
        .unwrap()
        .is_some());
    drop((records, categories, kinds, values));
    drop(tx);
    drop(db);
    let reopened = Store::open(&path).unwrap();
    assert_eq!(reopened.snapshot().unwrap().items[&i.id], i);
}

#[test]
fn existing_unreadable_files_are_not_reinitialized() {
    let tmp = Temp::new();
    std::fs::create_dir_all(&tmp.0).unwrap();
    let path = tmp.0.join("inventory.redb");
    for bytes in [&b""[..], &b"other database format"[..]] {
        std::fs::write(&path, bytes).unwrap();
        assert!(Store::open(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
}

#[tokio::test]
async fn attributes_and_schema_are_available_without_keys() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let (code, a) = request(
        &app,
        "POST",
        "/api/attributes",
        json!({"name":"公共属性","kind":"number","unit":"V"}),
    )
    .await;
    assert_eq!(code, 200);
    let (_, state) = request(&app, "GET", "/api/state", json!({})).await;
    assert_eq!(state["version"], env!("CARGO_PKG_VERSION"));
    assert!(state.get("schema_family").is_none());
    assert_eq!(state["schema_version"], crate::store::SCHEMA_VERSION);
    assert_eq!(state["attributes"][a["id"].as_str().unwrap()]["unit"], "V");
    let (_, mcp) = request(
        &app,
        "POST",
        "/mcp",
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_attributes"}}),
    )
    .await;
    assert!(mcp["result"].get("isError").is_none());
}

#[test]
fn readable_files_preserve_original_name_reuse_content_and_detect_external_edits() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let d = def(&app.store, "电机", vec![]);
    let i = item(&app.store, &d, "material", "型号A");
    let j = item(&app.store, &d, "material", "型号B");
    let request = crate::files::Upload {
        owner_id: i.id.clone(),
        title: "中文尺寸图".into(),
        folder: "电机/型号A".into(),
        filename: "download_123.PDF".into(),
        purpose: "尺寸图".into(),
    };
    let bytes = b"example file content";
    let f = crate::files::upload(&app.store, &t.0, request, bytes).unwrap();
    assert!(f.relative_path.starts_with("电机/型号A/中文尺寸图--"));
    assert!(f.relative_path.ends_with(".pdf"));
    assert_eq!(f.original_name, "download_123.PDF");
    assert_eq!(
        crate::files::read(&app.store, &t.0, &f.id).unwrap().1,
        bytes
    );
    app.store
        .attach(crate::model::Attachment {
            owner_id: j.id,
            file_id: f.id.clone(),
            purpose: "参考尺寸".into(),
            revision: 0,
        })
        .unwrap();
    let s = app.store.snapshot().unwrap();
    assert_eq!(s.files.len(), 1);
    assert_eq!(s.attachments.len(), 2);
    std::fs::write(
        t.0.join("files").join(&f.relative_path),
        vec![b'x'; bytes.len()],
    )
    .unwrap();
    assert!(crate::files::read(&app.store, &t.0, &f.id).is_err());
}
#[test]
fn file_paths_cannot_escape_and_missing_owner_creates_no_files() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let d = def(&app.store, "电机", vec![]);
    let i = item(&app.store, &d, "material", "M");
    for folder in ["../outside", "/absolute", "a/../../b", "a\\b"] {
        let req = crate::files::Upload {
            owner_id: i.id.clone(),
            title: "手册".into(),
            folder: folder.into(),
            filename: "a.pdf".into(),
            purpose: String::new(),
        };
        assert!(crate::files::upload(&app.store, &t.0, req, b"abc").is_err());
    }
    assert!(app.store.snapshot().unwrap().files.is_empty());
    let req = crate::files::Upload {
        owner_id: "missing".into(),
        title: "手册".into(),
        folder: "资料".into(),
        filename: "a.pdf".into(),
        purpose: String::new(),
    };
    assert!(crate::files::upload(&app.store, &t.0, req, b"abc").is_err());
    assert!(!t.0.join("files/资料").exists());
}
#[cfg(unix)]
#[test]
fn file_symlink_directory_is_not_followed() {
    let t = Temp::new();
    let outside = Temp::new();
    std::fs::create_dir_all(&outside.0).unwrap();
    let app = App::open(t.0.clone()).unwrap();
    std::fs::create_dir(t.0.join("files")).unwrap();
    std::os::unix::fs::symlink(&outside.0, t.0.join("files/link")).unwrap();
    let d = def(&app.store, "器件", vec![]);
    let i = item(&app.store, &d, "material", "A");
    let req = crate::files::Upload {
        owner_id: i.id,
        title: "手册".into(),
        folder: "link".into(),
        filename: "a.pdf".into(),
        purpose: String::new(),
    };
    assert!(crate::files::upload(&app.store, &t.0, req, b"abc").is_err());
    assert_eq!(std::fs::read_dir(&outside.0).unwrap().count(), 0);
}
#[tokio::test]
async fn embedded_page_dependencies_are_served_by_the_same_application() {
    let dir = Temp::new();
    let app = router(App::open(dir.0.clone()).unwrap());
    let get = |path| Request::get(path).body(Body::empty()).unwrap();
    let page = app.clone().oneshot(get("/")).await.unwrap();
    assert_eq!(page.status(), 200);
    let html = String::from_utf8(
        to_bytes(page.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    for path in html
        .split('"')
        .filter(|s| s.starts_with('/') && (s.ends_with(".js") || s.ends_with(".css")))
    {
        let asset = app.clone().oneshot(get(path)).await.unwrap();
        assert_eq!(asset.status(), 200, "missing embedded file {path}");
        let mime = if path.ends_with(".js") {
            "application/javascript"
        } else {
            "text/css"
        };
        assert!(
            asset.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with(mime),
            "{path}"
        );
        assert!(
            !to_bytes(asset.into_body(), usize::MAX)
                .await
                .unwrap()
                .is_empty(),
            "{path}"
        );
    }
}

#[tokio::test]
async fn files_upload_and_download_without_keys_and_survive_restart() {
    let t = Temp::new();
    let file_id;
    {
        let app = App::open(t.0.clone()).unwrap();
        let d = def(&app.store, "芯片", vec![]);
        let i = item(&app.store, &d, "material", "C1");
        let params = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("owner_id", &i.id)
            .append_pair("title", "中文手册")
            .append_pair("folder", "芯片/C1")
            .append_pair("filename", "bad-name.pdf")
            .finish();
        {
            let response = router(app.clone())
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(format!("/api/files?{params}"))
                        .body(Body::from("example PDF"))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status().as_u16(), 200);
        }
        file_id = app
            .store
            .snapshot()
            .unwrap()
            .files
            .values()
            .next()
            .unwrap()
            .id
            .clone();
    }
    let app = App::open(t.0.clone()).unwrap();
    let response = router(app.clone())
        .oneshot(
            Request::builder()
                .uri(format!("/api/files/{file_id}/content"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert!(response.headers()["content-disposition"]
        .to_str()
        .unwrap()
        .starts_with("attachment;"));
    assert_eq!(
        &to_bytes(response.into_body(), 100).await.unwrap()[..],
        b"example PDF"
    );
}

#[test]
fn file_attribute_reuses_registered_file_and_rejects_missing_id() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let f = field(&app.store, "file", "");
    let d = def(&app.store, "零件", vec![f.clone()]);
    let mut i = item(&app.store, &d, "material", "A");
    let record = crate::files::upload(
        &app.store,
        &t.0,
        crate::files::Upload {
            owner_id: i.id.clone(),
            title: "尺寸图".into(),
            folder: "零件/A".into(),
            filename: "a.pdf".into(),
            purpose: String::new(),
        },
        b"data",
    )
    .unwrap();
    i.values.insert(
        f.id.clone(),
        vec![Cell {
            value: json!(record.id),
            role: String::new(),
        }],
    );
    let good = app.store.save_item(i, false).unwrap();
    let mut bad = good.clone();
    bad.values.get_mut(&f.id).unwrap()[0].value = json!("missing");
    assert!(app.store.save_item(bad, false).is_err());
    assert_eq!(app.store.snapshot().unwrap().items[&good.id], good);
}

fn set_references(item: &mut Item, reference: &Attribute, targets: &[&Item]) {
    let cells = targets
        .iter()
        .map(|target| Cell {
            value: json!(target.id),
            role: String::new(),
        })
        .collect();
    item.values.insert(reference.id.clone(), cells);
}

#[test]
fn reference_guard_allows_diamonds_and_rejects_new_cycle_with_field_labels() {
    let t = Temp::new();
    let store = Store::open(&t.0.join("inventory.redb")).unwrap();
    let reference = field(&store, "reference", "*");
    let kind = def(&store, "零件", vec![reference.clone()]);
    let mut board = item(&store, &kind, "material", "开发板");
    let mut chip = item(&store, &kind, "material", "芯片");
    let mut maker = item(&store, &kind, "material", "厂商");
    set_references(&mut board, &reference, &[&chip, &maker, &maker]);
    board.values.get_mut(&reference.id).unwrap()[1].role = "芯片厂商".into();
    board.values.get_mut(&reference.id).unwrap()[2].role = "板子厂商".into();
    set_references(&mut chip, &reference, &[&maker]);
    let mut board = store.save_item(board, false).unwrap();
    let chip = store.save_item(chip, false).unwrap();
    let before = store.snapshot().unwrap();
    assert!(before.reference_cycles().is_empty());

    set_references(&mut maker, &reference, &[&board]);
    let err = store
        .save_item(maker.clone(), false)
        .unwrap_err()
        .to_string();
    assert_eq!(err, "对象引用成环：厂商 —参数→ 开发板 —参数→ 厂商");
    assert_eq!(before, store.snapshot().unwrap());
    set_references(&mut board, &reference, &[&chip]);
    store.save_item(board, false).unwrap();
    let before = store.snapshot().unwrap();
    let err = store
        .save_item(maker.clone(), false)
        .unwrap_err()
        .to_string();
    assert_eq!(
        err,
        "对象引用成环：厂商 —参数→ 开发板 —参数→ 芯片 —参数→ 厂商"
    );
    let itself = maker.clone();
    set_references(&mut maker, &reference, &[&itself]);
    assert!(store
        .save_item(maker, false)
        .unwrap_err()
        .to_string()
        .contains("厂商 —参数→ 厂商"));
    assert_eq!(before, store.snapshot().unwrap());
}

#[test]
fn concurrent_opposite_object_references_cannot_both_commit() {
    use std::sync::Barrier;
    let t = Temp::new();
    let store = Store::open(&t.0.join("inventory.redb")).unwrap();
    let reference = field(&store, "reference", "*");
    let kind = def(&store, "资料", vec![reference.clone()]);
    let mut left = item(&store, &kind, "list", "甲");
    let mut right = item(&store, &kind, "list", "乙");
    set_references(&mut left, &reference, &[&right]);
    set_references(&mut right, &reference, &[&left]);
    let ready = Barrier::new(2);
    let insert = |source: Item| {
        ready.wait();
        store.save_item(source, false)
    };
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| insert(left));
        let b = s.spawn(|| insert(right));
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_ne!(a.is_ok(), b.is_ok());
    assert!(a
        .err()
        .or_else(|| b.err())
        .unwrap()
        .to_string()
        .contains("对象引用成环"));
    assert!(store.snapshot().unwrap().reference_cycles().is_empty());
}

#[tokio::test]
async fn existing_reference_cycle_is_diagnosed_and_can_be_repaired() {
    use redb::{Database, TableDefinition};
    let temp = Temp::new();
    let path = temp.0.join("inventory.redb");
    let (reference, left, right, third);
    {
        let store = Store::open(&path).unwrap();
        reference = field(&store, "reference", "*");
        let kind = def(&store, "组织", vec![reference.clone()]);
        left = item(&store, &kind, "list", "组织甲");
        right = item(&store, &kind, "list", "组织乙");
        third = item(&store, &kind, "list", "组织丙");
    }
    // Inject existing cycles without passing through the write-time cycle check.
    {
        let db = Database::open(&path).unwrap();
        let tx = db.begin_write().unwrap();
        let mut rows = tx
            .open_table(TableDefinition::<(&str, &str, &str), &str>::new(
                "kind_values",
            ))
            .unwrap();
        for (source, target) in [(&left, &right), (&right, &left), (&third, &third)] {
            rows.insert(
                (
                    source.id.as_str(),
                    source.definition_id.as_str(),
                    reference.id.as_str(),
                ),
                json!([{"value":target.id}]).to_string().as_str(),
            )
            .unwrap();
        }
        drop(rows);
        tx.commit().unwrap();
    }

    let app = App::open(temp.0.clone()).unwrap();
    let (status, result) = request(&app, "GET", "/api/reference-cycles", json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(result["cycles"].as_array().unwrap().len(), 2);
    let mut object = app.store.snapshot().unwrap().items[&left.id].clone();
    object.notes = "资料待核实".into();
    let mut saved = app.store.save_item(object, false).unwrap();
    saved.values.remove(&reference.id);
    app.store.save_item(saved, false).unwrap();
    let (_, result) = request(&app, "GET", "/api/reference-cycles", json!({})).await;
    assert_eq!(result["cycles"][0]["path"], json!([third.id, third.id]));
    assert_eq!(result["cycles"].as_array().unwrap().len(), 1);
}

#[test]
fn large_enum_accepts_all_defined_options_and_preserves_selection_order_on_reopen() {
    let temp = Temp::new();
    let path = temp.0.join("inventory.redb");
    let (attribute, part);
    {
        let store = Store::open(&path).unwrap();
        let mut options = (0..499).map(|n| format!("供应商 {n}")).collect::<Vec<_>>();
        options.push("Maker, Inc.".into());
        attribute = store
            .save_attribute(
                serde_json::from_value(json!({
                    "name": "供应商", "kind":"option", "multiple":true, "options": options
                }))
                .unwrap(),
                true,
            )
            .unwrap();
        let kind = def(&store, "电阻", vec![attribute.clone()]);
        let mut draft = item(&store, &kind, "material", "料号");
        draft.values.insert(
            attribute.id.clone(),
            options
                .iter()
                .rev()
                .map(|option| Cell {
                    value: json!(option),
                    role: String::new(),
                })
                .collect(),
        );
        part = store.save_item(draft, false).unwrap();
        for invalid in [json!("未定义"), Value::Null] {
            let mut update = part.clone();
            update.values.get_mut(&attribute.id).unwrap()[499].value = invalid;
            assert!(store.save_item(update, false).is_err());
        }
        let mut changed = attribute.clone();
        changed.options.pop();
        assert!(store.save_attribute(changed, false).is_err());
    }
    let store = Store::open(&path).unwrap();
    let snapshot = store.snapshot().unwrap();
    assert_eq!(
        snapshot.attributes[&attribute.id].options,
        attribute.options
    );
    assert_eq!(
        snapshot.items[&part.id].values[&attribute.id][0].value,
        "Maker, Inc."
    );
    assert_eq!(snapshot.items[&part.id].values, part.values);
}

#[test]
fn unsupported_legacy_versions_keep_the_original_rows_and_metadata() {
    use redb::TableHandle;
    for version in 2..=5 {
        let temp = Temp::new();
        std::fs::create_dir_all(&temp.0).unwrap();
        let path = temp.0.join("inventory.redb");
        let id = new_id();
        let record = json!({"id":id,"definition_id":"旧种类","name":"旧物料","revision":3});
        let cells = json!([{"value":0}]);
        let before;
        {
            let db = redb::Database::create(&path).unwrap();
            let tx = db.begin_write().unwrap();
            tx.open_table(TableDefinition::<&str, u64>::new("meta"))
                .unwrap()
                .insert("schema", version)
                .unwrap();
            for name in ["kinds", "attributes", "places", "files"] {
                rows(&tx, name, &[]);
            }
            for name in ["kind_attributes", "stock", "attachments"] {
                pairs(&tx, name, &[]);
            }
            rows(&tx, "records", &[(&id, record.clone())]);
            pairs(&tx, "record_values", &[((&id, "旧字段"), cells.clone())]);
            if version == 5 {
                rows(&tx, "organization_drafts", &[]);
            }
            tx.commit().unwrap();
            before = db
                .begin_read()
                .unwrap()
                .list_tables()
                .unwrap()
                .map(|t| t.name().to_owned())
                .collect::<std::collections::BTreeSet<_>>();
        }
        let error = Store::open(&path).err().expect("refuse older layout");
        assert!(
            format!("{error:#}").contains(&version.to_string()),
            "{error:#}"
        );
        let db = redb::Database::open(&path).unwrap();
        let tx = db.begin_read().unwrap();
        assert_eq!(
            schema_entries(&tx),
            BTreeMap::from([("schema".into(), version)])
        );
        assert_eq!(
            tx.list_tables()
                .unwrap()
                .map(|t| t.name().to_owned())
                .collect::<std::collections::BTreeSet<_>>(),
            before
        );
        let records = tx
            .open_table(TableDefinition::<&str, &str>::new("records"))
            .unwrap();
        assert_eq!(
            records.get(id.as_str()).unwrap().unwrap().value(),
            record.to_string()
        );
        let values = tx
            .open_table(TableDefinition::<(&str, &str), &str>::new("record_values"))
            .unwrap();
        assert_eq!(
            values
                .get((id.as_str(), "旧字段"))
                .unwrap()
                .unwrap()
                .value(),
            cells.to_string()
        );
    }
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[tokio::test]
async fn one_definition_can_hold_materials_and_reference_records() {
    let temp = Temp::new();
    let app = App::open(temp.0.clone()).unwrap();
    let kind = def(&app.store, "同种类", vec![]);
    item(&app.store, &kind, "material", "物料");
    let reference = item(&app.store, &kind, "list", "资料");
    let location = place(&app.store, "抽屉", None, None);
    let (_, result) = request(
        &app,
        "POST",
        "/api/query",
        json!({"definition_id":kind.id,"kind":"list"}),
    )
    .await;
    assert_eq!(result["total"], 1);
    assert_eq!(result["items"][0]["id"], reference.id);
    assert!(app
        .store
        .quantities(
            &reference.id,
            reference.revision,
            BTreeMap::from([(location.id, 1)])
        )
        .is_err());
}

#[tokio::test]
async fn manufacturer_bindings_retain_identity_and_filter_independently() {
    let temp = Temp::new();
    let app = App::open(temp.0.clone()).unwrap();
    let orgs = def(&app.store, "企业", vec![]);
    let a = item(&app.store, &orgs, "list", "甲");
    let b = item(&app.store, &orgs, "list", "乙");
    let manufacturer = field(&app.store, "reference", &orgs.id);
    let mut boards = def(
        &app.store,
        "开发板",
        vec![manufacturer.clone(), manufacturer.clone()],
    );
    boards.fields[0].label = "芯片厂商".into();
    boards.fields[1].label = "板厂".into();
    let mut boards = app.store.save_definition(boards, false).unwrap();
    let chip = boards.fields[0].binding_id.clone();
    let board = boards.fields[1].binding_id.clone();
    assert_ne!(chip, board);
    let mut part = item(&app.store, &boards, "material", "开发板一");
    let value = |id: &str| {
        vec![Cell {
            value: json!(id),
            role: String::new(),
        }]
    };
    part.values.insert(chip.clone(), value(&a.id));
    part.values.insert(board.clone(), value(&a.id));
    let mut part = app.store.save_item(part, false).unwrap();
    part.values.insert(board.clone(), value(&b.id));
    let part = app.store.save_item(part, false).unwrap();
    boards.fields.swap(0, 1);
    boards.fields[0].label = "制板厂商".into();
    let mut boards = app.store.save_definition(boards, false).unwrap();
    for (binding, target, expected) in [(&chip, &a.id, 1), (&board, &a.id, 0), (&board, &b.id, 1)] {
        let (code, result) = request(
            &app,
            "POST",
            "/api/query",
            json!({"filters":[{"field_id":manufacturer.id,"binding_id":binding,"equals":target}]}),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(result["total"], expected);
    }
    let (_, broad) = request(
        &app,
        "POST",
        "/api/query",
        json!({"filters":[{"field_id":manufacturer.id,"equals":b.id}]}),
    )
    .await;
    assert_eq!(broad["total"], 1);
    boards.fields.remove(0);
    assert!(app.store.save_definition(boards, false).is_err());
    drop(app);
    let state = App::open(temp.0.clone()).unwrap().store.snapshot().unwrap();
    assert_eq!(state.items[&part.id].values[&chip], value(&a.id));
    assert_eq!(state.items[&part.id].values[&board], value(&b.id));
    assert_eq!(
        state.definitions[&part.definition_id].fields[0].label,
        "制板厂商"
    );
}

#[test]
fn adding_a_second_role_leaves_existing_values_with_the_original_binding() {
    let temp = Temp::new();
    let store = Store::open(&temp.0.join("inventory.redb")).unwrap();
    let attr = field(&store, "text", "");
    let mut kind = def(&store, "种类", vec![attr]);
    let binding = kind.fields[0].binding_id.clone();
    let mut record = item(&store, &kind, "material", "物料");
    record.values.insert(
        binding.clone(),
        vec![Cell {
            value: json!("现有值"),
            role: String::new(),
        }],
    );
    let saved = store.save_item(record, false).unwrap();
    let mut other = kind.fields[0].clone();
    other.label = "第二项".into();
    other.binding_id.clear();
    kind.fields.push(other);
    let kind = store.save_definition(kind, false).unwrap();
    let current = store.snapshot().unwrap().items[&saved.id].clone();
    assert_ne!(kind.fields[1].binding_id, binding);
    assert_eq!(current, saved);
    assert!(!current.values.contains_key(&kind.fields[1].binding_id));
}

#[tokio::test]
async fn retirement_preserves_history_and_only_active_fields_participate_in_selection() {
    use crate::model::AttributeStatus;
    let temp = Temp::new();
    let app = App::open(temp.0.clone()).unwrap();
    let s = &app.store;
    let a = field(s, "number", "");
    let mut d = def(s, "开发板", vec![a.clone(), a.clone()]);
    let old = d.fields[0].binding_id.clone();
    let active = d.fields[1].binding_id.clone();
    let mut i = item(s, &d, "material", "一号");
    i.values =
        serde_json::from_value(json!({old.clone():[{"value":0}],active.clone():[{"value":5}]}))
            .unwrap();
    let i = s.save_item(i, false).unwrap();
    let mut retired = a.clone();
    retired.status = AttributeStatus::Retired;
    let mut retired = s.save_attribute(retired, false).unwrap();
    let mut extra = d.clone();
    let mut new_field = extra.fields[0].clone();
    new_field.binding_id.clear();
    extra.fields.push(new_field);
    assert!(s.save_definition(extra, false).is_err());
    d.fields[0].required = true;
    d.fields[0].retired = true;
    let mut d = s.save_definition(d, false).unwrap();
    let mut changed = i.clone();
    changed.name = "改名".into();
    let changed = s.save_item(changed, false).unwrap();
    let empty = item(s, &d, "material", "后建");
    let mut erasure = changed.clone();
    erasure.values.remove(&old);
    assert!(s.save_item(erasure, false).is_err());
    let (_, filtered) = request(
        &app,
        "POST",
        "/api/query",
        json!({"filters":[{"field_id":a.id,"equals":0}]}),
    )
    .await;
    assert_eq!(filtered["total"], 0);
    let (_, found) = request(
        &app,
        "POST",
        "/api/query",
        json!({"filters":[{"field_id":a.id,"equals":5}]}),
    )
    .await;
    assert!(found["items"][0]["values"].get(&old).is_none());
    let (_, detail) = request(&app, "GET", &format!("/api/items/{}", i.id), json!({})).await;
    assert_eq!(detail["values"][&old][0]["value"], 0);
    retired.status = AttributeStatus::Trashed;
    assert!(s.save_attribute(retired, false).is_err());
    d.fields[0].retired = false;
    assert!(s.save_definition(d.clone(), false).is_err());
    d.fields[0].required = false;
    s.save_definition(d, false).unwrap();
    let snapshot = s.snapshot().unwrap();
    assert_eq!(snapshot.items[&changed.id], changed);
    assert_eq!(snapshot.items[&empty.id], empty);
    let mut unused = field(s, "boolean", "");
    unused.status = AttributeStatus::Trashed;
    let mut unused = s.save_attribute(unused, false).unwrap();
    let id = unused.id.clone();
    unused.status = AttributeStatus::Active;
    assert_eq!(s.save_attribute(unused, false).unwrap().id, id);
}

#[tokio::test]
async fn split_draft_persists_and_commits_only_selected_records_atomically() {
    let temp = Temp::new();
    let app = App::open(temp.0.clone()).unwrap();
    let s = &app.store;
    let a = field(s, "boolean", "");
    let d = def(s, "对象", vec![a.clone(), a.clone(), a]);
    let src = &d.fields[0].binding_id;
    let left = &d.fields[1].binding_id;
    let right = &d.fields[2].binding_id;
    let mut items = Vec::new();
    for n in 0..3 {
        let mut i = item(s, &d, "material", &format!("对象 {n}"));
        i.values = serde_json::from_value(json!({src:[{"value":false},{"value":true}]})).unwrap();
        items.push(s.save_item(i, false).unwrap());
    }
    let mut rows = BTreeMap::new();
    for i in &items {
        rows.insert(
            i.id.clone(),
            json!({"revision":i.revision,"targets":[[left,right],[right]]}),
        );
    }
    let (status, draft) = request(
        &app,
        "POST",
        "/api/organize/save",
        json!({"definition_id":d.id,"definition_revision":d.revision,"source":src,"rows":rows}),
    )
    .await;
    assert_eq!(status, 200, "{draft}");
    let id = draft["id"].as_str().unwrap();
    let path = "/api/organize/apply";
    let first = json!({"id":id,"revision":1,"items":[items[0].id]});
    assert_eq!(request(&app, "POST", path, first.clone()).await.0, 200);
    assert_eq!(request(&app, "POST", path, first).await.0, 409);
    drop(app);
    let app = App::open(temp.0.clone()).unwrap();
    let s = &app.store;
    let snapshot = s.snapshot().unwrap();
    assert_eq!(snapshot.drafts[id].rows.len(), 2);
    let result = &snapshot.items[&items[0].id];
    assert!(!result.values.contains_key(src));
    assert_eq!(result.values[left][0].value, json!(false));
    assert_eq!(result.values[right], items[0].values[src]);
    assert_eq!(snapshot.items[&items[1].id], items[1]);
    let mut concurrent = items[2].clone();
    concurrent.notes = "另一窗口修改".into();
    let concurrent = s.save_item(concurrent, false).unwrap();
    let batch = json!({"id":id,"revision":2,"items":[items[1].id,items[2].id]});
    let (status, error) = request(&app, "POST", path, batch.clone()).await;
    assert_eq!(status, 409, "{error}");
    assert!(error["error"].as_str().unwrap().contains(&concurrent.name));
    let after = s.snapshot().unwrap();
    assert_eq!(after.items[&items[1].id], items[1]);
    assert_eq!(after.items[&concurrent.id], concurrent);
    assert_eq!(after.drafts[id], snapshot.drafts[id]);
    let mut revised = after.drafts[id].clone();
    revised.rows.get_mut(&concurrent.id).unwrap().revision = concurrent.revision;
    let saved = s.save_draft(revised).unwrap();
    let mut batch = batch;
    batch["revision"] = json!(saved.revision);
    assert_eq!(request(&app, "POST", path, batch).await.0, 200);
    assert!(s.snapshot().unwrap().drafts.is_empty());
}

#[test]
fn migration_rejects_overwriting_a_different_single_value() {
    use crate::organize::{Batch, Draft};
    let temp = Temp::new();
    let s = Store::open(&temp.0.join("inventory.redb")).unwrap();
    let a = field(&s, "number", "");
    let mut b = a.clone();
    b.multiple = false;
    let b = s.save_attribute(b, false).unwrap();
    let d = def(&s, "种类", vec![b.clone(), b]);
    let source = &d.fields[0].binding_id;
    let target = &d.fields[1].binding_id;
    let mut i = item(&s, &d, "material", "记录");
    i.values = serde_json::from_value(json!({source:[{"value":0}],target:[{"value":1}]})).unwrap();
    let i = s.save_item(i, false).unwrap();
    let draft:Draft=serde_json::from_value(json!({"definition_id":d.id,"definition_revision":d.revision,"source":source,"rows":{i.id.clone():{"revision":i.revision,"targets":[[target]]}}})).unwrap();
    let draft = s.save_draft(draft).unwrap();
    let batch = Batch {
        id: draft.id.clone(),
        revision: draft.revision,
        items: [i.id.clone()].into_iter().collect(),
    };
    assert!(format!("{:#}", s.apply_batch(batch).unwrap_err()).contains("目标单值冲突"));
    assert_eq!(s.snapshot().unwrap().items[&i.id], i);
}

async fn success(app: &App, method: &str, path: &str, body: Value) -> Value {
    let (status, result) = request(app, method, path, body).await;
    assert_eq!(status, 200, "{method} {path}: {result}");
    result
}

fn own_number(name: &str, unit: &str, value: i64) -> Value {
    json!({"id":new_id(),"name":name,
        "attribute":{"name":name,"kind":"number","unit":unit},
        "values":[{"value":value}]})
}

#[tokio::test]
async fn classify_unassigned_records_preserves_public_fields_unset_values_and_stock() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let at = place(&app.store, "样品盒", None, None);
    let alias = success(
        &app,
        "POST",
        "/api/attributes",
        json!({"name":"别名","kind":"text"}),
    )
    .await;
    let alias_id = alias["id"].as_str().unwrap();
    success(
        &app,
        "PUT",
        "/api/public-fields",
        json!({"fields":{alias_id:true},"expected":{}}),
    )
    .await;
    let doc = success(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"list","name":"手册索引"}),
    )
    .await;
    let a = success(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"material","name":"A",
        "references":[doc["id"]],"public_values":{alias_id:[{"value":"样品甲"}]},
        "quantities":{at.id.clone():0},
        "own_fields":[own_number("容量","nF",100),own_number("耐压","V",0)]}),
    )
    .await;
    let b = success(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"material","name":"B",
        "own_fields":[own_number("容量","µF",1)]}),
    )
    .await;
    let unassigned = success(
        &app,
        "POST",
        "/api/query",
        json!({"definition_id":"","kind":"material"}),
    )
    .await;
    assert_eq!(unassigned["total"], 2);

    let mut classify = json!({"name":"电容","request_id":new_id(),"items":[
        {"id":a["id"],"revision":a["revision"]},{"id":b["id"],"revision":b["revision"]}]});
    let preview = success(&app, "POST", "/api/classify/preview", classify.clone()).await;
    let fields = preview["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 2);
    let cap = fields.iter().find(|f| f["name"] == "容量").unwrap();
    let voltage = fields.iter().find(|f| f["name"] == "耐压").unwrap();
    assert_eq!(cap["default"], true);
    assert_eq!(voltage["default"], false);
    classify["selected"] = json!([cap["key"], voltage["key"]]);
    let result = success(&app, "POST", "/api/classify", classify.clone()).await;
    let cat = result["definition_id"].as_str().unwrap();
    let retry = success(&app, "POST", "/api/classify", classify).await;
    assert_eq!(retry["definition_id"], cat);

    drop(app);
    let app = App::open(t.0.clone()).unwrap();
    let s = app.store.snapshot().unwrap();
    let classified = &s.items[a["id"].as_str().unwrap()];
    let other = &s.items[b["id"].as_str().unwrap()];
    assert_eq!(classified.definition_id, cat);
    assert_eq!(
        classified.references.as_slice(),
        &[doc["id"].as_str().unwrap()]
    );
    assert_eq!(classified.public_values[alias_id][0].value, "样品甲");
    assert_eq!(classified.quantities[&at.id], 0);
    assert!(classified.own_fields.is_empty() && other.own_fields.is_empty());
    let volts = s.definitions[cat]
        .fields
        .iter()
        .find(|binding| binding.display_name(&s.attributes[&binding.attribute_id]) == "耐压")
        .unwrap();
    assert_eq!(classified.values[&volts.binding_id][0].value, 0);
    assert!(!other.values.contains_key(&volts.binding_id));
    let dim = s.definitions[cat]
        .fields
        .iter()
        .find(|binding| binding.display_name(&s.attributes[&binding.attribute_id]) == "容量")
        .unwrap();
    let first = classified.values[&dim.binding_id][0]
        .value
        .as_f64()
        .unwrap();
    let second = other.values[&dim.binding_id][0].value.as_f64().unwrap();
    assert!((second / first - 10.0).abs() < 1e-9, "{first}, {second}");
    let query = json!({"filters":[{"field_id":alias_id,"equals":"样品甲"}]});
    let rest = success(&app, "POST", "/api/query", query.clone()).await;
    assert_eq!(rest["total"], 1);
    let mcp=success(&app,"POST","/mcp",json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"search_items","arguments":query}})).await;
    let output: Value =
        serde_json::from_str(mcp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(output, rest);
    let c = success(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"material","name":"C","definition_id":cat}),
    )
    .await;
    assert_eq!(c["values"], json!({}));
}

#[tokio::test]
async fn old_item_edits_preserve_new_fields_and_can_still_clear_them_explicitly() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let info = success(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"list","name":"资料"}),
    )
    .await;
    let flag = success(
        &app,
        "POST",
        "/api/attributes",
        json!({"name":"已核对","kind":"boolean"}),
    )
    .await;
    let fid = flag["id"].as_str().unwrap();
    success(
        &app,
        "PUT",
        "/api/public-fields",
        json!({"expected":{},"fields":{fid:false}}),
    )
    .await;
    let own = own_number("转速", "rpm", 0);
    let mut i = success(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"material","name":"待归类",
        "references":[info["id"]],"public_values":{fid:[{"value":false}]},"own_fields":[own]}),
    )
    .await;
    let existing = i.clone();
    for key in ["references", "public_values", "own_fields"] {
        i.as_object_mut().unwrap().remove(key);
    }
    i["notes"] = json!("旧页面的修改");
    i = success(&app, "PUT", "/api/items", i).await;
    for key in ["references", "public_values", "own_fields"] {
        assert_eq!(existing[key], i[key]);
    }
    i["references"] = json!([]);
    i["public_values"] = json!({});
    i["own_fields"] = json!([]);
    let saved = success(&app, "PUT", "/api/items", i).await;
    assert_eq!(saved["references"], json!([]));
    assert_eq!(saved["public_values"], json!({}));
    assert_eq!(saved["own_fields"], json!([]));
}

#[tokio::test]
async fn scoped_filters_distinguish_public_category_and_own_roles_for_same_attribute() {
    let t = Temp::new();
    let app = App::open(t.0.clone()).unwrap();
    let maker = field(&app.store, "text", "");
    let d = def(&app.store, "原种类", vec![maker.clone()]);
    let binding = &d.fields[0].binding_id;
    assert_eq!(binding, &maker.id);
    success(
        &app,
        "PUT",
        "/api/public-fields",
        json!({"expected":{},"fields":{maker.id.clone():true}}),
    )
    .await;
    let own_id = new_id();
    let material=success(&app,"POST","/api/items",json!({"kind":"material","name":"板卡","definition_id":d.id,
        "own_fields":[{"id":own_id,"name":"芯片厂商","attribute":maker,"values":[{"value":"甲厂"}]}],
        "public_values":{maker.id.clone():[{"value":"乙厂"}]},
        "values":{binding:[{"value":"丙厂"}]}})).await;
    for (extra, value, expected) in [
        (json!({"binding_id":binding}), "乙厂", 0),
        (json!({"binding_id":binding}), "丙厂", 1),
        (json!({"scope":"public"}), "乙厂", 1),
        (json!({"scope":"own","binding_id":own_id}), "甲厂", 1),
        (json!({}), "甲厂", 1),
    ] {
        let mut filter = extra;
        filter["equals"] = json!(value);
        filter["field_id"] = json!(maker.id);
        let result = success(&app, "POST", "/api/query", json!({"filters":[filter]})).await;
        assert_eq!(result["total"], expected, "{filter}");
        if expected > 0 {
            assert_eq!(result["items"][0]["id"], material["id"]);
        }
    }
}

use super::{success, App, Temp};
use crate::{mcp_catalog::call, store::is_conflict};
use serde_json::{json, Value};
use uuid::Uuid;

fn create(app: &App, name: &str, mut fields: Value) -> Value {
    fields["request_id"] = json!(Uuid::new_v4().to_string());
    call(&app.store, name, fields).unwrap()
}

#[tokio::test]
async fn editing_a_role_preserves_bindings_and_rejects_dependency_loss() {
    let temp = Temp::new();
    let app = App::open(temp.0.clone()).unwrap();
    let property = create(
        &app,
        "create_attribute",
        json!({"name":"厂商","kind":"text"}),
    );
    let board = create(
        &app,
        "create_definition",
        json!({
            "name":"开发板","fields":[
                {"attribute_id":property["id"],"label":"芯片厂商","required":true},
                {"attribute_id":property["id"],"label":"板厂","visible":false}
            ]
        }),
    );
    let bindings = &board["fields"];
    let chip = bindings[0]["binding_id"].as_str().unwrap();
    let maker = bindings[1]["binding_id"].as_str().unwrap();
    assert_ne!(chip, maker);
    let part = success(
        &app,
        "POST",
        "/api/items",
        json!({
            "name":"参考板","kind":"material","definition_id":board["id"],
            "values":{(chip):[{"value":"甲"}],(maker):[{"value":"乙"}]}
        }),
    )
    .await;
    let change = json!({
        "id":board["id"],"revision":board["revision"],
        "fields":[{"binding_id":maker,"label":"制板厂商"},{"binding_id":chip}]
    });
    let saved = call(&app.store, "update_definition", change.clone()).unwrap();
    assert_eq!(saved["fields"][0]["visible"], false);
    assert_eq!(saved["fields"][1]["required"], true);
    assert!(is_conflict(
        &call(&app.store, "update_definition", change).unwrap_err()
    ));
    let remove_used =
        json!({"id":board["id"],"revision":saved["revision"],"fields":[{"binding_id":chip}]});
    assert!(call(&app.store, "update_definition", remove_used).is_err());
    let trash = json!({"id":property["id"],"revision":property["revision"],"status":"trashed"});
    assert!(call(&app.store, "update_attribute", trash).is_err());
    let state = success(&app, "GET", "/api/state", json!({})).await;
    let id = board["id"].as_str().unwrap();
    let item = part["id"].as_str().unwrap();
    assert_eq!(state["definitions"][id]["fields"], saved["fields"]);
    assert_eq!(state["items"][item]["values"][maker][0]["value"], "乙");
}

#[test]
fn moving_a_position_and_changing_public_fields_only_touch_selected_settings() {
    let temp = Temp::new();
    let app = App::open(temp.0.clone()).unwrap();
    let mut create_root = json!({"name":"柜","request_id":Uuid::new_v4().to_string()});
    let root = call(&app.store, "create_place", create_root.clone()).unwrap();
    assert_eq!(
        call(&app.store, "create_place", create_root.clone()).unwrap(),
        root
    );
    create_root["name"] = json!("另一个柜");
    assert!(call(&app.store, "create_place", create_root).is_err());
    let shelf = create(
        &app,
        "create_place",
        json!({"name":"架","parent_id":root["id"]}),
    );
    let cycle = json!({"id":root["id"],"revision":1,"parent_id":shelf["id"]});
    assert!(call(&app.store, "update_place", cycle).is_err());
    let renamed = call(
        &app.store,
        "update_place",
        json!({"id":shelf["id"],"revision":1,"name":"二层"}),
    )
    .unwrap();
    assert_eq!(renamed["parent_id"], root["id"]);
    let moved = call(
        &app.store,
        "update_place",
        json!({"id":shelf["id"],"revision":2,"parent_id":null}),
    )
    .unwrap();
    assert_eq!(moved["parent_id"], Value::Null);
    assert_eq!(moved["name"], "二层");

    let first = create(
        &app,
        "create_attribute",
        json!({"name":"状态","kind":"boolean"}),
    );
    let second = create(
        &app,
        "create_attribute",
        json!({"name":"阈值","kind":"number","unit":"V"}),
    );
    let a = first["id"].as_str().unwrap();
    let b = second["id"].as_str().unwrap();
    let public = call(
        &app.store,
        "set_public_fields",
        json!({"expected":{},"changes":{(a):true,(b):false}}),
    )
    .unwrap();
    let clear_a = json!({"expected":public["fields"],"changes":{(a):null}});
    let kept = call(&app.store, "set_public_fields", clear_a.clone()).unwrap();
    assert_eq!(kept["fields"], json!({(b):false}));
    assert!(is_conflict(
        &call(&app.store, "set_public_fields", clear_a).unwrap_err()
    ));
    let retired = call(
        &app.store,
        "update_attribute",
        json!({"id":first["id"],"revision":1,"status":"trashed"}),
    )
    .unwrap();
    let restored = call(
        &app.store,
        "update_attribute",
        json!({"id":first["id"],"revision":retired["revision"],"status":"active"}),
    )
    .unwrap();
    assert_eq!(restored["id"], first["id"]);
    assert_eq!(restored["name"], "状态");
    assert_eq!(restored["kind"], "boolean");
}

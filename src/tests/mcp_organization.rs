use super::{def, field, item, place, request, App, Temp};
use anyhow::Result;
use serde_json::{json, Value};
use uuid::Uuid;

async fn tool(app: &App, name: &str, arguments: Value) -> Value {
    let (status, rpc) = request(app, "POST", "/mcp", json!({
        "jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}
    })).await;
    assert_eq!(status, 200, "{rpc}");
    assert!(rpc.get("error").is_none(), "{rpc}");
    assert_ne!(rpc["result"]["isError"], true, "{rpc}");
    serde_json::from_str(rpc["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn removal_preserves_independent_roles_zero_stock_and_rejects_stale_membership() -> Result<()>
{
    let temp = Temp::new();
    let app = App::open(temp.0.clone())?;
    let store = &app.store;
    let vendors = def(store, "厂商", vec![]);
    let vendor = item(store, &vendors, "list", "厂家");
    let source = field(store, "reference", &vendors.id);
    let mut kind = def(store, "待迁空", vec![source.clone(), source]);
    kind.fields[0].label = "板厂".into();
    kind.fields[1].label = "芯片厂商".into();
    let kind = store.save_definition(kind, false)?;
    let bin = place(store, "零件盒", None, None);
    let b1 = &kind.fields[0].binding_id;
    let b2 = &kind.fields[1].binding_id;
    let board=store.save_item(serde_json::from_value(json!({
        "kind":"material","name":"开发板","definition_id":kind.id,
        "references":[vendor.id],"quantities":{&bin.id:0},
        "own_fields":[{"id":b1,"name":"早期自有说明","attribute":{"name":"早期自有说明","kind":"text"},"values":[{"value":"保留"}]}],
        "values":{ b1:[{"value":vendor.id,"role":"加工"}], b2:[{"value":vendor.id,"role":"设计"}]}
    }))?,true)?;
    let upload = crate::files::upload(
        store,
        &app.data,
        crate::files::Upload {
            owner_id: board.id.clone(),
            folder: "开发板".into(),
            title: "手册".into(),
            filename: "original.txt".into(),
            purpose: "说明".into(),
        },
        b"manual",
    )?;
    let first = tool(&app, "preview_definition_removal", json!({"id":kind.id})).await;
    assert_eq!(first["value_field_count"], 2);
    let (status, _) = request(
        &app,
        "POST",
        "/api/definitions/remove",
        json!({"id":kind.id,"revision":kind.revision,"mode":"if_empty"}),
    )
    .await;
    assert_ne!(status, 200);
    let list = item(store, &kind, "list", "资料");
    let make_request = |members: &Value| json!({"id":kind.id,"revision":kind.revision,"mode":"move_to_unclassified","item_revisions":members});
    let (status, _) = request(
        &app,
        "POST",
        "/api/definitions/remove",
        make_request(&first["item_revisions"]),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(store.snapshot()?.items[&board.id], board);
    let (status, plan) = request(
        &app,
        "POST",
        "/api/definitions/removal-preview",
        json!({"id":kind.id}),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(plan["material_count"], 1);
    assert_eq!(plan["list_count"], 1);
    let removed = tool(
        &app,
        "remove_definition",
        make_request(&plan["item_revisions"]),
    )
    .await;
    assert_eq!(removed["moved"].as_array().unwrap().len(), 2);
    let s = store.snapshot()?;
    let moved = &s.items[&board.id];
    assert_eq!(s.items[&list.id].definition_id, "");
    assert_eq!(moved.definition_id, "");
    assert!(moved.values.is_empty() && !s.definitions.contains_key(&kind.id));
    assert_eq!(moved.revision, board.revision + 1);
    assert_eq!(moved.own_fields.len(), 3);
    assert_eq!(moved.own_fields[0], board.own_fields[0]);
    assert_ne!(moved.own_fields[1].id, *b1);
    assert_eq!(moved.own_fields[1].name, "板厂");
    assert_eq!(moved.own_fields[1].values, board.values[b1]);
    assert_eq!(moved.own_fields[2].id, *b2);
    assert_eq!(moved.own_fields[2].name, "芯片厂商");
    assert_eq!(moved.own_fields[2].values, board.values[b2]);
    assert_eq!(moved.quantities.get(&bin.id), Some(&0));
    assert_eq!(moved.references, board.references);
    assert!(s
        .attachments
        .contains_key(&format!("{}/{}", board.id, upload.id)));
    Ok(())
}

#[tokio::test]
async fn classify_and_organize_tools_resume_drafts_and_explain_removal_blockers() -> Result<()> {
    let temp = Temp::new();
    let app = App::open(temp.0.clone())?;
    let store = &app.store;
    let record=store.save_item(serde_json::from_value(json!({
        "kind":"material","name":"模块","own_fields":[{"name":"输入","attribute":{"name":"输入","kind":"number"},"values":[{"value":0}]}]
    }))?,true)?;
    let create = json!({"name":"模块种类","items":[{"id":record.id,"revision":record.revision}],"request_id":Uuid::new_v4().to_string()});
    let plan = tool(&app, "preview_classification", create.clone()).await;
    assert_eq!(plan["fields"][0]["name"], "输入");
    let applied = tool(&app, "classify_items", create.clone()).await;
    assert_eq!(tool(&app, "classify_items", create).await, applied);
    let snapshot = store.snapshot()?;
    let mut kind = snapshot.definitions[applied["definition_id"].as_str().unwrap()].clone();
    let source = kind.fields[0].binding_id.clone();
    let mut target = kind.fields[0].clone();
    target.label = "输入电压".into();
    target.binding_id = Uuid::new_v4().to_string();
    let target_id = target.binding_id.clone();
    kind.fields.push(target);
    let kind = store.save_definition(kind, false)?;
    let guard = field(store, "reference", &kind.id);
    let new_draft = json!({"definition_id":kind.id,"definition_revision":kind.revision,
        "source":source,"request_id":Uuid::new_v4().to_string(),
        "rows":{&record.id:{"revision":snapshot.items[&record.id].revision,"targets":[[target_id]]}}});
    let draft = tool(&app, "save_organize_draft", new_draft.clone()).await;
    assert_eq!(draft, tool(&app, "save_organize_draft", new_draft).await);
    let id = json!({"id":draft["id"]});
    assert_eq!(tool(&app, "get_organize_draft", id).await, draft);
    let listed = tool(
        &app,
        "list_organize_drafts",
        json!({"definition_id":kind.id}),
    )
    .await;
    assert_eq!(listed["drafts"][0]["id"], draft["id"]);
    let block = tool(&app, "preview_definition_removal", json!({"id":kind.id})).await;
    let blockers = block["blockers"].as_array().unwrap();
    assert!(blockers
        .iter()
        .any(|b| b["kind"] == "attribute" && b["id"] == guard.id));
    assert!(blockers
        .iter()
        .any(|b| b["kind"] == "draft" && b["id"] == draft["id"]));
    let (status,_) = request(&app,"POST","/api/definitions/remove",
        json!({"id":kind.id,"revision":kind.revision,"mode":"move_to_unclassified","item_revisions":block["item_revisions"]})).await;
    assert_ne!(status, 200);
    let result = tool(
        &app,
        "apply_organize_batch",
        json!({"id":draft["id"],"revision":draft["revision"],"items":[record.id]}),
    )
    .await;
    assert_eq!(result["applied"], 1);
    let state = store.snapshot()?;
    assert_eq!(
        result["item_revisions"][&record.id],
        state.items[&record.id].revision
    );
    assert!(result["draft_revision"].is_null());
    assert_eq!(state.items[&record.id].values[&target_id][0].value, 0);
    assert!(state.drafts.is_empty());
    let discardable = tool(&app,"save_organize_draft",json!({"definition_id":kind.id,"definition_revision":kind.revision,
        "source":target_id,"request_id":Uuid::new_v4().to_string(),"rows":{&record.id:{"revision":state.items[&record.id].revision,"targets":[[]]}}})).await;
    let result = tool(
        &app,
        "discard_organize_draft",
        json!({"id":discardable["id"],"revision":discardable["revision"]}),
    )
    .await;
    assert_eq!(result["discarded"], true);
    assert!(store.snapshot()?.drafts.is_empty());
    Ok(())
}

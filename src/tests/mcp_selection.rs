use super::*;

async fn tool(app: &App, name: &str, args: Value) -> Value {
    let rpc = success(app, "POST", "/mcp", json!({
        "jsonrpc":"2.0","id":"selection","method":"tools/call","params":{"name":name,"arguments":args}
    })).await;
    assert_ne!(rpc["result"]["isError"], true, "{rpc}");
    serde_json::from_str(rpc["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[tokio::test]
async fn discovered_field_role_and_unit_drive_range_selection() {
    let temp = Temp::new();
    let app = App::open(temp.0.clone()).unwrap();
    let attr = success(
        &app,
        "POST",
        "/api/attributes",
        json!({"name":"电压","kind":"range","unit":"V","multiple":true}),
    )
    .await;
    let attr_id = attr["id"].as_str().unwrap();
    let kind = success(
        &app,
        "POST",
        "/api/definitions",
        json!({"name":"模块","fields":[
        {"attribute_id":attr_id,"label":"输入电压"},{"attribute_id":attr_id,"label":"输出电压"}]}),
    )
    .await;
    let id = kind["id"].as_str().unwrap();
    let defs = tool(&app, "list_definitions", json!({})).await;
    let input = &defs[id]["fields"][0];
    assert_eq!(input["display_name"], "输入电压");
    assert_eq!(input["unit"], "V");
    assert_eq!(input["kind"], "range");
    assert_eq!(input["field_id"], attr_id);
    let filter = json!({"field_id":input["field_id"],"binding_id":input["binding_id"]});
    let binding = input["binding_id"].as_str().unwrap();
    let output = defs[id]["fields"][1]["binding_id"].as_str().unwrap();
    for (name, values) in [
        ("合适", json!([{ "value":{"min":3,"max":5} }])),
        (
            "分段",
            json!([{ "value":{"min":2,"max":3} },{ "value":{"min":5,"max":6} }]),
        ),
        ("未知上限", json!([{ "value":{"min":3} }])),
        ("未知下限", json!([{ "value":{"max":5} }])),
        ("未填", json!([])),
    ] {
        success(
            &app,
            "POST",
            "/api/items",
            json!({"name":name,"definition_id":id,"kind":"material",
            "values":{binding:values,output:[{"value":{"min":0,"max":99}}]}}),
        )
        .await;
    }
    for (range, expected) in [
        (json!({"min":3,"max":5}), vec!["合适"]),
        (json!({"min":4}), vec!["合适"]),
        (json!({"max":4}), vec!["合适"]),
        (json!({"min":6}), vec!["分段"]),
        (json!({"max":2}), vec!["分段"]),
        (json!({"min":7}), vec![]),
    ] {
        let mut condition = filter.clone();
        condition["covers"] = range;
        let args = json!({"definition_id":id,"filters":[condition]});
        let response = tool(&app, "search_items", args.clone()).await;
        assert_eq!(response, success(&app, "POST", "/api/query", args).await);
        let names: Vec<_> = response["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, expected, "{condition}");
    }
    for invalid in [
        json!({"covers":{}}),
        json!({"covers":{"min":6,"max":4}}),
        json!({"has_value":false,"min":0}),
        json!({"min":0,"equals":false}),
        json!({"covers":{"min":3},"equals":3}),
        json!({"equals":{"min":"3"}}),
    ] {
        let mut condition = invalid;
        condition["field_id"] = json!(attr_id);
        let (status, _) = request(&app, "POST", "/api/query", json!({"filters":[condition]})).await;
        assert_eq!(status, 400, "{condition}");
    }
}

#[tokio::test]
async fn empty_filters_require_an_applicable_field_and_respect_false_and_zero() {
    let temp = Temp::new();
    let app = App::open(temp.0.clone()).unwrap();
    let flag = field(&app.store, "boolean", "");
    let cap = field(&app.store, "number", "");
    let kind = def(&app.store, "电容", vec![cap.clone(), cap.clone()]);
    let first = &kind.fields[0].binding_id;
    let second = &kind.fields[1].binding_id;
    success(
        &app,
        "PUT",
        "/api/public-fields",
        json!({"expected":{},"fields":{flag.id.clone():false}}),
    )
    .await;
    let a = success(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"material","name":"零值","definition_id":kind.id,
        "values":{first:[{"value":0}]},"public_values":{flag.id.clone():[{"value":false}]}}),
    )
    .await;
    success(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"material","name":"未填","definition_id":kind.id}),
    )
    .await;
    success(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"material","name":"另一类"}),
    )
    .await;
    success(
        &app,
        "POST",
        "/api/items",
        json!({"kind":"list","name":"资料"}),
    )
    .await;
    for (condition, expected) in [
        (json!({"field_id":cap.id, "has_value":false}), 1),
        (
            json!({"field_id":cap.id, "binding_id":second, "has_value":false}),
            2,
        ),
        (json!({"field_id":cap.id, "equals":0.0}), 1),
        (
            json!({"field_id":flag.id, "scope":"public", "has_value":false}),
            2,
        ),
        (json!({"field_id":flag.id, "has_value":true}), 1),
        (json!({"field_id":flag.id, "equals":false}), 1),
    ] {
        let result = tool(&app, "search_items", json!({"filters":[condition]})).await;
        assert_eq!(result["total"], expected, "{condition}");
    }
    let mut part = serde_json::from_value::<Item>(a).unwrap();
    part.values.get_mut(first).unwrap()[0].value = json!(9_007_199_254_740_993_i64);
    app.store.save_item(part, false).unwrap();
    for criterion in [
        json!({"equals":9_007_199_254_740_992.0_f64}),
        json!({"max":9_007_199_254_740_992_i64}),
    ] {
        let mut condition = criterion;
        condition["field_id"] = json!(cap.id);
        assert_eq!(
            tool(&app, "search_items", json!({"filters":[condition]})).await["total"],
            0
        );
    }
}

#[tokio::test]
async fn get_item_resolves_files_linked_by_fields_separately_from_attachments() {
    let temp = Temp::new();
    let app = App::open(temp.0.clone()).unwrap();
    let docs = def(&app.store, "说明书", vec![]);
    let doc = item(&app.store, &docs, "list", "文档");
    let file = crate::files::upload(
        &app.store,
        &temp.0,
        crate::files::Upload {
            owner_id: doc.id.clone(),
            title: "操作手册".into(),
            folder: "说明书".into(),
            filename: "f.pdf".into(),
            purpose: "手册".into(),
        },
        b"test document",
    )
    .unwrap();
    let local_id = new_id();
    let part=success(&app,"POST","/api/items",json!({"name":"元件","kind":"material",
        "references":[doc.id],
        "own_fields":[{"id":local_id,"name":"尺寸图","attribute":{"name":"图纸","kind":"file"},"values":[{"value":file.id}]}]})).await;
    let detail = tool(&app, "get_item", json!({"id":part["id"]})).await;
    assert_eq!(detail["attachments"], json!([]));
    let metadata = &detail["referenced_files"][&file.id];
    assert_eq!(metadata["original_name"], "f.pdf");
    assert_eq!(
        metadata["content_path"],
        format!("/api/files/{}/content", file.id)
    );
    let linked = tool(&app, "get_item", json!({"id":detail["references"][0]})).await;
    assert_eq!(&linked["attachments"][0]["file"], metadata);
    let hit = tool(&app, "search_items", json!({"text":detail["code"]})).await;
    assert_eq!(hit["items"][0]["id"], part["id"]);
}

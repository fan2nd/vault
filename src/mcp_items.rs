use crate::{
    mcp_tools::operation,
    model::{revision, Attachment, Attribute, Cell, Item, OwnField, RecordKind, Snapshot},
    query::file_json,
    store::Store,
};
use anyhow::{bail, ensure, Context, Result};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn item_schema(create: bool) -> Value {
    let string = json!({"type":"string"});
    let id_list = json!({"type":"array","items":string,"uniqueItems":true});
    let values = json!({"type":"array","items":{
        "type":"object","properties":{"value":{"anyOf":[{"type":"string"},{"type":"number"},{"type":"boolean"},
            {"type":"object","properties":{"min":{"type":"number"},"max":{"type":"number"}},"minProperties":1,"additionalProperties":false}]},
            "role":{"type":"string","description":"对象引用值的关联说明"}},
        "required":["value"],"additionalProperties":false}});
    let inline_attribute = json!({"type":"object","properties":crate::mcp_catalog::attribute_properties(),
        "required":["kind"],"additionalProperties":false});
    let own_field = json!({"type":"object","properties":{
        "id":{"type":"string","description":"编辑现有本条字段时使用其 id。新增时省略。"},
        "name":{"type":"string","description":"本条字段的名称或角色。"},
        "attribute_id":{"type":"string","description":"选用现有属性库定义。"},
        "attribute":inline_attribute,
        "values":values
    },"anyOf":[{"required":["id"]},{"required":["name","attribute"]},{"required":["attribute_id"]}],
      "not":{"required":["attribute","attribute_id"]},"additionalProperties":false});
    let cells_by_id = json!({"type":"object","additionalProperties":values});
    let mut properties = json!({
        "name":string, "model":string, "unit":string, "notes":string,
        "container":{"type":"boolean","description":"作为收纳盒型号，数量按登记实例计算。"},
        "values":cells_by_id,
        "public_values":cells_by_id,
        "own_fields":{"type":"array","items":own_field,"description":"按本条字段 id 更新指定项，省略 id 新增。已有字段可以只传 id 与新值。"},
        "references":{"type":"array","items":string,"uniqueItems":true,"description":"通用资料引用的完整有序 ID 列表，传 [] 清空。"},
        "quantities":{"type":"object","additionalProperties":{"type":"integer","minimum":0,"maximum":1000000000},
            "description":"位置 ID 到绝对数量的映射，仅写列出的位置。"}
    });
    properties["values"]["description"] =
        json!("按种类字段绑定 binding_id 提供值。只更新传入的字段，用 [] 清空该字段。");
    properties["public_values"]["description"] =
        json!("按公共字段的属性 ID 提供值，用 [] 清空该字段。");
    let required = if create {
        properties["request_id"] = json!({"type":"string","format":"uuid","description":"本次新建请求的 UUID。重试时复用同一请求号和内容。"});
        properties["kind"] = json!({"type":"string","enum":["material","list"]});
        properties["definition_id"] =
            json!({"type":"string","description":"种类 ID，省略或传空字符串表示未分类。"});
        json!(["request_id", "kind", "name"])
    } else {
        properties["id"] = string.clone();
        properties["revision"] = json!({"type":"integer","minimum":1});
        properties["remove_own_fields"] = id_list;
        properties["remove_own_fields"]["description"] =
            json!("要移除的本条字段 ID。该字段及值会一并移除。");
        properties["quantities"]["additionalProperties"]["type"] = json!(["integer", "null"]);
        properties["quantities"]["description"] =
            json!("只改指定位置。0 保留零数量位置，null 移除该位置的数量登记。");
        json!(["id", "revision"])
    };
    let mut result = json!({"type":"object","properties":properties,"required":required,"additionalProperties":false});
    if !create {
        result["minProperties"] = json!(3);
    }
    result
}

pub(crate) fn tools() -> Vec<Value> {
    let id = json!({"type":"string"});
    vec![
        operation("create_item", "新建物料或基础资料", "由名称和所属库新建记录，可同时填写种类、字段和库存。响应包含 UUID 和修订号。", item_schema(true), false, false, true),
        operation("update_item", "编辑物料或基础资料", "使用 get_item 返回的 id 和 revision，只改传入的字段。按角色绑定编辑属性。归类请使用归类工具。", item_schema(false), false, true, false),
        operation("set_place_quantity","设置单位置数量","按物料修订号将指定位置设置为绝对数量。0 保留位置，此操作只修改这一处。",json!({
            "type":"object","properties":{"item_id":id,"place_id":id,"revision":{"type":"integer","minimum":1},"quantity":{"type":"integer","minimum":0,"maximum":1000000000}},
            "required":["item_id","place_id","revision","quantity"],"additionalProperties":false}),false,true,false),
        operation("list_files","查找已登记文件","按文件标题、原名、相对路径或 ID 搜索，返回分页文件元数据和读取路径。",json!({
            "type":"object","properties":{"text":{"type":"string"},"page":{"type":"integer","minimum":0,"default":0},"size":{"type":"integer","minimum":1,"maximum":200,"default":50}},
            "additionalProperties":false}),true,false,true),
        operation("attach_file","关联已有文件","将已登记的文件关联给物料或资料，或修改该关联的用途。首次关联 revision 为 0；修改请使用 get_item 返回的附件关联 revision。",json!({
            "type":"object","properties":{"owner_id":id,"file_id":id,"purpose":{"type":"string"},"revision":{"type":"integer","minimum":0}},
            "required":["owner_id","file_id","revision"],"additionalProperties":false,
            "if":{"properties":{"revision":{"type":"integer","minimum":1}}},"then":{"required":["purpose"]}}),false,true,false),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnChange {
    id: Option<String>,
    name: Option<String>,
    attribute_id: Option<String>,
    attribute: Option<Value>,
    values: Option<Vec<Cell>>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ItemChanges {
    name: Option<String>,
    model: Option<String>,
    unit: Option<String>,
    notes: Option<String>,
    container: Option<bool>,
    values: BTreeMap<String, Vec<Cell>>,
    public_values: BTreeMap<String, Vec<Cell>>,
    own_fields: Vec<OwnChange>,
    remove_own_fields: Vec<String>,
    references: Option<Vec<String>>,
    quantities: BTreeMap<String, Option<u64>>,
}

impl OwnChange {
    fn apply(self, s: &Snapshot, fields: &mut Vec<OwnField>) -> Result<()> {
        ensure!(
            self.attribute_id.is_none() || self.attribute.is_none(),
            "本条字段只能选用一种属性来源"
        );
        let source = match (self.attribute_id, self.attribute) {
            (Some(id), None) => Some(s.attributes.get(&id).context("本条属性来源不存在")?.clone()),
            (None, Some(mut attribute)) => {
                let obj = attribute.as_object_mut().context("本条属性定义应为对象")?;
                ensure!(
                    !obj.contains_key("id") && !obj.contains_key("revision"),
                    "引用属性库定义请传 attribute_id"
                );
                obj.entry("name").or_insert_with(|| json!(""));
                Some(serde_json::from_value::<Attribute>(attribute)?)
            }
            _ => None,
        };
        if let Some(id) = self.id {
            let field = fields
                .iter_mut()
                .find(|field| field.id == id)
                .with_context(|| format!("本条字段不存在 {id}"))?;
            if let Some(name) = self.name {
                field.name = name;
            }
            if let Some(source) = source {
                field.attribute = source;
            }
            if let Some(values) = self.values {
                field.values = values;
            }
        } else {
            let source = source.context("新增本条字段请提供 attribute 或 attribute_id")?;
            fields.push(OwnField {
                id: String::new(),
                name: self.name.unwrap_or_else(|| source.name.clone()),
                attribute: source,
                values: self.values.unwrap_or_default(),
            });
        }
        Ok(())
    }
}

impl ItemChanges {
    fn apply(self, s: &Snapshot, item: &mut Item) -> Result<()> {
        if let Some(name) = self.name {
            item.name = name;
        }
        if let Some(model) = self.model {
            item.model = model;
        }
        if let Some(unit) = self.unit {
            item.unit = unit;
        }
        if let Some(notes) = self.notes {
            item.notes = notes;
        }
        if let Some(container) = self.container {
            item.container = container;
        }
        if let Some(refs) = self.references {
            item.references = refs;
        }
        item.values.extend(self.values);
        item.public_values.extend(self.public_values);
        let mut touched = BTreeSet::new();
        for id in self.remove_own_fields {
            ensure!(touched.insert(id.clone()), "本条字段操作重复 {id}");
            let index = item
                .own_fields
                .iter()
                .position(|f| f.id == id)
                .with_context(|| format!("本条字段不存在 {id}"))?;
            item.own_fields.remove(index);
        }
        for change in self.own_fields {
            if let Some(id) = &change.id {
                ensure!(touched.insert(id.clone()), "本条字段操作重复 {id}");
            }
            change.apply(s, &mut item.own_fields)?;
        }
        for (id, qty) in self.quantities {
            if let Some(n) = qty {
                item.quantities.insert(id, n);
            } else {
                ensure!(s.places.contains_key(&id), "存放位置不存在");
                item.quantities.remove(&id);
            }
        }
        Ok(())
    }
}

fn take<T: DeserializeOwned>(args: &mut Value, name: &str) -> Result<T> {
    let value = args
        .as_object_mut()
        .and_then(|obj| obj.remove(name))
        .with_context(|| format!("缺少 {name}"))?;
    serde_json::from_value(value).with_context(|| format!("{name} 格式错误"))
}

fn changes(args: Value) -> Result<ItemChanges> {
    let properties = args.as_object().context("记录改动应为对象")?;
    for (key, value) in properties {
        ensure!(
            !value.is_null(),
            "{key} 不能为 null；清空请按字段类型使用空字符串或空列表"
        );
    }
    for field in args
        .get("own_fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(obj) = field.as_object() {
            ensure!(
                obj.values().all(|v| !v.is_null()),
                "本条字段的空值请用空列表或省略"
            );
        }
    }
    Ok(serde_json::from_value(args)?)
}

fn create_item(store: &Store, mut args: Value) -> Result<Value> {
    let request_id: String = take(&mut args, "request_id")?;
    let payload = args.clone();
    let name: String = take(&mut args, "name")?;
    let kind: RecordKind = take(&mut args, "kind")?;
    let definition_id: String = if args.get("definition_id").is_some() {
        take(&mut args, "definition_id")?
    } else {
        String::new()
    };
    ensure!(
        args.get("remove_own_fields").is_none(),
        "新建条目不能移除已有字段"
    );
    let changes = changes(args)?;
    ensure!(
        changes.quantities.values().all(Option::is_some),
        "新建记录的数量应为非负整数"
    );
    store.mutate_once("create_item", &request_id, &payload, |s| {
        let mut item: Item =
            serde_json::from_value(json!({"kind":kind,"name":name,"definition_id":definition_id}))?;
        changes.apply(s, &mut item)?;
        Ok(json!(s.save_item(item, true)?))
    })
}

fn update_item(store: &Store, mut args: Value) -> Result<Value> {
    let id: String = take(&mut args, "id")?;
    let expected: u64 = take(&mut args, "revision")?;
    ensure!(
        args.as_object().is_some_and(|obj| !obj.is_empty()),
        "请选择要修改的字段"
    );
    let changes = changes(args)?;
    store.mutate(|s| {
        let mut item = s.items.get(&id).context("条目不存在")?.clone();
        revision(expected, item.revision)?;
        changes.apply(s, &mut item)?;
        Ok(json!(s.save_item(item, false)?))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlaceQuantity {
    item_id: String,
    place_id: String,
    revision: u64,
    quantity: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileSearch {
    #[serde(default)]
    text: String,
    #[serde(default)]
    page: usize,
    size: Option<usize>,
}

fn list_files(store: &Store, query: FileSearch) -> Result<Value> {
    let s = store.snapshot()?;
    let needle = query.text.to_lowercase();
    let size = query.size.unwrap_or(50);
    ensure!((1..=200).contains(&size), "文件列表每页 1～200 项");
    let mut files: Vec<_> = s
        .files
        .values()
        .filter(|file| {
            [
                &file.title,
                &file.original_name,
                &file.relative_path,
                &file.id,
            ]
            .iter()
            .any(|s| s.to_lowercase().contains(&needle))
        })
        .collect();
    files.sort_by_key(|file| (&file.title, &file.id));
    let total = files.len();
    let page: Vec<_> = files
        .into_iter()
        .skip(query.page.saturating_mul(size))
        .take(size)
        .map(file_json)
        .collect();
    Ok(json!({"files":page,"total":total,"page":query.page,"size":size}))
}

pub(crate) fn call(store: &Store, name: &str, args: Value) -> Result<Value> {
    match name {
        "create_item" => create_item(store, args),
        "update_item" => update_item(store, args),
        "set_place_quantity" => {
            let request: PlaceQuantity = serde_json::from_value(args)?;
            update_item(
                store,
                json!({"id":request.item_id,"revision":request.revision,
                "quantities":{request.place_id:request.quantity}}),
            )
        }
        "list_files" => list_files(store, serde_json::from_value(args)?),
        "attach_file" => {
            ensure!(
                args.get("revision").is_some(),
                "请提供附件关联修订号，首次关联填 0"
            );
            ensure!(
                args["revision"] == 0 || args.get("purpose").is_some(),
                "修改已有文件关联时请填写用途，空字符串可清空用途"
            );
            let attachment: Attachment = serde_json::from_value(args)?;
            Ok(json!(store.attach(attachment)?))
        }
        _ => bail!("未知物料工具 {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{upload, Upload};
    use crate::model::{Definition, Place};
    use crate::{api::App, query::item_detail_json};
    use uuid::Uuid;

    struct Data(std::path::PathBuf);
    impl Data {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("vault-mcp-items-{}", Uuid::new_v4())))
        }
    }
    impl Drop for Data {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn partial_updates_preserve_roles_local_fields_locations_and_retry_results() {
        let data = Data::new();
        let app = App::open(data.0.clone()).unwrap();
        let store = &app.store;
        let attr: Attribute = serde_json::from_value(json!({"name":"厂商","kind":"text"})).unwrap();
        let attr = store.save_attribute(attr, true).unwrap();
        let definition: Definition = serde_json::from_value(json!({"name":"开发板","fields":[
            {"attribute_id":attr.id,"label":"芯片厂商"},{"attribute_id":attr.id,"label":"板厂"}
        ]}))
        .unwrap();
        let definition = store.save_definition(definition, true).unwrap();
        let chip = &definition.fields[0].binding_id;
        let board = &definition.fields[1].binding_id;
        let place = |name: &str| {
            let p: Place = serde_json::from_value(json!({"name":name})).unwrap();
            store.save_place(p, true).unwrap().id
        };
        let a = place("抽屉 A");
        let b = place("抽屉 B");
        let request = json!({"request_id":Uuid::new_v4().to_string(),"name":"蓝板","kind":"material",
            "definition_id":definition.id,"values":{chip:[{"value":"芯片厂"}],board:[{"value":"制板厂"}]},
            "quantities":{&a:2,&b:5},"own_fields":[{"name":"已检查","attribute":{"kind":"boolean"},"values":[{"value":false}]}]});
        let saved = call(store, "create_item", request.clone()).unwrap();
        let id = saved["id"].as_str().unwrap();
        let own = saved["own_fields"][0]["id"].as_str().unwrap();
        let modified = call(
            store,
            "update_item",
            json!({"id":id,"revision":1,
            "values":{board:[{"value":"乙厂"}]},"own_fields":[{"id":own,"values":[]}]}),
        )
        .unwrap();
        assert_eq!(modified["values"][chip][0]["value"], "芯片厂");
        assert_eq!(modified["values"][board][0]["value"], "乙厂");
        assert_eq!(modified["own_fields"][0]["values"], json!([]));
        assert_eq!(modified["quantities"][&a], 2);
        let stale = call(
            store,
            "update_item",
            json!({"id":id,"revision":1,"name":"无效修改"}),
        )
        .unwrap_err();
        assert!(crate::store::is_conflict(&stale));
        let counted = call(
            store,
            "set_place_quantity",
            json!({"item_id":id,"revision":2,"place_id":a,"quantity":0}),
        )
        .unwrap();
        assert_eq!(counted["quantities"], json!({&a:0,&b:5}));
        let bad = call(
            store,
            "update_item",
            json!({"id":id,"revision":3,"name":"也应回滚",
            "quantities":{"unknown":5}}),
        )
        .unwrap_err();
        assert!(bad.to_string().contains("位置"));
        let snap = store.snapshot().unwrap();
        assert_eq!(snap.items[id].name, "蓝板");
        assert_eq!(snap.items[id].revision, 3);
        drop(app);
        let reopened = App::open(data.0.clone()).unwrap();
        assert_eq!(
            call(&reopened.store, "create_item", request.clone()).unwrap(),
            saved
        );
        let mut altered = request;
        altered["name"] = json!("另一个");
        assert!(call(&reopened.store, "create_item", altered).is_err());
        assert_eq!(reopened.store.snapshot().unwrap().items.len(), 1);
    }

    #[test]
    fn files_can_be_found_linked_and_updated_by_the_attachment_revision() {
        let data = Data::new();
        let app = App::open(data.0.clone()).unwrap();
        let create = |name: &str| {
            call(
                &app.store,
                "create_item",
                json!(
            {"request_id":Uuid::new_v4().to_string(),"kind":"list","name":name}),
            )
            .unwrap()
        };
        let source = create("原资料");
        let target = create("关联资料");
        let file = upload(
            &app.store,
            &app.data,
            Upload {
                owner_id: source["id"].as_str().unwrap().into(),
                folder: "手册".into(),
                filename: "PM2000.txt".into(),
                title: "产品手册".into(),
                purpose: "原文".into(),
            },
            b"reference",
        )
        .unwrap();
        let files = call(&app.store, "list_files", json!({"text":"pm2000"})).unwrap();
        assert_eq!(files["files"][0]["id"], file.id);
        let mut attach =
            json!({"file_id":file.id,"owner_id":target["id"],"revision":0,"purpose":"说明"});
        let linked = call(&app.store, "attach_file", attach.clone()).unwrap();
        assert_eq!(linked["revision"], 1);
        let stale = call(&app.store, "attach_file", attach.clone()).unwrap_err();
        assert!(crate::store::is_conflict(&stale));
        let snap = app.store.snapshot().unwrap();
        let detail = item_detail_json(&snap, &snap.items[target["id"].as_str().unwrap()]);
        attach["revision"] = detail["attachments"][0]["revision"].clone();
        attach["purpose"] = json!("样件规格");
        assert_eq!(
            call(&app.store, "attach_file", attach).unwrap()["purpose"],
            "样件规格"
        );
        assert_eq!(app.store.snapshot().unwrap().attachments.len(), 2);
    }
}

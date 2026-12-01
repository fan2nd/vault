//! Typed catalog writes exposed by the MCP server.
use crate::mcp_tools::operation;
use crate::model::{Attribute, Definition, Place, Snapshot};
use crate::store::Store;
use anyhow::{ensure, Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub(crate) fn attribute_properties() -> Value {
    json!({
        "name":{"type":"string"},
        "kind":{"type":"string","enum":["text","number","range","boolean","date","option","url","reference","file"]},
        "multiple":{"type":"boolean"},
        "unit":{"type":"string","description":"数值的基准单位。空字符串表示无单位。"},
        "target":{"type":"string","description":"引用属性的目标种类 ID。* 表示任何种类。"},
        "options":{"type":"array","items":{"type":"string"},"description":"枚举属性的完整候选值列表。"},
        "status":{"type":"string","enum":["active","retired","trashed"],"description":"启用、停用或放入回收站。恢复时使用 active。"}
    })
}

fn definition_properties(create: bool) -> Value {
    let mut binding = json!({
        "type":"object",
        "properties":{
            "attribute_id":{"type":"string","description":"属性库 ID，同一属性可重复选用。"},
            "binding_id":{"type":"string","description":"种类内的角色 ID，新角色可省略。"},
            "label":{"type":"string","description":"角色名称，空字符串使用属性名称。"},
            "retired":{"type":"boolean"},
            "required":{"type":"boolean"},
            "visible":{"type":"boolean"}
        },
        "additionalProperties":false
    });
    if create {
        binding["required"] = json!(["attribute_id"]);
    } else {
        binding["anyOf"] = json!([{"required":["attribute_id"]},{"required":["binding_id"]}]);
    }
    json!({
        "name":{"type":"string"},
        "fields":{"type":"array","items":binding,
            "description":"按顺序提供完整角色列表。更新时省略 fields 保留全部角色；列表内提供已有 binding_id 时可只改其中几项设置。"}
    })
}

fn place_properties() -> Value {
    json!({
        "name":{"type":"string"},
        "parent_id":{"type":["string","null"],"description":"上级位置 ID。null 表示根位置。"},
        "model_id":{"type":["string","null"],"description":"收纳盒型号的物料 ID。普通位置使用 null。"}
    })
}

fn catalog_schema(mut properties: Value, create: bool, required: &[&str]) -> Value {
    let (required, min_properties) = if create {
        properties["request_id"] = json!({"type":"string","format":"uuid","description":"本次创建的请求 UUID。同一次提交重试时重复使用。"});
        let mut required = required.to_vec();
        required.push("request_id");
        (required, 1)
    } else {
        properties["id"] = json!({"type":"string","description":"要修改的对象 ID。"});
        properties["revision"] =
            json!({"type":"integer","minimum":0,"description":"刚读取的修订号。"});
        (vec!["id", "revision"], 3)
    };
    json!({"type":"object","properties":properties,"required":required,"minProperties":min_properties,"additionalProperties":false})
}

pub(crate) fn tools() -> Vec<Value> {
    let visibility = json!({"type":"object","additionalProperties":{"type":"boolean"}});
    vec![
        operation(
            "create_attribute", "新建属性",
            "创建可复用属性。新建枚举时提供 options，引用时提供 target。返回属性 ID 与修订号。",
            catalog_schema(attribute_properties(), true, &["name", "kind"]), false, false, true,
        ),
        operation(
            "update_attribute", "修改属性",
            "按修订号修改指定属性，可停用、移入回收站或恢复。省略的字段保留。",
            catalog_schema(attribute_properties(), false, &[]), false, true, false,
        ),
        operation(
            "create_definition", "新建种类",
            "创建种类，可同时选用属性并为同一属性指定多个角色。返回种类、角色 ID 与修订号。",
            catalog_schema(definition_properties(true), true, &["name"]), false, false, true,
        ),
        operation(
            "update_definition", "修改种类及字段角色",
            "可只改种类名称。提供 fields 时按给出的完整列表排序和保存。保留原角色时带回 binding_id。",
            catalog_schema(definition_properties(false), false, &[]), false, true, false,
        ),
        operation(
            "create_place", "新建收纳位置", "登记根位置、下级位置或具体收纳盒。返回位置 ID 与修订号。",
            catalog_schema(place_properties(), true, &["name"]), false, false, true,
        ),
        operation(
            "update_place", "修改或移动收纳位置",
            "修改指定位置的名称、上级或收纳盒型号。省略的字段保留。",
            catalog_schema(place_properties(), false, &[]), false, true, false,
        ),
        operation(
            "set_public_fields", "配置物料公共字段",
            "先用 list_public_fields 读取当前完整配置作为 expected。changes 只填写要变更的属性 ID。true 为总览可见，false 为隐藏列，null 为取消公共字段。",
            json!({
                "type":"object","properties":{
                    "expected":visibility,
                    "changes":{"type":"object","minProperties":1,"additionalProperties":{"type":["boolean","null"]}}
                },"required":["expected","changes"],"additionalProperties":false
            }), false, true, false,
        ),
    ]
}

// Remove the operation envelope before deserializing the business model.
// This keeps unknown or read-only properties from being silently discarded.
fn take<T: DeserializeOwned>(fields: &mut Map<String, Value>, key: &str) -> Result<T> {
    let raw = fields.remove(key).with_context(|| format!("缺少 {key}"))?;
    serde_json::from_value(raw).with_context(|| format!("{key} 无效"))
}

fn merge_bindings(original: &Value, fields: &mut Value) {
    let (Some(original), Some(fields)) = (original.as_array(), fields.as_array_mut()) else {
        return;
    };
    for supplied in fields {
        let Some(id) = supplied["binding_id"].as_str() else {
            continue;
        };
        if let Some(previous) = original.iter().find(|b| b["binding_id"] == id) {
            let Some(changes) = supplied.as_object_mut() else {
                continue;
            };
            for (key, val) in previous.as_object().expect("serialized Binding") {
                changes.entry(key.clone()).or_insert_with(|| val.clone());
            }
        }
    }
}

fn save<T: Serialize + DeserializeOwned>(
    store: &Store,
    name: &str,
    mut args: Value,
    find: impl for<'s> Fn(&'s Snapshot, &str) -> Option<&'s T>,
    write: fn(&mut Snapshot, T, bool) -> Result<T>,
) -> Result<Value> {
    let fields = args.as_object_mut().context("工具参数必须是对象")?;
    if name.starts_with("create_") {
        let request_id: String = take(fields, "request_id")?;
        ensure!(
            !fields.contains_key("id") && !fields.contains_key("revision"),
            "新建时由服务分配对象 ID 和修订号"
        );
        let data = serde_json::from_value(args.clone())?;
        return Ok(json!(store.mutate_once(name, &request_id, &args, |s| {
            write(s, data, true)
        })?));
    }
    let id: String = take(fields, "id")?;
    let expected: u64 = take(fields, "revision")?;
    ensure!(!fields.is_empty(), "请至少指定一项修改");
    store.mutate(|s| {
        let mut data = json!(find(s, &id).context("对象不存在")?);
        if name == "update_definition" {
            if let Some(proposed) = fields.get_mut("fields") {
                merge_bindings(&data["fields"], proposed);
            }
        }
        let current = data.as_object_mut().expect("serialized catalog record");
        current.append(fields);
        current.insert("revision".into(), json!(expected));
        let saved = write(s, serde_json::from_value(data)?, false)?;
        Ok(json!(saved))
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicFieldChanges {
    expected: BTreeMap<String, bool>,
    changes: BTreeMap<String, Option<bool>>,
}

pub(crate) fn call(store: &Store, name: &str, args: Value) -> Result<Value> {
    match name {
        "create_attribute" | "update_attribute" => save::<Attribute>(
            store,
            name,
            args,
            |s, id| s.attributes.get(id),
            Snapshot::save_attribute,
        ),
        "create_definition" | "update_definition" => save::<Definition>(
            store,
            name,
            args,
            |s, id| s.definitions.get(id),
            Snapshot::save_definition,
        ),
        "create_place" | "update_place" => save::<Place>(
            store,
            name,
            args,
            |s, id| s.places.get(id),
            Snapshot::save_place,
        ),
        "set_public_fields" => {
            let change: PublicFieldChanges = serde_json::from_value(args)?;
            ensure!(!change.changes.is_empty(), "请至少指定一个公共字段");
            let mut result = change.expected.clone();
            for (id, visibility) in change.changes {
                match visibility {
                    Some(visible) => result.insert(id, visible),
                    None => result.remove(&id),
                };
            }
            store.save_public_fields(result.clone(), change.expected)?;
            Ok(json!({"fields":result}))
        }
        _ => anyhow::bail!("未知的管理工具"),
    }
}

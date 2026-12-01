use crate::{
    category_removal::{self, DefinitionId},
    classify::{self, ClassifyRequest},
    mcp_tools::operation,
    organize::{Batch, Draft, DraftVersion},
    store::Store,
};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

fn classification_schema(preview: bool) -> Value {
    let cell = object(json!({"value":{}, "role":{"type":"string"}}), &["value"]);
    let record = object(
        json!({
            "id":{"type":"string"}, "revision":{"type":"integer","minimum":0},
            "values":{"type":"object","description":"需补填的目标绑定 ID 对应有序值列表。",
                "additionalProperties":{"type":"array","items":cell}}
        }),
        &["id", "revision"],
    );
    let mut required = vec!["items"];
    if !preview {
        required.push("request_id");
    }
    object(
        json!({
            "items":{"type":"array","minItems":1,"items":record},
            "name":{"type":"string","description":"新种类名称。"},
            "definition_id":{"type":"string","description":"归入已有种类时提供其 ID 及 definition_revision。"},
            "definition_revision":{"type":"integer","minimum":0},
            "selected":{"type":"array","items":{"type":"string"},"description":"预览返回的字段 key，省略采用默认勾选。"},
            "request_id":{"type":"string","format":"uuid","description":"本次归类请求 UUID，同一提交重试时复用。"}
        }),
        &required,
    )
}

fn draft_schema() -> Value {
    let row = object(
        json!({
            "revision":{"type":"integer","minimum":0},
            "targets":{"type":"array","items":{"type":"array","items":{"type":"string"}},
                "description":"按照来源值的原顺序，为每个值列出一个或多个目标字段绑定 ID。"}
        }),
        &["revision", "targets"],
    );
    let mut schema = object(
        json!({
            "request_id":{"type":"string","format":"uuid","description":"新建草稿的幂等提交编号。"},
            "id":{"type":"string","description":"已有草稿的 ID。新建时省略。"},
            "revision":{"type":"integer","minimum":0,"description":"已有草稿的当前修订号。"},
            "definition_id":{"type":"string"},"definition_revision":{"type":"integer","minimum":0},
            "source":{"type":"string","description":"来源字段的绑定 ID。"},
            "rows":{"type":"object","minProperties":1,"description":"记录 ID 到该记录的整理计划。保存草稿时提交完整 rows。",
                "additionalProperties":row}
        }),
        &["definition_id", "definition_revision", "source", "rows"],
    );
    schema["anyOf"] = json!([{"required":["request_id"]},{"required":["id","revision"]}]);
    schema
}

pub(crate) fn tools() -> Vec<Value> {
    let id = object(json!({"id":{"type":"string"}}), &["id"]);
    let version = object(
        json!({"id":{"type":"string"},"revision":{"type":"integer","minimum":0}}),
        &["id", "revision"],
    );
    let batch = object(
        json!({
            "id":{"type":"string"},"revision":{"type":"integer","minimum":0},
            "items":{"type":"array","minItems":1,"uniqueItems":true,"items":{"type":"string"},"description":"本次已核对的记录 ID。"}
        }),
        &["id", "revision", "items"],
    );
    let mut remove = object(
        json!({
            "id":{"type":"string"},"revision":{"type":"integer","minimum":0},
            "mode":{"enum":["if_empty","move_to_unclassified"],"type":"string"},
            "item_revisions":{"type":"object","additionalProperties":{"type":"integer","minimum":0},
                "description":"move_to_unclassified 时原样传入预览返回的记录修订号。"}
        }),
        &["id", "revision", "mode"],
    );
    remove["if"] =
        json!({"properties":{"mode":{"const":"move_to_unclassified"}},"required":["mode"]});
    remove["then"] = json!({"required":["item_revisions"]});

    vec![
        operation(
            "preview_classification",
            "预览归类",
            "预览未分类物料或基础资料的兼容字段、冲突和目标种类必填值。",
            classification_schema(true),
            true,
            false,
            true,
        ),
        operation(
            "classify_items",
            "归类记录",
            "将选中记录一起建类或加入已有种类；重复提交同一请求 UUID 返回原结果。",
            classification_schema(false),
            false,
            false,
            true,
        ),
        operation(
            "list_organize_drafts",
            "查看字段整理草稿列表",
            "返回草稿编号、种类、来源字段和修订号；可按种类 ID 筛选。",
            object(json!({"definition_id":{"type":"string"}}), &[]),
            true,
            false,
            true,
        ),
        operation(
            "get_organize_draft",
            "读取字段整理草稿",
            "获取指定草稿的完整计划，可继续修改或提交所选记录。",
            id.clone(),
            true,
            false,
            true,
        ),
        operation(
            "save_organize_draft",
            "保存字段整理草稿",
            "新建或更新完整字段整理计划。新建传稳定请求 UUID，更新传草稿 ID 和修订号。",
            draft_schema(),
            false,
            true,
            false,
        ),
        operation(
            "apply_organize_batch",
            "提交已核对的整理记录",
            "仅迁移 items 中的原值及其去向；同批任意冲突整批撤回，其他记录保留在草稿中。",
            batch,
            false,
            true,
            false,
        ),
        operation(
            "discard_organize_draft",
            "放弃字段整理草稿",
            "丢弃指定修订的未提交整理计划。此前分批提交的修改保留。",
            version,
            false,
            true,
            false,
        ),
        operation(
            "preview_definition_removal",
            "预览移除种类",
            "查看物料、资料、待保留字段数、涉及记录的修订号与阻止移除的引用和草稿。",
            id,
            true,
            false,
            true,
        ),
        operation(
            "remove_definition",
            "移除种类",
            "移除空种类，或明确把其中所有记录迁至未分类并保留已填字段。使用预览返回的修订号。",
            remove,
            false,
            true,
            false,
        ),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftFilter {
    definition_id: Option<String>,
}

pub(crate) fn call(store: &Store, name: &str, mut args: Value) -> Result<Value> {
    match name {
        "preview_classification" => Ok(json!(classify::preview(
            &store.snapshot()?,
            &serde_json::from_value(args)?
        )?)),
        "classify_items" => {
            let request: ClassifyRequest = serde_json::from_value(args)?;
            ensure!(request.request_id.is_some(), "请填写本次归类的请求 UUID");
            Ok(json!(classify::apply(store, &request)?))
        }
        "list_organize_drafts" => {
            let filter: DraftFilter = serde_json::from_value(args)?;
            let drafts: Vec<_> = store.snapshot()?.drafts.into_values()
                .filter(|draft| filter.definition_id.as_ref().is_none_or(|id| id == &draft.definition_id))
                .map(|draft| json!({"id":draft.id,"revision":draft.revision,"definition_id":draft.definition_id,
                    "definition_revision":draft.definition_revision,"source":draft.source,"record_count":draft.rows.len()})).collect();
            Ok(json!({"drafts":drafts}))
        }
        "get_organize_draft" => {
            let request: DraftVersionId = serde_json::from_value(args)?;
            Ok(json!(store
                .snapshot()?
                .drafts
                .get(&request.id)
                .context("整理草稿不存在")?))
        }
        "save_organize_draft" => {
            let key = args
                .as_object_mut()
                .context("需要草稿对象")?
                .remove("request_id")
                .map(serde_json::from_value::<String>)
                .transpose()?;
            let draft: Draft = serde_json::from_value(args)?;
            if let Some(key) = key {
                let saved =
                    store.mutate_once(name, &key, &draft, |s| s.save_draft(draft.clone()))?;
                Ok(json!(saved))
            } else {
                ensure!(!draft.id.is_empty(), "新建草稿请填写请求 UUID");
                Ok(json!(store.save_draft(draft)?))
            }
        }
        "apply_organize_batch" => {
            let batch: Batch = serde_json::from_value(args)?;
            Ok(json!(store.apply_batch_details(batch)?))
        }
        "discard_organize_draft" => {
            let draft: DraftVersion = serde_json::from_value(args)?;
            let id = draft.id.clone();
            store.discard_draft(draft)?;
            Ok(json!({"id":id,"discarded":true}))
        }
        "preview_definition_removal" => {
            let request: DefinitionId = serde_json::from_value(args)?;
            Ok(json!(category_removal::preview(
                &store.snapshot()?,
                &request.id
            )?))
        }
        "remove_definition" => Ok(json!(category_removal::remove(
            store,
            serde_json::from_value(args)?
        )?)),
        _ => anyhow::bail!("未知的种类整理工具"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DraftVersionId {
    id: String,
}

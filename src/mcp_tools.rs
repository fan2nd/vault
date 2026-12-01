use crate::{mcp_catalog, mcp_items, mcp_organize, query, store::Store};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::LazyLock;

fn bounds_schema() -> Value {
    json!({
        "type": "object",
        "properties": {"min": {"type": "number"}, "max": {"type": "number"}},
        "minProperties": 1,
        "additionalProperties": false
    })
}

fn filter_schema() -> Value {
    let mut covers = bounds_schema();
    covers["description"] = json!("按字段单位查询范围。两个端点指定一段工作区间，只给一个端点表示查询该工作点。物料须有一组已知上下限同时覆盖整个请求。");
    json!({
        "type": "object",
        "properties": {
            "field_id": {
                "type": "string",
                "description": "从字段定义读取的属性 ID。仅在某条记录上定义的本条字段使用该字段自己的 id。"
            },
            "scope": {
                "type": "string", "enum": ["category", "public", "own"],
                "description": "分别指种类字段、公共字段、本条字段。省略时查询所有来源，传 binding_id 时默认查种类。"
            },
            "binding_id": {
                "type": "string",
                "description": "指定种类中某个字段角色，使用 list_definitions 返回的 binding_id，例如芯片厂商或板厂。scope=own 时可指定本条字段 id。"
            },
            "equals": {
                "description": "按存储类型精确匹配。枚举用选项文本，日期用 YYYY-MM-DD，引用用目标条目或文件 ID。",
                "anyOf": [{"type": "string"}, {"type": "boolean"}, {"type": "number"}, bounds_schema()]
            },
            "min": {"type": "number", "description": "数值字段的下限，含边界，按字段声明的单位传入。"},
            "max": {"type": "number", "description": "数值字段的上限，含边界，按字段声明的单位传入。"},
            "covers": covers,
            "has_value": {
                "type": "boolean",
                "description": "true 筛选已填写的值，含 0 和 false。false 筛选适用且各匹配字段都未填写的条目，此时只传字段和角色。"
            }
        },
        "required": ["field_id"],
        "additionalProperties": false,
        "anyOf": [
            {"required": ["equals"]}, {"required": ["min"]}, {"required": ["max"]},
            {"required": ["covers"]}, {"required": ["has_value"]}
        ],
        "allOf": [
            {
                "if": {"required": ["has_value"], "properties": {"has_value": {"const": false}}},
                "then": {"not": {"anyOf": [
                    {"required": ["equals"]}, {"required": ["min"]},
                    {"required": ["max"]}, {"required": ["covers"]}
                ]}}
            },
            {
                "if": {"required": ["covers"]},
                "then": {
                    "not": {"anyOf": [{"required": ["min"]}, {"required": ["max"]}]},
                    "properties": {"equals": bounds_schema()}
                }
            },
            {
                "if": {"anyOf": [{"required": ["min"]}, {"required": ["max"]}]},
                "then": {"properties": {"equals": {"type": "number"}}}
            }
        ]
    })
}

fn search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "text": {"type": "string", "description": "搜索名称、型号、备注、已填字段及关联资料名称。"},
            "kind": {"type": "string", "enum": ["material", "list"], "description": "material 为物料，list 为基础资料。省略时两者都查。"},
            "definition_id": {"type": "string", "description": "种类 ID。空字符串仅查未分类，省略时包含所有种类及未分类。"},
            "available": {"type": "boolean", "default": false, "description": "true 仅查总数量大于零的条目，false 包含零库存。"},
            "filters": {
                "type": "array", "maxItems": 32, "items": filter_schema(),
                "description": "条目必须符合全部条件。一个条件的值限制须由同一个值同时满足。"
            },
            "page": {"type": "integer", "minimum": 0, "default": 0, "description": "从 0 开始的页码。"},
            "size": {"type": "integer", "minimum": 1, "maximum": 200, "default": 50}
        },
        "additionalProperties": false
    })
}

fn tool(name: &str, title: &str, description: &str, input: Value) -> Value {
    operation(name, title, description, input, true, false, true)
}

pub(crate) fn operation(
    name: &str,
    title: &str,
    description: &str,
    input: Value,
    read_only: bool,
    destructive: bool,
    idempotent: bool,
) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input,
        "annotations": {"title": title, "readOnlyHint":read_only, "destructiveHint":destructive,
                        "idempotentHint": idempotent, "openWorldHint": false}
    })
}

fn read_tools() -> Vec<Value> {
    let empty = json!({"type": "object", "properties": {}, "additionalProperties": false});
    vec![
        tool("search_items", "筛选物料与资料",
            "按名称、种类、库存和字段组合筛选，返回 items、total、page、size。选型先用 list_definitions 确定字段角色和单位。", search_schema()),
        tool("get_item", "查看物料或资料",
            "按条目 ID 读取字段、各位置数量、总数量、资料引用和关联文件。可用 get_item 继续查看关联资料，用 list_places 解析位置。",
            json!({"type": "object", "properties": {"id": {"type": "string", "description": "search_items 返回的条目 ID 或资料引用 ID。"}}, "required": ["id"], "additionalProperties": false})),
        tool("list_attributes", "查询属性定义",
            "按属性 ID 返回名称、类型、单位、多值设置、枚举选项和引用目标。查询具体种类所用的字段角色请用 list_definitions。", empty.clone()),
        tool("list_public_fields", "查询公共字段",
            "返回适用于全部物料的属性 ID 到总览显示开关的映射。false 表示总览隐藏，该字段仍适用。用 list_attributes 读取字段定义。", empty.clone()),
        tool("list_definitions", "查询种类及选型字段",
            "按种类 ID 返回字段列表。按名称和角色找到 display_name、field_id、binding_id、类型与单位，再将 ID 传给 search_items。", empty.clone()),
        tool("list_places", "查询收纳位置",
            "按位置 ID 返回名称、完整路径、上级位置和收纳盒型号的物料 ID，可与 get_item 的 quantities 对照。", empty),
    ]
}

fn read(store: &Store, name: &str, args: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ItemId {
        id: String,
    }
    let s = store.snapshot()?;
    match name {
        "search_items" => query::search(&s, args),
        "get_item" => {
            let ItemId { id } = serde_json::from_value(args)?;
            Ok(query::item_detail_json(
                &s,
                s.items.get(&id).context("条目不存在")?,
            ))
        }
        _ => {
            ensure!(
                args.as_object().is_some_and(|args| args.is_empty()),
                "此工具不接受查询参数"
            );
            Ok(match name {
                "list_attributes" => json!(s.attributes),
                "list_definitions" => query::definitions_json(&s),
                "list_public_fields" => json!(s.public_fields),
                "list_places" => query::places_json(&s),
                _ => anyhow::bail!("未知查询工具"),
            })
        }
    }
}

pub(crate) type Handler = fn(&Store, &str, Value) -> Result<Value>;

// Register each schema alongside its handler so discovery and invocation agree.
static TOOLS: LazyLock<Vec<(Value, Handler)>> = LazyLock::new(|| {
    let groups = [
        (read_tools(), read as Handler),
        (mcp_items::tools(), mcp_items::call),
        (mcp_catalog::tools(), mcp_catalog::call),
        (mcp_organize::tools(), mcp_organize::call),
    ];
    groups
        .into_iter()
        .flat_map(|(tools, handler)| tools.into_iter().map(move |tool| (tool, handler)))
        .collect()
});

pub(crate) fn list() -> Value {
    json!({"tools": TOOLS.iter().map(|(tool, _)| tool).collect::<Vec<_>>()})
}

pub(crate) fn handler(name: &str) -> Option<Handler> {
    TOOLS
        .iter()
        .find(|(tool, _)| tool["name"] == name)
        .map(|(_, handle)| *handle)
}

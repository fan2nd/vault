use crate::model::{FieldScope, FileRecord, Item, ItemField, RecordKind, Snapshot};
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::{json, Number, Value};
use std::{cmp::Ordering, collections::BTreeMap};

pub(crate) fn file_json(file: &FileRecord) -> Value {
    let mut v = json!(file);
    v["content_path"] = json!(format!("/api/files/{}/content", file.id));
    v
}

pub(crate) fn item_json(s: &Snapshot, item: &Item) -> Value {
    let mut v = json!(item);
    let attachments: Vec<_> = s
        .attachments
        .range(format!("{}/", item.id)..)
        .take_while(|(_, attachment)| attachment.owner_id == item.id)
        .map(|(_, attachment)| {
            json!({
                "file":file_json(&s.files[&attachment.file_id]), "purpose":attachment.purpose,
                "revision":attachment.revision
            })
        })
        .collect();
    v["attachments"] = json!(attachments);
    v["quantity"] = json!(s.total(item));
    v["code"] = json!(format!("P-{}", item.id[..8].to_uppercase()));
    v
}

pub(crate) fn item_detail_json(s: &Snapshot, item: &Item) -> Value {
    let mut v = item_json(s, item);
    let files: BTreeMap<_, _> = s
        .item_fields(item)
        .into_iter()
        .filter(|f| f.attribute.kind == "file")
        .flat_map(|f| f.cells)
        .filter_map(|cell| cell.value.as_str())
        .map(|id| (id, file_json(&s.files[id])))
        .collect();
    v["referenced_files"] = json!(files);
    v
}

pub(crate) fn definitions_json(s: &Snapshot) -> Value {
    let mut definitions = json!(s.definitions);
    for (id, definition) in &s.definitions {
        for (index, binding) in definition.fields.iter().enumerate() {
            let attr = &s.attributes[&binding.attribute_id];
            let field = &mut definitions[id]["fields"][index];
            field["field_id"] = json!(attr.id);
            field["display_name"] = json!(binding.display_name(attr));
            field["kind"] = json!(attr.kind);
            field["unit"] = json!(attr.unit);
            field["multiple"] = json!(attr.multiple);
        }
    }
    definitions
}

pub(crate) fn places_json(s: &Snapshot) -> Value {
    let places: BTreeMap<_, _> = s
        .places
        .iter()
        .map(|(id, place)| {
            let mut v = json!(place);
            v["path"] = json!(s.place_path(id));
            (id, v)
        })
        .collect();
    json!(places)
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Query {
    text: String,
    definition_id: Option<String>,
    kind: Option<RecordKind>,
    available: bool,
    filters: Vec<Filter>,
    page: usize,
    size: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bounds {
    min: Option<Number>,
    max: Option<Number>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Filter {
    scope: Option<FieldScope>,
    binding_id: Option<String>,
    field_id: String,
    has_value: Option<bool>,
    equals: Option<Value>,
    min: Option<Number>,
    max: Option<Number>,
    covers: Option<Bounds>,
}

impl Filter {
    fn validate(&self) -> Result<()> {
        let scalar = self.min.is_some() || self.max.is_some();
        let compares_value = self.equals.is_some() || scalar || self.covers.is_some();
        ensure!(
            self.has_value.is_some() || compares_value,
            "查询条件不能为空"
        );
        ensure!(
            self.has_value != Some(false) || !compares_value,
            "查找空值时不能同时比较参数值"
        );
        if let Some(equals) = &self.equals {
            if let Some(range) = equals.as_object() {
                ensure!(
                    !range.is_empty()
                        && range
                            .iter()
                            .all(|(k, v)| matches!(k.as_str(), "min" | "max") && v.is_number()),
                    "范围值应为含 min 或 max 的数值对象"
                );
                if let (Some(low), Some(high)) =
                    (equals["min"].as_number(), equals["max"].as_number())
                {
                    ensure!(compare_numbers(low, high).is_le(), "范围下限不能大于上限");
                }
            } else {
                ensure!(
                    equals.is_string() || equals.is_number() || equals.is_boolean(),
                    "equals 需要与属性同类型的值"
                );
            }
            ensure!(
                !scalar || equals.is_number(),
                "数值上下限只可与数值 equals 合用"
            );
            ensure!(
                self.covers.is_none() || equals.is_object(),
                "covers 只可与范围 equals 合用"
            );
        }
        if let (Some(min), Some(max)) = (&self.min, &self.max) {
            ensure!(compare_numbers(min, max).is_le(), "范围下限不能大于上限");
        }
        if let Some(bounds) = &self.covers {
            ensure!(!scalar, "范围属性的 covers 与数值属性的 min/max 不能混用");
            ensure!(
                bounds.min.is_some() || bounds.max.is_some(),
                "covers 至少需要一个边界"
            );
            if let (Some(min), Some(max)) = (&bounds.min, &bounds.max) {
                ensure!(
                    compare_numbers(min, max).is_le(),
                    "所需范围的下限不能大于上限"
                );
            }
        }
        Ok(())
    }

    fn applies_to(&self, field: &ItemField<'_>) -> bool {
        let id = if field.attribute.id.is_empty() {
            field.id
        } else {
            &field.attribute.id
        };
        let scope = self
            .scope
            .or(self.binding_id.as_ref().map(|_| FieldScope::Category));
        self.field_id == id
            && scope.is_none_or(|s| s == field.scope)
            && self
                .binding_id
                .as_deref()
                .is_none_or(|role| role == field.id)
    }

    fn matches(&self, fields: &[ItemField<'_>]) -> bool {
        let mut applicable = false;
        for field in fields.iter().filter(|field| self.applies_to(field)) {
            applicable = true;
            if self.has_value == Some(false) {
                if !field.cells.is_empty() {
                    return false;
                }
            } else if field
                .cells
                .iter()
                .any(|cell| self.matches_value(&cell.value))
            {
                return true;
            }
        }
        self.has_value == Some(false) && applicable
    }

    fn matches_value(&self, value: &Value) -> bool {
        if self
            .equals
            .as_ref()
            .is_some_and(|expected| !values_equal(value, expected))
        {
            return false;
        }
        if let Some(required) = &self.covers {
            // A single requested endpoint is a point. Both stored endpoints are
            // needed to establish that this point (or the full interval) is covered.
            let (Some(low), Some(high)) = (value["min"].as_number(), value["max"].as_number())
            else {
                return false;
            };
            let first = required.min.as_ref().or(required.max.as_ref()).unwrap();
            let last = required.max.as_ref().unwrap_or(first);
            return compare_numbers(low, first).is_le() && compare_numbers(high, last).is_ge();
        }
        if self.min.is_some() || self.max.is_some() {
            return value.as_number().is_some_and(|n| {
                self.min
                    .as_ref()
                    .is_none_or(|min| compare_numbers(n, min).is_ge())
                    && self
                        .max
                        .as_ref()
                        .is_none_or(|max| compare_numbers(n, max).is_le())
            });
        }
        true
    }
}

// The JSON encodings 1 and 1.0 denote the same selected value. Avoid rounding
// a large stored integer through f64 merely to compare it to a float.
fn compare_numbers(left: &Number, right: &Number) -> Ordering {
    fn compare_integer_float(integer: i128, float: f64) -> Ordering {
        integer.cmp(&(float as i128)).then_with(|| {
            0.0_f64
                .partial_cmp(&float.fract())
                .expect("JSON numbers are finite")
        })
    }
    match (left.as_i128(), right.as_i128()) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(a), None) => compare_integer_float(a, right.as_f64().unwrap()),
        (None, Some(b)) => compare_integer_float(b, left.as_f64().unwrap()).reverse(),
        (None, None) => left
            .as_f64()
            .unwrap()
            .partial_cmp(&right.as_f64().unwrap())
            .unwrap(),
    }
}

fn values_equal(left: &Value, right: &Value) -> bool {
    if left == right {
        return true;
    }
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => compare_numbers(a, b).is_eq(),
        (Value::Object(a), Value::Object(b)) if a.len() == b.len() => a
            .iter()
            .all(|(key, val)| b.get(key).is_some_and(|other| values_equal(val, other))),
        _ => false,
    }
}

fn searchable_text(s: &Snapshot, item: &Item, fields: &[ItemField<'_>]) -> String {
    let mut text = format!(
        "P-{} {} {} {} {}",
        &item.id[..8],
        item.id,
        item.name,
        item.model,
        item.notes
    );
    for field in fields {
        for cell in field.cells {
            text.push_str(&format!(" {} {} {}", field.label, cell.value, cell.role));
            if field.attribute.kind == "reference" {
                if let Some(target) = cell.value.as_str().and_then(|id| s.items.get(id)) {
                    text.push(' ');
                    text.push_str(&target.name);
                }
            }
        }
    }
    for id in &item.references {
        if let Some(target) = s.items.get(id) {
            text.push(' ');
            text.push_str(&target.name);
        }
    }
    text.to_lowercase()
}

pub(crate) fn search(s: &Snapshot, args: Value) -> Result<Value> {
    let q: Query = serde_json::from_value(args)?;
    ensure!(q.filters.len() <= 32, "一次最多 32 条参数条件");
    for f in &q.filters {
        f.validate()?;
    }
    let needle = q.text.to_lowercase();
    let mut matches: Vec<_> = s
        .items
        .values()
        .filter(|i| {
            if q.definition_id
                .as_ref()
                .is_some_and(|id| id != &i.definition_id)
                || q.kind.is_some_and(|kind| i.kind != kind)
                || (q.available && s.total(i) == 0)
            {
                return false;
            }
            if needle.is_empty() && q.filters.is_empty() {
                return true;
            }
            let mut fields = s.item_fields(i);
            fields.retain(|field| !field.retired);
            (needle.is_empty() || searchable_text(s, i, &fields).contains(&needle))
                && q.filters.iter().all(|f| f.matches(&fields))
        })
        .collect();
    matches.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    let total = matches.len();
    let size = if q.size == 0 { 50 } else { q.size.min(200) };
    let start = q.page.saturating_mul(size);
    let items: Vec<_> = matches
        .into_iter()
        .skip(start)
        .take(size)
        .map(|i| {
            let mut result = item_json(s, i);
            // Search omits retired values. get_item retains the complete history.
            if let (Some(values), Some(kind)) = (
                result["values"].as_object_mut(),
                s.definitions.get(&i.definition_id),
            ) {
                for field in kind.fields.iter().filter(|field| field.retired) {
                    values.remove(&field.binding_id);
                }
            }
            result
        })
        .collect();
    Ok(json!({"items":items,"total":total,"page":q.page,"size":size}))
}

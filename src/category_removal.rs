use crate::{
    model::{revision, Conflict, OwnField, RecordKind, Snapshot},
    store::Store,
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DefinitionId {
    pub id: String,
}

#[derive(Serialize)]
pub(crate) struct Blocker {
    kind: &'static str,
    id: String,
    name: String,
}

#[derive(Serialize)]
pub(crate) struct Preview {
    id: String,
    name: String,
    revision: u64,
    item_revisions: BTreeMap<String, u64>,
    material_count: usize,
    list_count: usize,
    value_field_count: usize,
    blockers: Vec<Blocker>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    IfEmpty,
    MoveToUnclassified,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Remove {
    id: String,
    revision: u64,
    mode: Mode,
    item_revisions: Option<BTreeMap<String, u64>>,
}

#[derive(Serialize)]
struct MovedItem {
    id: String,
    revision: u64,
}

#[derive(Serialize)]
pub(crate) struct Removed {
    id: String,
    moved: Vec<MovedItem>,
}

pub(crate) fn preview(s: &Snapshot, id: &str) -> Result<Preview> {
    let definition = s.definitions.get(id).context("种类不存在")?;
    let mut result = Preview {
        id: id.to_owned(),
        name: definition.name.clone(),
        revision: definition.revision,
        item_revisions: BTreeMap::new(),
        material_count: 0,
        list_count: 0,
        value_field_count: 0,
        blockers: Vec::new(),
    };
    for item in s.items.values() {
        if item.definition_id == id {
            result.item_revisions.insert(item.id.clone(), item.revision);
            match item.kind {
                RecordKind::Material => result.material_count += 1,
                RecordKind::List => result.list_count += 1,
            }
            result.value_field_count += item
                .values
                .values()
                .filter(|cells| !cells.is_empty())
                .count();
        }
        for field in &item.own_fields {
            if field.attribute.id.is_empty()
                && field.attribute.kind == "reference"
                && field.attribute.target == id
            {
                result.blockers.push(Blocker {
                    kind: "own_field",
                    id: item.id.clone(),
                    name: format!("{} · {}", item.name, field.name),
                });
            }
        }
    }
    for attr in s
        .attributes
        .values()
        .filter(|a| a.kind == "reference" && a.target == id)
    {
        result.blockers.push(Blocker {
            kind: "attribute",
            id: attr.id.clone(),
            name: attr.name.clone(),
        });
    }
    for draft in s.drafts.values().filter(|d| d.definition_id == id) {
        let label = definition
            .fields
            .iter()
            .find(|field| field.binding_id == draft.source)
            .map(|field| field.display_name(&s.attributes[&field.attribute_id]))
            .unwrap_or(&draft.source);
        result.blockers.push(Blocker {
            kind: "draft",
            id: draft.id.clone(),
            name: format!("{} · {}整理草稿", definition.name, label),
        });
    }
    Ok(result)
}

pub(crate) fn remove(store: &Store, request: Remove) -> Result<Removed> {
    store.mutate(|s| {
        let plan = preview(s, &request.id)?;
        revision(request.revision, plan.revision)?;
        if let Some(blocker) = plan.blockers.first() {
            anyhow::bail!(
                "{} 仍依赖此种类（{}）。请先处理依赖，完整清单可在移除预览中查看。",
                blocker.name,
                blocker.id
            );
        }
        match request.mode {
            Mode::IfEmpty => ensure!(
                plan.item_revisions.is_empty(),
                "种类内还有记录，请先迁空或选择全部移至未分类"
            ),
            Mode::MoveToUnclassified => {
                let expected = request
                    .item_revisions
                    .as_ref()
                    .context("请提交移除预览中的记录修订号")?;
                ensure!(expected == &plan.item_revisions, Conflict);
            }
        }
        let definition = s.definitions.remove(&request.id).context("种类不存在")?;
        let mut moved = Vec::new();
        for id in plan.item_revisions.into_keys() {
            let item = s.items.get_mut(&id).context("待迁移记录不存在")?;
            let mut ids: BTreeSet<String> = item.own_fields.iter().map(|f| f.id.clone()).collect();
            for binding in &definition.fields {
                let Some(values) = item
                    .values
                    .remove(&binding.binding_id)
                    .filter(|v| !v.is_empty())
                else {
                    continue;
                };
                let attribute = &s.attributes[&binding.attribute_id];
                let mut own_id = binding.binding_id.clone();
                // Own-field IDs are unique per record; a pre-existing local
                // field may already use the historical binding's ID.
                while !ids.insert(own_id.clone()) {
                    own_id = uuid::Uuid::new_v4().to_string();
                }
                item.own_fields.push(OwnField {
                    id: own_id,
                    name: binding.display_name(attribute).to_owned(),
                    attribute: attribute.clone(),
                    values,
                });
            }
            item.definition_id.clear();
            item.revision += 1;
            moved.push(MovedItem {
                id,
                revision: item.revision,
            });
        }
        Ok(Removed {
            id: request.id,
            moved,
        })
    })
}

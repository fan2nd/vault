use crate::model::{revision, Cell, Snapshot};
use crate::store::Store;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub revision: u64,
    pub definition_id: String,
    pub definition_revision: u64,
    pub source: String,
    pub rows: BTreeMap<String, Row>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub revision: u64,
    // One list per original cell. Empty lists await a decision.
    pub targets: Vec<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftVersion {
    pub id: String,
    pub revision: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub id: String,
    pub revision: u64,
    pub items: BTreeSet<String>,
}

#[derive(Serialize)]
pub(crate) struct BatchResult {
    id: String,
    pub applied: usize,
    item_revisions: BTreeMap<String, u64>,
    draft_revision: Option<u64>,
}

impl Store {
    pub fn save_draft(&self, draft: Draft) -> Result<Draft> {
        self.mutate(|s| s.save_draft(draft))
    }

    pub fn discard_draft(&self, version: DraftVersion) -> Result<()> {
        self.mutate(|s| {
            revision(
                version.revision,
                s.drafts.get(&version.id).context("草稿不存在")?.revision,
            )?;
            s.drafts.remove(&version.id);
            Ok(())
        })
    }

    pub fn apply_batch(&self, batch: Batch) -> Result<usize> {
        Ok(self.apply_batch_details(batch)?.applied)
    }

    pub(crate) fn apply_batch_details(&self, batch: Batch) -> Result<BatchResult> {
        self.mutate(|s| {
            ensure!(!batch.items.is_empty(), "请选择本次提交的记录");
            let mut draft = s
                .drafts
                .remove(&batch.id)
                .context("草稿不存在，请刷新列表")?;
            revision(batch.revision, draft.revision)?;
            let d = s
                .definitions
                .get(&draft.definition_id)
                .context("种类不存在")?;
            revision(draft.definition_revision, d.revision)?;
            let mut item_revisions = BTreeMap::new();
            for id in &batch.items {
                let row = draft.rows.remove(id).context("所选记录已不在草稿中")?;
                move_row(s, &draft, id, &row).with_context(|| {
                    format!(
                        "整理失败：{}",
                        s.items.get(id).map_or(id.as_str(), |i| &i.name)
                    )
                })?;
                item_revisions.insert(id.clone(), s.items[id].revision);
            }
            let draft_revision = if draft.rows.is_empty() {
                None
            } else {
                draft.revision += 1;
                let revision = draft.revision;
                s.drafts.insert(draft.id.clone(), draft);
                Some(revision)
            };
            Ok(BatchResult {
                id: batch.id,
                applied: item_revisions.len(),
                item_revisions,
                draft_revision,
            })
        })
    }
}

fn move_row(s: &mut Snapshot, draft: &Draft, id: &str, row: &Row) -> Result<()> {
    let d = &s.definitions[&draft.definition_id];
    let source = d
        .fields
        .iter()
        .find(|f| f.binding_id == draft.source)
        .context("来源字段已移除")?;
    ensure!(
        source.retired || !source.required,
        "请先将来源字段改为可选或停用"
    );
    let attribute = &s.attributes[&source.attribute_id];
    let item = s.items.get_mut(id).context("记录不存在")?;
    revision(row.revision, item.revision)?;
    ensure!(item.definition_id == d.id, "种类已改变");
    let cells = item.values.get(&draft.source).context("来源字段没有值")?;
    ensure!(
        !cells.is_empty() && cells.len() == row.targets.len(),
        "来源值与预览不一致"
    );
    let mut additions: BTreeMap<String, Vec<Cell>> = BTreeMap::new();
    for (cell, targets) in cells.iter().zip(&row.targets) {
        ensure!(!targets.is_empty(), "有原值尚未指定去向");
        let mut unique = BTreeSet::new();
        for target in targets {
            ensure!(
                target != &draft.source && unique.insert(target),
                "目标字段不能是来源或重复"
            );
            let f = d
                .fields
                .iter()
                .find(|f| f.binding_id == *target && !f.retired)
                .context("目标字段无效或已停用")?;
            let a = &s.attributes[&f.attribute_id];
            ensure!(
                a.kind == attribute.kind && a.unit == attribute.unit,
                "类型或单位不同，无法直接迁移"
            );
            additions
                .entry(target.clone())
                .or_default()
                .push(cell.clone());
        }
    }
    for (target, values) in additions {
        let f = d.fields.iter().find(|f| f.binding_id == target).unwrap();
        let existing = item.values.entry(target).or_default();
        if s.attributes[&f.attribute_id].multiple {
            existing.extend(values);
        } else {
            ensure!(
                values.len() == 1 && (existing.is_empty() || *existing == values),
                "目标单值冲突，请调整去向或先核对现有值"
            );
            *existing = values;
        }
    }
    item.values.remove(&draft.source);
    item.revision += 1;
    Ok(())
}

impl Snapshot {
    pub(crate) fn save_draft(&mut self, mut draft: Draft) -> Result<Draft> {
        if draft.id.is_empty() {
            revision(draft.revision, 0)?;
            draft.id = uuid::Uuid::new_v4().to_string();
        } else {
            let old = self.drafts.get(&draft.id).context("整理草稿不存在")?;
            revision(draft.revision, old.revision)?;
            ensure!(
                draft.definition_id == old.definition_id && draft.source == old.source,
                "草稿来源已改变"
            );
        }
        let d = self
            .definitions
            .get(&draft.definition_id)
            .context("种类不存在")?;
        ensure!(
            d.fields.iter().any(|f| f.binding_id == draft.source),
            "来源字段不存在"
        );
        ensure!(!draft.rows.is_empty(), "没有待整理的记录");
        for (id, row) in &draft.rows {
            let item = self.items.get(id).context("记录不存在")?;
            ensure!(item.definition_id == d.id, "记录种类不匹配");
            if row.revision == item.revision {
                ensure!(
                    item.values
                        .get(&draft.source)
                        .is_some_and(|v| !v.is_empty() && v.len() == row.targets.len()),
                    "来源值与草稿不一致"
                );
            }
            for targets in &row.targets {
                let distinct: BTreeSet<_> = targets.iter().collect();
                ensure!(
                    distinct.len() == targets.len() && !distinct.contains(&draft.source),
                    "去向不能重复或指向原字段"
                );
                if draft.definition_revision == d.revision {
                    ensure!(
                        distinct
                            .iter()
                            .all(|id| d.fields.iter().any(|f| &f.binding_id == *id && !f.retired)),
                        "目标字段无效或已停用"
                    );
                }
            }
        }
        draft.revision += 1;
        self.drafts.insert(draft.id.clone(), draft.clone());
        Ok(draft)
    }
}

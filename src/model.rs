use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Reusable property definition. A category stores only a Binding to this ID.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Attribute {
    #[serde(default)]
    pub status: AttributeStatus,
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub multiple: bool,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub revision: u64,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AttributeStatus {
    #[default]
    Active,
    Retired,
    Trashed,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    #[serde(default)]
    pub retired: bool,
    #[serde(default)]
    pub binding_id: String,
    #[serde(default)]
    pub label: String,
    pub attribute_id: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default = "yes")]
    pub visible: bool,
}
impl Binding {
    pub fn display_name<'a>(&'a self, attribute: &'a Attribute) -> &'a str {
        if self.label.is_empty() {
            &attribute.name
        } else {
            &self.label
        }
    }
}
fn yes() -> bool {
    true
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub fields: Vec<Binding>,
    #[serde(default)]
    pub revision: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub value: Value,
    #[serde(default)]
    pub role: String,
}
/// A field specific to one record. A non-empty attribute ID refers to the
/// attribute library; the local name still describes its role on this record.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct OwnField {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub attribute: Attribute,
    #[serde(default)]
    pub values: Vec<Cell>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldScope {
    Category,
    Public,
    Own,
}

pub struct ItemField<'a> {
    pub scope: FieldScope,
    pub id: &'a str,
    pub attribute: &'a Attribute,
    pub label: &'a str,
    pub cells: &'a [Cell],
    pub retired: bool,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RecordKind {
    Material,
    List,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Item {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub definition_id: String,
    pub kind: RecordKind,
    #[serde(default)]
    pub model: String,
    #[serde(default = "default_unit")]
    pub unit: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub container: bool,
    #[serde(default)]
    pub values: BTreeMap<String, Vec<Cell>>,
    #[serde(default)]
    pub own_fields: Vec<OwnField>,
    #[serde(default)]
    pub public_values: BTreeMap<String, Vec<Cell>>,
    #[serde(default)]
    pub references: Vec<String>,
    #[serde(default)]
    pub quantities: BTreeMap<String, u64>,
    #[serde(default)]
    pub revision: u64,
}
fn default_unit() -> String {
    "个".into()
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Place {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub revision: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FileRecord {
    pub id: String,
    pub title: String,
    pub original_name: String,
    pub relative_path: String,
    pub size: u64,
    pub sha256: String,
    pub created_at: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    pub owner_id: String,
    pub file_id: String,
    #[serde(default)]
    pub purpose: String,
    #[serde(default)]
    pub revision: u64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    #[serde(default)]
    pub public_fields: BTreeMap<String, bool>,
    pub drafts: BTreeMap<String, crate::organize::Draft>,
    pub files: BTreeMap<String, FileRecord>,
    pub attachments: BTreeMap<String, Attachment>,
    pub attributes: BTreeMap<String, Attribute>,
    pub definitions: BTreeMap<String, Definition>,
    pub items: BTreeMap<String, Item>,
    pub places: BTreeMap<String, Place>,
}
#[derive(Debug)]
pub struct Conflict;
impl std::fmt::Display for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "数据已被其他操作更新，请重新读取后保存；当前输入已保留")
    }
}
impl std::error::Error for Conflict {}
pub fn revision(expected: u64, actual: u64) -> Result<()> {
    if expected != actual {
        return Err(Conflict.into());
    }
    Ok(())
}
fn short(value: &str, label: &str, max: usize) -> Result<()> {
    ensure!(
        !value.trim().is_empty() && value.chars().count() <= max,
        "{label}不能为空或超过 {max} 字"
    );
    ensure!(
        !value.chars().any(|c| c.is_control()),
        "{label}包含无效字符"
    );
    Ok(())
}
fn id(value: &str) -> Result<()> {
    uuid::Uuid::parse_str(value)?;
    Ok(())
}
impl Attribute {
    fn validate_definition(&self, snapshot: &Snapshot) -> Result<BTreeSet<&str>> {
        let mut options = BTreeSet::new();
        short(&self.name, "属性名称", 80)?;
        ensure!(
            [
                "text",
                "number",
                "range",
                "boolean",
                "date",
                "option",
                "url",
                "reference",
                "file"
            ]
            .contains(&self.kind.as_str()),
            "属性类型无效"
        );
        ensure!(self.unit.len() <= 50, "单位过长");
        if self.kind == "reference" {
            ensure!(
                self.target == "*" || snapshot.definitions.contains_key(&self.target),
                "引用来源不存在"
            );
        }
        if self.kind == "option" {
            ensure!(!self.options.is_empty(), "请至少填写一个枚举候选值");

            for o in &self.options {
                short(o, "选项", 100)?;
                ensure!(options.insert(o.as_str()), "选项重复");
            }
        }
        Ok(options)
    }
    fn validate_values(
        &self,
        cells: &[Cell],
        snapshot: &Snapshot,
        options: &BTreeSet<&str>,
    ) -> Result<()> {
        ensure!(
            (self.kind == "option" || cells.len() <= 100) && (self.multiple || cells.len() <= 1),
            "属性 {} 不允许此数量的值",
            self.name
        );
        for cell in cells {
            self.validate_cell(cell, snapshot, options)?;
        }
        Ok(())
    }
    fn validate_cell(&self, cell: &Cell, s: &Snapshot, options: &BTreeSet<&str>) -> Result<()> {
        ensure!(cell.role.chars().count() <= 100, "关联说明最多 100 字");
        ensure!(
            self.kind == "reference" || cell.role.is_empty(),
            "只有引用值可填写关联说明"
        );
        let v = &cell.value;
        match self.kind.as_str() {
            "text" => ensure!(
                v.as_str()
                    .is_some_and(|v| !v.trim().is_empty() && v.chars().count() <= 2000),
                "{} 应为非空文本",
                self.name
            ),
            "number" => ensure!(
                v.as_f64().is_some_and(f64::is_finite),
                "{} 应为有限数值",
                self.name
            ),
            "range" => {
                let obj = v.as_object().context("数值范围应为 min/max 对象")?;
                ensure!(
                    !obj.is_empty() && obj.keys().all(|k| k == "min" || k == "max"),
                    "范围只能包含 min、max，至少一个边界"
                );
                for n in obj.values() {
                    ensure!(
                        n.as_f64().is_some_and(f64::is_finite),
                        "范围边界应为有限数值"
                    );
                }
                if let (Some(min), Some(max)) = (v["min"].as_f64(), v["max"].as_f64()) {
                    ensure!(min <= max, "范围下限不能大于上限");
                }
            }
            "boolean" => ensure!(v.is_boolean(), "{} 应为布尔值", self.name),
            "date" => {
                let raw = v.as_str().unwrap_or("");
                let date =
                    chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d").context("日期无效")?;
                ensure!(
                    date.format("%Y-%m-%d").to_string() == raw,
                    "日期格式应为 YYYY-MM-DD"
                );
            }
            "option" => ensure!(
                v.as_str().is_some_and(|v| options.contains(v)),
                "{} 选项不存在",
                self.name
            ),
            "url" => {
                let raw = v.as_str().context("链接应为文本")?;
                ensure!(raw.len() <= 2000, "链接过长");
                let u = url::Url::parse(raw).context("链接无效")?;
                ensure!(
                    ["http", "https"].contains(&u.scheme())
                        && u.host_str().is_some()
                        && u.username().is_empty()
                        && u.password().is_none(),
                    "链接需为不带凭据的 HTTP(S) 地址"
                );
            }
            "file" => ensure!(
                s.files.contains_key(v.as_str().unwrap_or("")),
                "文件引用不存在"
            ),
            "reference" => {
                let target = s
                    .items
                    .get(v.as_str().unwrap_or(""))
                    .with_context(|| format!("{} 引用对象不存在", self.name))?;
                ensure!(
                    self.target == "*" || target.definition_id == self.target,
                    "{} 引用来源不匹配",
                    self.name
                );
            }
            _ => bail!("属性类型无效"),
        }
        Ok(())
    }
}
impl Snapshot {
    /// Resolve fields against their owning definition. Unclassified records
    /// have no category fields; their public and local fields remain available.
    pub fn item_fields<'a>(&'a self, item: &'a Item) -> Vec<ItemField<'a>> {
        let mut fields = Vec::new();
        if let Some(definition) = self.definitions.get(&item.definition_id) {
            for binding in &definition.fields {
                let attribute = &self.attributes[&binding.attribute_id];
                fields.push(ItemField {
                    scope: FieldScope::Category,
                    id: &binding.binding_id,
                    label: binding.display_name(attribute),
                    attribute,
                    cells: item
                        .values
                        .get(&binding.binding_id)
                        .map_or(&[], Vec::as_slice),
                    retired: binding.retired,
                });
            }
        }
        if item.kind == RecordKind::Material {
            for id in self.public_fields.keys() {
                let attribute = &self.attributes[id];
                fields.push(ItemField {
                    scope: FieldScope::Public,
                    id,
                    label: &attribute.name,
                    attribute,
                    cells: item.public_values.get(id).map_or(&[], Vec::as_slice),
                    retired: false,
                });
            }
        }
        for field in &item.own_fields {
            let attribute = self
                .attributes
                .get(&field.attribute.id)
                .unwrap_or(&field.attribute);
            fields.push(ItemField {
                scope: FieldScope::Own,
                id: &field.id,
                label: &field.name,
                attribute,
                cells: &field.values,
                retired: false,
            });
        }
        fields
    }

    fn reference_targets<'a>(&'a self, item: &'a Item) -> BTreeMap<&'a str, &'a str> {
        let mut targets = BTreeMap::new();
        for field in self.item_fields(item) {
            if field.attribute.kind == "reference" {
                for target in field.cells.iter().filter_map(|cell| cell.value.as_str()) {
                    targets.entry(target).or_insert(field.label);
                }
            }
        }
        for id in &item.references {
            targets.entry(id.as_str()).or_insert("资料引用");
        }
        targets
    }

    /// Called after structural validation, with the writer lock held. Evaluate
    /// changes against the final graph, allowing existing cycles to be repaired.
    pub fn validate_new_references(&self, old: &Snapshot) -> Result<()> {
        let schema_unchanged =
            self.attributes == old.attributes && self.definitions == old.definitions;
        let mut graph = None;
        for item in self.items.values() {
            let previous = old.items.get(&item.id);
            if schema_unchanged
                && previous.is_some_and(|p| {
                    p.values == item.values
                        && p.definition_id == item.definition_id
                        && p.own_fields == item.own_fields
                        && p.public_values == item.public_values
                        && p.references == item.references
                })
            {
                continue;
            }
            let previous_targets = previous
                .map(|p| old.reference_targets(p))
                .unwrap_or_default();
            let targets = self.reference_targets(item);
            let mut added = targets
                .keys()
                .copied()
                .filter(|t| !previous_targets.contains_key(t))
                .peekable();
            if added.peek().is_none() {
                continue;
            }
            let graph = graph.get_or_insert_with(|| ReferenceGraph::new(self));
            if let Some(path) = graph.cycle_through_added(&item.id, added) {
                bail!("对象引用成环：{}", graph.describe(&path));
            }
        }
        Ok(())
    }

    pub fn reference_cycles(&self) -> Vec<ReferenceCycle<'_>> {
        ReferenceGraph::new(self).cycles()
    }

    pub fn validate(&self) -> Result<()> {
        let mut enum_options = BTreeMap::new();
        for (k, a) in &self.attributes {
            ensure!(k == &a.id, "属性主键不一致");
            id(k)?;
            enum_options.insert(k.as_str(), a.validate_definition(self)?);
        }
        for field in self.public_fields.keys() {
            ensure!(
                self.attributes
                    .get(field)
                    .is_some_and(|a| a.status != AttributeStatus::Trashed),
                "公共字段的来源属性不存在或已在回收站"
            );
        }
        let mut paths = BTreeSet::new();
        for (k, f) in &self.files {
            ensure!(k == &f.id, "文件主键不一致");
            id(k)?;
            short(&f.title, "资料名称", 120)?;
            ensure!(f.original_name.chars().count() <= 255, "原文件名过长");
            ensure!(
                f.sha256.len() == 64 && f.sha256.bytes().all(|c| c.is_ascii_hexdigit()),
                "文件校验和无效"
            );
            crate::files::validate_relative(&f.relative_path)?;
            ensure!(paths.insert(&f.relative_path), "文件存储路径重复");
        }
        for (k, a) in &self.attachments {
            ensure!(
                k == &format!("{}/{}", a.owner_id, a.file_id),
                "附件关联主键不一致"
            );
            ensure!(
                self.items.contains_key(&a.owner_id) && self.files.contains_key(&a.file_id),
                "附件关联对象不存在"
            );
            ensure!(a.purpose.chars().count() <= 100, "文件用途过长");
        }
        for (k, d) in &self.definitions {
            ensure!(k == &d.id, "种类主键不一致");
            id(k)?;
            short(&d.name, "种类名称", 100)?;
            ensure!(d.fields.len() <= 100, "每个种类最多 100 个属性");
            let mut seen = BTreeSet::new();
            for b in &d.fields {
                ensure!(
                    self.attributes
                        .get(&b.attribute_id)
                        .is_some_and(|a| a.status != AttributeStatus::Trashed),
                    "选用的属性不存在"
                );
                id(&b.binding_id)?;
                ensure!(seen.insert(&b.binding_id), "同一种类中的字段编号重复");
            }
        }
        let mut place_names = BTreeSet::new();
        for (k, p) in &self.places {
            ensure!(k == &p.id, "位置主键不一致");
            id(k)?;
            short(&p.name, "位置名称", 100)?;
            ensure!(
                place_names.insert((p.parent_id.clone(), p.name.trim().to_owned())),
                "该父级下已有同名位置"
            );
            let mut ancestors = BTreeSet::new();
            ancestors.insert(p.id.as_str());
            let mut parent = p.parent_id.as_deref();
            while let Some(k) = parent {
                ensure!(ancestors.insert(k), "父位置不能是自身或后代");
                parent = self
                    .places
                    .get(k)
                    .context("父位置不存在")?
                    .parent_id
                    .as_deref();
            }
            if let Some(model) = &p.model_id {
                ensure!(
                    self.items.get(model).is_some_and(|i| i.container),
                    "关联型号不是收纳容器物料"
                );
            }
        }
        for (k, item) in &self.items {
            ensure!(k == &item.id, "条目主键不一致");
            id(k)?;
            short(&item.name, "条目名称", 200)?;
            short(&item.unit, "单位", 30)?;
            ensure!(
                item.model.chars().count() <= 200 && item.notes.chars().count() <= 2000,
                "型号或备注过长"
            );
            let d = self.definitions.get(&item.definition_id);
            ensure!(
                item.definition_id.is_empty() || d.is_some(),
                "所属种类不存在"
            );
            ensure!(
                item.kind == RecordKind::Material
                    || (!item.container && item.quantities.is_empty()),
                "资料对象不能记录库存或作为容器型号"
            );
            ensure!(
                !item.container || item.quantities.is_empty(),
                "容器型号数量由具体实例汇总"
            );
            for (loc, qty) in &item.quantities {
                ensure!(self.places.contains_key(loc), "存放位置不存在");
                ensure!(*qty <= 1_000_000_000, "单个位置数量超过上限");
            }
            for (key, cells) in &item.values {
                let binding = d
                    .and_then(|d| d.fields.iter().find(|b| &b.binding_id == key))
                    .context("条目含有种类未选用的字段")?;
                let a = &self.attributes[&binding.attribute_id];
                a.validate_values(cells, self, &enum_options[binding.attribute_id.as_str()])?;
            }
            let mut ids = BTreeSet::new();
            for f in &item.own_fields {
                id(&f.id)?;
                ensure!(ids.insert(&f.id), "本条属性编号重复");
                short(&f.name, "本条属性名称", 100)?;
                if f.attribute.id.is_empty() {
                    let opts = f.attribute.validate_definition(self)?;
                    f.attribute.validate_values(&f.values, self, &opts)?;
                } else {
                    let a = self
                        .attributes
                        .get(&f.attribute.id)
                        .filter(|a| a.status != AttributeStatus::Trashed)
                        .context("本条属性的来源不存在或已在回收站")?;
                    a.validate_values(&f.values, self, &enum_options[a.id.as_str()])?;
                }
            }
            ensure!(
                item.kind == RecordKind::Material
                    || (item.public_values.is_empty() && item.references.is_empty()),
                "物料公共字段和资料引用仅用于物料"
            );
            for (id, cells) in &item.public_values {
                ensure!(
                    self.public_fields.contains_key(id),
                    "物料含有未设置的公共属性"
                );
                let a = &self.attributes[id];
                a.validate_values(cells, self, &enum_options[id.as_str()])?;
            }
            let mut referenced = BTreeSet::new();
            for target in &item.references {
                ensure!(
                    self.items
                        .get(target)
                        .is_some_and(|i| i.kind == RecordKind::List),
                    "通用资料引用必须选择已有基础资料"
                );
                ensure!(referenced.insert(target), "资料引用重复");
            }
            for b in d.into_iter().flat_map(|d| &d.fields) {
                if b.required && !b.retired {
                    ensure!(
                        item.values
                            .get(&b.binding_id)
                            .is_some_and(|v| !v.is_empty()),
                        "请填写 {}",
                        b.display_name(&self.attributes[&b.attribute_id])
                    );
                }
            }
        }
        Ok(())
    }
    pub fn total(&self, item: &Item) -> u64 {
        if item.container {
            self.places
                .values()
                .filter(|p| p.model_id.as_deref() == Some(&item.id))
                .count() as u64
        } else {
            item.quantities.values().sum()
        }
    }
    pub fn place_path(&self, id: &str) -> String {
        let mut parts = Vec::new();
        let mut next = Some(id);
        let mut seen = BTreeSet::new();
        while let Some(k) = next {
            if !seen.insert(k) {
                break;
            }
            let Some(p) = self.places.get(k) else { break };
            parts.push(p.name.as_str());
            next = p.parent_id.as_deref()
        }
        parts.reverse();
        parts.join(" / ")
    }
}

#[derive(Serialize)]
pub struct ReferenceCycle<'a> {
    pub path: Vec<&'a str>,
    pub description: String,
}

struct ReferenceGraph<'a> {
    snapshot: &'a Snapshot,
    edges: BTreeMap<&'a str, BTreeMap<&'a str, &'a str>>,
}

impl<'a> ReferenceGraph<'a> {
    fn new(snapshot: &'a Snapshot) -> Self {
        let edges = snapshot
            .items
            .values()
            .map(|item| (item.id.as_str(), snapshot.reference_targets(item)))
            .collect();
        Self { snapshot, edges }
    }

    fn describe(&self, path: &[&str]) -> String {
        let mut text = self.snapshot.items[path[0]].name.clone();
        for edge in path.windows(2) {
            let (source, target) = (edge[0], edge[1]);
            text.push_str(&format!(
                " —{}→ {}",
                self.edges[source][target], self.snapshot.items[target].name
            ));
        }
        text
    }

    // Start from all newly added targets at once. A route back to the
    // edited source is a witness, even if part of the old graph was cyclic.
    fn cycle_through_added(
        &self,
        source: &'a str,
        targets: impl Iterator<Item = &'a str>,
    ) -> Option<Vec<&'a str>> {
        let mut via = BTreeMap::new();
        let mut queue = VecDeque::new();
        for target in targets {
            via.insert(target, source);
            queue.push_back(target);
        }
        while let Some(node) = queue.pop_front() {
            if node == source {
                let mut path = vec![source];
                let mut previous = via[source];
                while previous != source {
                    path.push(previous);
                    previous = via[previous];
                }
                path.push(source);
                path.reverse();
                return Some(path);
            }
            for &target in self.edges[node].keys() {
                if let std::collections::btree_map::Entry::Vacant(entry) = via.entry(target) {
                    entry.insert(node);
                    queue.push_back(target);
                }
            }
        }
        None
    }

    /// Iterative DFS reports a repairable path for every back edge, including
    /// disconnected cycles. No stack recursion or enumeration of simple paths.
    fn cycles(&self) -> Vec<ReferenceCycle<'a>> {
        let mut finished = BTreeSet::new();
        let mut active = BTreeMap::new();
        let mut cycles = Vec::new();
        for &root in self.edges.keys() {
            if finished.contains(root) {
                continue;
            }
            let mut path = vec![root];
            let mut stack = vec![self.edges[root].keys()];
            active.insert(root, 0);
            while let Some(children) = stack.last_mut() {
                if let Some(&child) = children.next() {
                    if let Some(&index) = active.get(child) {
                        let mut cycle = path[index..].to_vec();
                        cycle.push(child);
                        cycles.push(ReferenceCycle {
                            description: self.describe(&cycle),
                            path: cycle,
                        });
                    } else if !finished.contains(child) {
                        active.insert(child, path.len());
                        path.push(child);
                        stack.push(self.edges[child].keys());
                    }
                } else {
                    let node = path.pop().unwrap();
                    active.remove(node);
                    finished.insert(node);
                    stack.pop();
                }
            }
        }
        cycles
    }
}

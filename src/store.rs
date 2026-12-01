use crate::model::{
    revision, Attachment, Attribute, Binding, Cell, Conflict, Definition, FileRecord, Item,
    OwnField, Place, Snapshot,
};
use anyhow::{ensure, Context, Result};
use redb::{Database, ReadTransaction, ReadableTable, TableDefinition, TableError, TableHandle};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
pub(crate) const SCHEMA_VERSION: u64 = 1;
const COMPATIBLE_LEGACY_SCHEMA: u64 = 6;
const DRAFTS: TableDefinition<&str, &str> = TableDefinition::new("organization_drafts");
const ATTRIBUTES: TableDefinition<&str, &str> = TableDefinition::new("attributes");
const KINDS: TableDefinition<&str, &str> = TableDefinition::new("kinds");
const RECORDS: TableDefinition<&str, &str> = TableDefinition::new("records");
const PLACES: TableDefinition<&str, &str> = TableDefinition::new("places");
const BINDINGS: TableDefinition<(&str, &str), &str> = TableDefinition::new("kind_attributes");
const MEMBERSHIPS: TableDefinition<(&str, &str), ()> = TableDefinition::new("record_categories");
const KIND_VALUES: TableDefinition<(&str, &str, &str), &str> = TableDefinition::new("kind_values");
const PUBLIC_FIELDS: TableDefinition<&str, &str> = TableDefinition::new("public_fields");
const PUBLIC_VALUES: TableDefinition<(&str, &str), &str> = TableDefinition::new("public_values");
const OWN_FIELDS: TableDefinition<&str, &str> = TableDefinition::new("record_own_fields");
const REFERENCES: TableDefinition<&str, &str> = TableDefinition::new("record_references");
const STOCK: TableDefinition<(&str, &str), &str> = TableDefinition::new("stock");
const FILES: TableDefinition<&str, &str> = TableDefinition::new("files");
const ATTACHMENTS: TableDefinition<(&str, &str), &str> = TableDefinition::new("attachments");
// Schema 6 first used this journal for classification. Other commands share
// its original UUID, digest and result encoding to preserve existing receipts.
const REQUEST_RECEIPTS: TableDefinition<&str, &str> =
    TableDefinition::new("classification_receipts");
const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
pub struct Store {
    db: Database,
}
fn read<T: DeserializeOwned>(
    tx: &ReadTransaction,
    table: TableDefinition<&str, &str>,
) -> Result<BTreeMap<String, T>> {
    let mut rows = BTreeMap::new();
    for r in tx.open_table(table)?.iter()? {
        let (k, v) = r?;
        rows.insert(k.value().to_owned(), serde_json::from_str(v.value())?);
    }
    Ok(rows)
}
type Pairs = BTreeMap<(String, String), Value>;
fn pairs(tx: &ReadTransaction, table: TableDefinition<(&str, &str), &str>) -> Result<Pairs> {
    let mut rows = BTreeMap::new();
    for r in tx.open_table(table)?.iter()? {
        let (k, v) = r?;
        let (a, b) = k.value();
        rows.insert(
            (a.to_owned(), b.to_owned()),
            serde_json::from_str(v.value())?,
        );
    }
    Ok(rows)
}
fn write_rows<T: Serialize + PartialEq>(
    tx: &redb::WriteTransaction,
    def: TableDefinition<&str, &str>,
    old: &BTreeMap<String, T>,
    new: &BTreeMap<String, T>,
) -> Result<()> {
    let mut t = tx.open_table(def)?;
    for (k, v) in new {
        if old.get(k) != Some(v) {
            t.insert(k.as_str(), serde_json::to_string(v)?.as_str())?;
        }
    }
    for k in old.keys() {
        if !new.contains_key(k) {
            t.remove(k.as_str())?;
        }
    }
    Ok(())
}
fn write_pairs(
    tx: &redb::WriteTransaction,
    def: TableDefinition<(&str, &str), &str>,
    old: &Pairs,
    new: &Pairs,
) -> Result<()> {
    let mut t = tx.open_table(def)?;
    for ((a, b), v) in new {
        if old.get(&(a.clone(), b.clone())) != Some(v) {
            t.insert((a.as_str(), b.as_str()), serde_json::to_string(v)?.as_str())?;
        }
    }
    for (a, b) in old.keys() {
        if !new.contains_key(&(a.clone(), b.clone())) {
            t.remove((a.as_str(), b.as_str()))?;
        }
    }
    Ok(())
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
enum StoredAttribute {
    Library(String),
    Local(Attribute),
}

#[derive(Serialize, Deserialize, PartialEq)]
struct StoredOwnField {
    id: String,
    name: String,
    attribute: StoredAttribute,
    values: Vec<Cell>,
}

/// API aggregates are projected into normalized rows; no copies of library attributes in items.
#[derive(Default)]
struct Rows {
    kind_heads: BTreeMap<String, Value>,
    item_heads: BTreeMap<String, Value>,
    bindings: Pairs,
    memberships: BTreeSet<(String, String)>,
    kind_values: BTreeMap<(String, String, String), Vec<Cell>>,
    public_values: Pairs,
    own_fields: BTreeMap<String, Vec<StoredOwnField>>,
    references: BTreeMap<String, Vec<String>>,
    stock: Pairs,
}
impl Rows {
    fn from_snapshot(s: &Snapshot) -> Result<Self> {
        let mut r = Self::default();
        for (k, d) in &s.definitions {
            let mut head = serde_json::to_value(d)?;
            head.as_object_mut().unwrap().remove("fields");
            r.kind_heads.insert(k.clone(), head);
            for (position, b) in d.fields.iter().enumerate() {
                r.bindings.insert(
                    (k.clone(), b.binding_id.clone()),
                    json!({"retired":b.retired,"attribute_id":b.attribute_id,"label":b.label,"required":b.required,"visible":b.visible,"position":position}),
                );
            }
        }
        for (k, i) in &s.items {
            let mut head = serde_json::to_value(i)?;
            let object = head.as_object_mut().unwrap();
            for column in [
                "definition_id",
                "values",
                "quantities",
                "own_fields",
                "public_values",
                "references",
            ] {
                object.remove(column);
            }
            r.item_heads.insert(k.clone(), head);
            if !i.definition_id.is_empty() {
                r.memberships.insert((k.clone(), i.definition_id.clone()));
            }
            for (a, v) in &i.values {
                r.kind_values
                    .insert((k.clone(), i.definition_id.clone(), a.clone()), v.clone());
            }
            for (id, cells) in &i.public_values {
                r.public_values
                    .insert((k.clone(), id.clone()), json!(cells));
            }
            if !i.own_fields.is_empty() {
                let fields = i
                    .own_fields
                    .iter()
                    .map(|field| StoredOwnField {
                        id: field.id.clone(),
                        name: field.name.clone(),
                        attribute: if field.attribute.id.is_empty() {
                            StoredAttribute::Local(field.attribute.clone())
                        } else {
                            StoredAttribute::Library(field.attribute.id.clone())
                        },
                        values: field.values.clone(),
                    })
                    .collect();
                r.own_fields.insert(k.clone(), fields);
            }
            if !i.references.is_empty() {
                r.references.insert(k.clone(), i.references.clone());
            }
            for (p, q) in &i.quantities {
                r.stock.insert((k.clone(), p.clone()), json!(q));
            }
        }
        Ok(r)
    }
}
fn persist(tx: &redb::WriteTransaction, old: &Snapshot, new: &Snapshot) -> Result<()> {
    let a = Rows::from_snapshot(old)?;
    let b = Rows::from_snapshot(new)?;
    write_rows(tx, DRAFTS, &old.drafts, &new.drafts)?;
    write_rows(tx, FILES, &old.files, &new.files)?;
    let old_links = old
        .attachments
        .values()
        .map(|a| ((a.owner_id.clone(), a.file_id.clone()), json!(a)))
        .collect();
    let new_links = new
        .attachments
        .values()
        .map(|a| ((a.owner_id.clone(), a.file_id.clone()), json!(a)))
        .collect();
    write_pairs(tx, ATTACHMENTS, &old_links, &new_links)?;
    write_rows(tx, ATTRIBUTES, &old.attributes, &new.attributes)?;
    write_rows(tx, KINDS, &a.kind_heads, &b.kind_heads)?;
    write_rows(tx, RECORDS, &a.item_heads, &b.item_heads)?;
    write_rows(tx, PLACES, &old.places, &new.places)?;
    write_pairs(tx, BINDINGS, &a.bindings, &b.bindings)?;
    write_rows(tx, PUBLIC_FIELDS, &old.public_fields, &new.public_fields)?;
    write_rows(tx, OWN_FIELDS, &a.own_fields, &b.own_fields)?;
    write_rows(tx, REFERENCES, &a.references, &b.references)?;
    write_pairs(tx, PUBLIC_VALUES, &a.public_values, &b.public_values)?;
    let mut memberships = tx.open_table(MEMBERSHIPS)?;
    for (record, category) in a.memberships.difference(&b.memberships) {
        memberships.remove((record.as_str(), category.as_str()))?;
    }
    for (record, category) in b.memberships.difference(&a.memberships) {
        memberships.insert((record.as_str(), category.as_str()), ())?;
    }
    let mut values = tx.open_table(KIND_VALUES)?;
    for (key, cells) in &b.kind_values {
        if a.kind_values.get(key) != Some(cells) {
            let (record, category, binding) = key;
            values.insert(
                (record.as_str(), category.as_str(), binding.as_str()),
                serde_json::to_string(cells)?.as_str(),
            )?;
        }
    }
    for (record, category, binding) in a
        .kind_values
        .keys()
        .filter(|key| !b.kind_values.contains_key(*key))
    {
        values.remove((record.as_str(), category.as_str(), binding.as_str()))?;
    }
    write_pairs(tx, STOCK, &a.stock, &b.stock)?;
    Ok(())
}
fn load(tx: &ReadTransaction) -> Result<Snapshot> {
    let mut snapshot = load_details(tx, read(tx, KINDS)?, read(tx, RECORDS)?)?;
    snapshot.drafts = read(tx, DRAFTS)?;
    snapshot.public_fields = read(tx, PUBLIC_FIELDS)?;
    for entry in tx.open_table(MEMBERSHIPS)?.iter()? {
        let (key, _) = entry?;
        let (id, category) = key.value();
        ensure!(
            snapshot.definitions.contains_key(category),
            "记录分类归属指向不存在的种类"
        );
        let item = snapshot
            .items
            .get_mut(id)
            .context("记录分类归属指向不存在的记录")?;
        ensure!(
            item.definition_id.is_empty(),
            "当前版本无法读取一条记录的多个直接分类"
        );
        item.definition_id = category.to_owned();
    }
    for entry in tx.open_table(KIND_VALUES)?.iter()? {
        let (key, cells) = entry?;
        let (id, category, binding) = key.value();
        let item = snapshot
            .items
            .get_mut(id)
            .context("种类字段值指向不存在的记录")?;
        ensure!(
            !category.is_empty() && item.definition_id == category,
            "字段来源与记录的种类不一致"
        );
        item.values
            .insert(binding.to_owned(), serde_json::from_str(cells.value())?);
    }
    for ((id, field), cells) in pairs(tx, PUBLIC_VALUES)? {
        let item = snapshot
            .items
            .get_mut(&id)
            .context("公共字段值指向不存在的记录")?;
        item.public_values
            .insert(field, serde_json::from_value(cells)?);
    }
    for (id, fields) in read::<Vec<StoredOwnField>>(tx, OWN_FIELDS)? {
        let item = snapshot
            .items
            .get_mut(&id)
            .context("本条字段指向不存在的记录")?;
        for field in fields {
            let attribute = match field.attribute {
                StoredAttribute::Library(id) => snapshot
                    .attributes
                    .get(&id)
                    .context("本条字段的属性定义不存在")?
                    .clone(),
                StoredAttribute::Local(attribute) => attribute,
            };
            item.own_fields.push(OwnField {
                id: field.id,
                name: field.name,
                attribute,
                values: field.values,
            });
        }
    }
    for (id, references) in read(tx, REFERENCES)? {
        snapshot
            .items
            .get_mut(&id)
            .context("通用资料引用指向不存在的记录")?
            .references = references;
    }
    Ok(snapshot)
}

fn load_details(
    tx: &ReadTransaction,
    definitions: BTreeMap<String, Definition>,
    items: BTreeMap<String, Item>,
) -> Result<Snapshot> {
    let mut s = Snapshot {
        drafts: BTreeMap::new(),
        public_fields: BTreeMap::new(),
        files: read(tx, FILES)?,
        attachments: BTreeMap::new(),
        attributes: read(tx, ATTRIBUTES)?,
        definitions,
        items,
        places: read(tx, PLACES)?,
    };
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct StoredBinding {
        #[serde(default)]
        retired: bool,
        #[serde(default)]
        attribute_id: Option<String>,
        #[serde(default)]
        label: String,
        required: bool,
        visible: bool,
        position: usize,
    }
    let mut ordered: BTreeMap<String, BTreeMap<usize, Binding>> = BTreeMap::new();
    for ((kind, attr), v) in pairs(tx, BINDINGS)? {
        ensure!(
            s.definitions.contains_key(&kind),
            "种类属性关联存在孤立种类"
        );
        let b: StoredBinding = serde_json::from_value(v)?;
        ensure!(
            ordered
                .entry(kind)
                .or_default()
                .insert(
                    b.position,
                    Binding {
                        retired: b.retired,
                        attribute_id: b.attribute_id.unwrap_or_else(|| attr.clone()),
                        binding_id: attr,
                        label: b.label,
                        required: b.required,
                        visible: b.visible
                    }
                )
                .is_none(),
            "种类属性排序重复"
        );
    }
    for (k, fields) in ordered {
        for (expected, (position, b)) in fields.into_iter().enumerate() {
            ensure!(expected == position, "种类属性排序不连续");
            s.definitions.get_mut(&k).unwrap().fields.push(b);
        }
    }
    for ((item, place), v) in pairs(tx, STOCK)? {
        s.items
            .get_mut(&item)
            .context("库存关联存在孤立条目")?
            .quantities
            .insert(place, serde_json::from_value(v)?);
    }
    for ((owner, file), v) in pairs(tx, ATTACHMENTS)? {
        let a: Attachment = serde_json::from_value(v)?;
        ensure!(
            a.owner_id == owner && a.file_id == file,
            "文件关联主键不一致"
        );
        s.attachments.insert(format!("{owner}/{file}"), a);
    }
    Ok(s)
}
fn open_inventory(db: &Database) -> Result<Snapshot> {
    let tx = db.begin_read()?;
    let version = match tx.open_table(META) {
        Ok(meta) => meta
            .get("schema")?
            .context("已有数据库缺少版本标记 meta.schema，请使用创建此库的程序")?
            .value(),
        Err(TableError::TableDoesNotExist(_)) => {
            ensure!(
                tx.list_tables()?.next().is_none() && tx.list_multimap_tables()?.next().is_none(),
                "已有数据库缺少版本标记 meta.schema，请使用创建此库的程序"
            );
            drop(tx);
            let empty = Snapshot::default();
            let write = db.begin_write()?;
            persist(&write, &empty, &empty)?;
            write.open_table(META)?.insert("schema", SCHEMA_VERSION)?;
            write.commit()?;
            return Ok(empty);
        }
        Err(error) => return Err(error).context("数据库格式不兼容，无法读取 meta.schema"),
    };
    ensure!(matches!(version, SCHEMA_VERSION | COMPATIBLE_LEGACY_SCHEMA),
        "数据库格式不兼容：库版本 {version}，本程序使用格式 {SCHEMA_VERSION}。请用创建此库的程序打开");
    // Old schema 1 used different record and definition tables. Some legacy
    // upgrades retained those tables. Do not re-label a file which an old
    // executable could subsequently interpret as a valid schema-1 inventory.
    for name in tx.list_tables()? {
        ensure!(
            !matches!(name.name(), "definitions" | "items"),
            "数据库格式不兼容：版本 {version} 包含旧式表 {}，请使用创建此库的程序",
            name.name()
        );
    }
    let snapshot = load(&tx)
        .with_context(|| format!("数据库格式不兼容：版本 {version} 的表结构或数据无法读取"))?;
    snapshot.validate().context("数据库数据校验失败")?;
    if version == COMPATIBLE_LEGACY_SCHEMA {
        // Pre-release 6 already has the production layout. Only its number changes.
        drop(tx);
        let write = db.begin_write()?;
        write.open_table(META)?.insert("schema", SCHEMA_VERSION)?;
        write.commit()?;
    }
    Ok(snapshot)
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
            ensure!(
                !parent.join("stock.sqlite").exists(),
                "发现旧版 SQLite 数据。请先确认迁移，程序不会忽略或覆盖旧库。"
            );
        }
        let db = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)
        {
            Ok(file) => Database::builder()
                .create_file(file)
                .context("无法创建库存数据库")?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Database::open(path).context("无法打开已有库存数据库，请检查文件格式或占用状态")?
            }
            Err(error) => return Err(error).context("无法创建库存数据库文件"),
        };
        let snapshot = open_inventory(&db)?;
        let store = Self { db };
        for cycle in snapshot.reference_cycles() {
            eprintln!(
                "检测到已有循环引用，请编辑相关对象解除：{}",
                cycle.description
            );
        }
        Ok(store)
    }
    pub fn snapshot(&self) -> Result<Snapshot> {
        load(&self.db.begin_read()?)
    }
    pub fn mutate<T>(&self, action: impl FnOnce(&mut Snapshot) -> Result<T>) -> Result<T> {
        let tx = self.db.begin_write()?;
        let result = self.write_change(&tx, action)?;
        tx.commit()?;
        Ok(result)
    }
    pub(crate) fn mutate_once<T: Serialize + DeserializeOwned>(
        &self,
        operation: &str,
        request_id: &str,
        input: &impl Serialize,
        action: impl FnOnce(&mut Snapshot) -> Result<T>,
    ) -> Result<T> {
        let key = uuid::Uuid::parse_str(request_id)
            .context("请求编号需为 UUID")?
            .to_string();
        let request = serde_json::to_value((operation, input))?;
        let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&request)?));
        self.mutate_with_receipt(&key, &digest, action)
    }
    /// Store receipt and changes in the same transaction. Classification
    /// supplies its existing digest format so retries from old clients work.
    pub(crate) fn mutate_with_receipt<T: Serialize + DeserializeOwned>(
        &self,
        key: &str,
        digest: &str,
        action: impl FnOnce(&mut Snapshot) -> Result<T>,
    ) -> Result<T> {
        let tx = self.db.begin_write()?;
        let mut receipts = tx.open_table(REQUEST_RECEIPTS)?;
        if let Some(saved) = receipts.get(key)? {
            let (original_digest, result): (String, Value) = serde_json::from_str(saved.value())?;
            ensure!(
                original_digest == digest,
                "同一请求编号已用于不同内容或操作"
            );
            return Ok(serde_json::from_value(result)?);
        }
        let result = self.write_change(&tx, action)?;
        let saved = serde_json::to_string(&(digest, &result))?;
        receipts.insert(key, saved.as_str())?;
        drop(receipts);
        tx.commit()?;
        Ok(result)
    }
    fn write_change<T>(
        &self,
        tx: &redb::WriteTransaction,
        action: impl FnOnce(&mut Snapshot) -> Result<T>,
    ) -> Result<T> {
        let old = self.snapshot()?;
        let mut next = old.clone();
        let result = action(&mut next)?;
        next.validate()?;
        next.validate_new_references(&old)?;
        persist(tx, &old, &next)?;
        Ok(result)
    }
    pub fn register_file(
        &self,
        file: FileRecord,
        mut attachment: Attachment,
    ) -> Result<FileRecord> {
        self.mutate(|s| {
            ensure!(!s.files.contains_key(&file.id), "文件编号已存在");
            attachment.revision = 1;
            s.files.insert(file.id.clone(), file.clone());
            s.attachments.insert(
                format!("{}/{}", attachment.owner_id, attachment.file_id),
                attachment,
            );
            Ok(file)
        })
    }
    pub fn attach(&self, mut value: Attachment) -> Result<Attachment> {
        self.mutate(|s| {
            let key = format!("{}/{}", value.owner_id, value.file_id);
            revision(
                value.revision,
                s.attachments.get(&key).map(|a| a.revision).unwrap_or(0),
            )?;
            value.revision += 1;
            s.attachments.insert(key, value.clone());
            Ok(value)
        })
    }
    pub fn save_public_fields(
        &self,
        fields: BTreeMap<String, bool>,
        expected: BTreeMap<String, bool>,
    ) -> Result<()> {
        self.mutate(|s| {
            ensure!(s.public_fields == expected, Conflict);
            for id in fields
                .keys()
                .filter(|id| !s.public_fields.contains_key(*id))
            {
                ensure!(
                    s.attributes
                        .get(id)
                        .is_some_and(|a| a.status == crate::model::AttributeStatus::Active),
                    "新增公共字段请选择启用的属性"
                );
            }
            ensure!(
                !s.items.values().any(|i| i
                    .public_values
                    .iter()
                    .any(|(id, cells)| !fields.contains_key(id) && !cells.is_empty())),
                "公共字段已有记录值，可以隐藏列表列或先整理已有值"
            );
            for item in s.items.values_mut() {
                item.public_values.retain(|id, _| fields.contains_key(id));
            }
            s.public_fields = fields;
            Ok(())
        })
    }
    pub fn save_attribute(&self, value: Attribute, create: bool) -> Result<Attribute> {
        self.mutate(|s| s.save_attribute(value, create))
    }
    pub fn save_definition(&self, value: Definition, create: bool) -> Result<Definition> {
        self.mutate(|s| s.save_definition(value, create))
    }
    pub fn save_item(&self, value: Item, create: bool) -> Result<Item> {
        self.mutate(|s| s.save_item(value, create))
    }
    pub fn save_place(&self, value: Place, create: bool) -> Result<Place> {
        self.mutate(|s| s.save_place(value, create))
    }
    pub fn quantities(
        &self,
        id: &str,
        expected: u64,
        quantities: BTreeMap<String, u64>,
    ) -> Result<Item> {
        self.mutate(|s| {
            let item = s.items.get_mut(id).context("物料不存在")?;
            revision(expected, item.revision)?;
            ensure!(!item.container, "容器型号请通过创建具体实例维护数量");
            item.quantities = quantities;
            item.revision += 1;
            Ok(item.clone())
        })
    }
}
pub fn is_conflict(error: &anyhow::Error) -> bool {
    error.downcast_ref::<Conflict>().is_some()
}

impl Snapshot {
    pub(crate) fn save_attribute(
        &mut self,
        mut value: Attribute,
        create: bool,
    ) -> Result<Attribute> {
        if create {
            ensure!(
                value.id.is_empty() && value.revision == 0,
                "新属性不应包含编号或修订号"
            );
            value.id = uuid::Uuid::new_v4().to_string();
        } else {
            let old = self.attributes.get(&value.id).context("属性不存在")?;
            revision(value.revision, old.revision)?;
            if self.items.values().any(|i| {
                self.item_fields(i)
                    .into_iter()
                    .any(|f| f.attribute.id == value.id && !f.cells.is_empty())
            }) {
                ensure!(
                    old.kind == value.kind && old.unit == value.unit && old.target == value.target,
                    "属性已有数据，不能直接改变类型、单位或引用来源"
                );
            }
        }
        value.revision += 1;
        if value.status == crate::model::AttributeStatus::Trashed {
            ensure!(
                !self.public_fields.contains_key(&value.id)
                    && !self
                        .items
                        .values()
                        .any(|i| i.own_fields.iter().any(|f| f.attribute.id == value.id))
                    && !self
                        .definitions
                        .values()
                        .any(|d| d.fields.iter().any(|f| f.attribute_id == value.id)),
                "属性仍由公共字段、种类或记录使用，请先处理相应字段"
            );
        }
        self.attributes.insert(value.id.clone(), value.clone());
        Ok(value)
    }

    pub(crate) fn save_definition(
        &mut self,
        mut value: Definition,
        create: bool,
    ) -> Result<Definition> {
        if create {
            ensure!(
                value.id.is_empty() && value.revision == 0,
                "新种类不应包含编号或修订号"
            );
            value.id = uuid::Uuid::new_v4().to_string();
        } else {
            let old = self.definitions.get(&value.id).context("种类不存在")?;
            revision(value.revision, old.revision)?;
        }
        let mut assigned = std::collections::BTreeSet::new();
        for field in &value.fields {
            if !field.binding_id.is_empty() {
                assigned.insert(field.binding_id.clone());
            }
        }
        for field in &mut value.fields {
            if field.binding_id.is_empty() {
                field.binding_id = if assigned.insert(field.attribute_id.clone()) {
                    field.attribute_id.clone()
                } else {
                    uuid::Uuid::new_v4().to_string()
                };
            }
            field.label = field.label.trim().to_owned();
            if let Some(original) = self
                .definitions
                .get(&value.id)
                .and_then(|d| d.fields.iter().find(|b| b.binding_id == field.binding_id))
            {
                ensure!(
                    original.attribute_id == field.attribute_id,
                    "已有字段不能更换来源属性"
                );
            } else {
                ensure!(
                    self.attributes
                        .get(&field.attribute_id)
                        .is_some_and(|a| a.status == crate::model::AttributeStatus::Active),
                    "请选择启用的属性"
                );
            }
        }
        let name = value.name.trim().to_lowercase();
        // Formerly separate libraries could already contain identically named definitions.
        if self
            .definitions
            .get(&value.id)
            .is_none_or(|old| old.name.trim().to_lowercase() != name)
        {
            ensure!(
                !self
                    .definitions
                    .values()
                    .any(|d| d.name.trim().to_lowercase() == name),
                "存在同名种类"
            );
        }
        for draft in self
            .drafts
            .values()
            .filter(|draft| draft.definition_id == value.id)
        {
            ensure!(
                value.fields.iter().any(|f| f.binding_id == draft.source),
                "整理草稿仍在使用来源字段，请完成或丢弃草稿后再移除"
            );
        }
        // Full validation also rejects removing a binding still used by any item.
        value.revision += 1;
        self.definitions.insert(value.id.clone(), value.clone());
        Ok(value)
    }

    pub(crate) fn save_item(&mut self, mut value: Item, create: bool) -> Result<Item> {
        if create {
            ensure!(
                value.id.is_empty() && value.revision == 0,
                "新条目不应包含编号或修订号"
            );
            value.id = uuid::Uuid::new_v4().to_string();
        } else {
            let old = self.items.get(&value.id).context("条目不存在")?;
            revision(value.revision, old.revision)?;
            ensure!(old.kind == value.kind, "已有记录不能直接更换所属库");
            ensure!(
                old.definition_id == value.definition_id,
                "已有条目不能直接更换种类"
            );
        }
        for field in &mut value.own_fields {
            if field.id.is_empty() {
                field.id = uuid::Uuid::new_v4().to_string();
            }
            if field.attribute.id.is_empty() {
                field.attribute.name = field.name.clone();
            } else {
                let source = self
                    .attributes
                    .get(&field.attribute.id)
                    .context("本条属性来源不存在")?;
                let already_bound = self.items.get(&value.id).is_some_and(|previous| {
                    previous
                        .own_fields
                        .iter()
                        .any(|prior| prior.id == field.id && prior.attribute.id == source.id)
                });
                ensure!(
                    already_bound || source.status == crate::model::AttributeStatus::Active,
                    "新增字段请选择启用的属性"
                );
                field.attribute = source.clone();
            }
        }
        if let Some(d) = self.definitions.get(&value.definition_id) {
            for b in d.fields.iter().filter(|b| b.retired) {
                let prior = self
                    .items
                    .get(&value.id)
                    .and_then(|i| i.values.get(&b.binding_id));
                ensure!(
                    prior == value.values.get(&b.binding_id),
                    "已停用字段只能通过整理迁移修改"
                );
            }
        }
        value.revision += 1;
        self.items.insert(value.id.clone(), value.clone());
        Ok(value)
    }

    pub(crate) fn save_place(&mut self, mut value: Place, create: bool) -> Result<Place> {
        if create {
            ensure!(
                value.id.is_empty() && value.revision == 0,
                "新位置不应包含编号或修订号"
            );
            value.id = uuid::Uuid::new_v4().to_string();
        } else {
            let old = self.places.get(&value.id).context("位置不存在")?;
            revision(value.revision, old.revision)?;
        }
        value.revision += 1;
        self.places.insert(value.id.clone(), value.clone());
        Ok(value)
    }
}

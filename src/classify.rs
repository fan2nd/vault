use crate::model::{
    revision, Attribute, AttributeStatus, Binding, Cell, Definition, Item, OwnField, RecordKind,
    Snapshot,
};
use crate::store::Store;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ItemVersion {
    pub id: String,
    pub revision: u64,
    #[serde(default)]
    pub values: BTreeMap<String, Vec<Cell>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClassifyRequest {
    pub items: Vec<ItemVersion>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub definition_id: String,
    pub definition_revision: Option<u64>,
    pub selected: Option<Vec<String>>,
    pub request_id: Option<String>,
}

#[derive(Serialize)]
pub struct Preview {
    pub fields: Vec<PreviewField>,
    pub missing_required: Vec<MissingField>,
}

#[derive(Serialize)]
pub struct MissingField {
    pub item_id: String,
    pub binding_id: String,
}

#[derive(Serialize)]
pub struct PreviewField {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub unit: String,
    pub count: usize,
    pub default: bool,
    pub conflict: String,
    pub warning: String,
}

#[derive(Serialize, Deserialize)]
pub struct Outcome {
    pub definition_id: String,
    pub item_ids: Vec<String>,
}

#[derive(Clone, Copy)]
struct Source<'a> {
    item: &'a Item,
    field: &'a OwnField,
    attribute: &'a Attribute,
}

enum Destination {
    NewBinding(Attribute),
    Category(String),
    Public(String),
}

struct Move {
    item: String,
    own: String,
    cells: Vec<Cell>,
}

struct Candidate {
    field: PreviewField,
    destination: Option<Destination>,
    moves: Vec<Move>,
}

fn target<'a>(s: &'a Snapshot, req: &ClassifyRequest) -> Result<Option<&'a Definition>> {
    if req.definition_id.is_empty() {
        ensure!(req.definition_revision.is_none(), "新种类没有已有修订号");
        return Ok(None);
    }
    ensure!(req.name.trim().is_empty(), "请选择已有种类或填写新种类名称");
    let d = s
        .definitions
        .get(&req.definition_id)
        .context("目标种类不存在")?;
    revision(
        req.definition_revision.context("缺少目标种类修订号")?,
        d.revision,
    )?;
    Ok(Some(d))
}

fn units(unit: &str) -> (&str, i32) {
    const BASES: &[&str] = &[
        "Ω", "F", "H", "V", "A", "W", "m", "Hz", "s", "g", "N", "Pa", "J",
    ];
    if BASES.contains(&unit) {
        return (unit, 0);
    }
    for (prefix, exp) in [
        ("p", -12),
        ("n", -9),
        ("µ", -6),
        ("μ", -6),
        ("u", -6),
        ("m", -3),
        ("k", 3),
        ("M", 6),
        ("G", 9),
    ] {
        if let Some(base) = unit.strip_prefix(prefix) {
            if BASES.contains(&base) {
                return (base, exp);
            }
        }
    }
    (unit, 0)
}

// Compare decimal significands before/after conversion to avoid silently
// rounding a stored integer through f64 (or underflowing a nonzero value).
fn decimal(v: &Value) -> Result<(String, i32)> {
    let raw = v.as_number().context("属性值不是数值")?.to_string();
    let (mantissa, exp) = raw.split_once(['e', 'E']).unwrap_or((&raw, "0"));
    let mut exponent = exp.parse::<i32>()?;
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    exponent -= fraction.len() as i32;
    let negative = whole.starts_with('-');
    let digits = format!("{}{fraction}", whole.trim_start_matches('-'));
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return Ok(("0".into(), 0));
    }
    let significant = digits.trim_end_matches('0');
    exponent += (digits.len() - significant.len()) as i32;
    Ok((
        format!("{}{significant}", if negative { "-" } else { "" }),
        exponent,
    ))
}

fn scale(v: &Value, shift: i32) -> Result<Value> {
    if shift == 0 {
        return Ok(v.clone());
    }
    let (digits, exp) = decimal(v)?;
    if digits == "0" {
        return Ok(v.clone());
    }
    let exp = exp + shift;
    let literal = if (0..=20).contains(&exp) {
        format!("{digits}{}", "0".repeat(exp as usize))
    } else {
        format!("{digits}e{exp}")
    };
    let scaled: Value = serde_json::from_str(&literal).context("单位换算超出可表示范围")?;
    ensure!(
        decimal(&scaled)? == (digits, exp),
        "该值换算单位后会损失精度"
    );
    Ok(scaled)
}

fn converted(s: &Snapshot, src: Source<'_>, dst: &Attribute) -> Result<Vec<Cell>> {
    let a = src.attribute;
    ensure!(a.kind == dst.kind, "同名属性的类型不同");
    ensure!(
        dst.multiple || src.field.values.len() <= 1,
        "多项值无法放入单值字段"
    );
    ensure!(
        a.id.is_empty() || a.id == dst.id,
        "同名属性使用了不同的属性定义"
    );
    let (from, e1) = units(&a.unit);
    let (to, e2) = units(&dst.unit);
    ensure!(from == to, "计量单位不兼容");
    let mut cells = src.field.values.clone();
    for c in &mut cells {
        match a.kind.as_str() {
            "number" => c.value = scale(&c.value, e1 - e2)?,
            "range" => {
                for value in c.value.as_object_mut().context("范围值无效")?.values_mut() {
                    *value = scale(value, e1 - e2)?;
                }
            }
            "option" => ensure!(
                c.value
                    .as_str()
                    .is_some_and(|x| dst.options.iter().any(|o| o == x)),
                "枚举值超出目标候选"
            ),
            "reference" if dst.target != "*" => {
                let t = c
                    .value
                    .as_str()
                    .and_then(|id| s.items.get(id))
                    .context("引用目标不存在")?;
                ensure!(t.definition_id == dst.target, "引用对象不在目标范围内");
            }
            _ => {}
        }
    }
    Ok(cells)
}

fn destination(
    s: &Snapshot,
    d: Option<&Definition>,
    name: &str,
    sources: &[Source<'_>],
) -> Result<(Destination, Attribute)> {
    let registered: BTreeSet<_> = sources
        .iter()
        .map(|v| v.attribute.id.as_str())
        .filter(|id| !id.is_empty())
        .collect();
    ensure!(registered.len() <= 1, "同名字段指向不同属性定义");
    let material = sources
        .iter()
        .all(|src| src.item.kind == RecordKind::Material);
    let public: Vec<_> = s
        .public_fields
        .keys()
        .filter_map(|id| s.attributes.get(id))
        .filter(|a| material && a.name.trim() == name)
        .collect();
    let bindings: Vec<_> = d
        .into_iter()
        .flat_map(|d| &d.fields)
        .filter(|b| !b.retired)
        .filter_map(|b| s.attributes.get(&b.attribute_id).map(|a| (b, a)))
        .filter(|(b, a)| b.display_name(a).trim() == name)
        .collect();
    ensure!(
        public.len() + bindings.len() <= 1,
        "有多个同名目标，保留本条属性"
    );
    if let Some((b, a)) = bindings.first() {
        return Ok((Destination::Category(b.binding_id.clone()), (*a).clone()));
    }
    if let Some(a) = public.first() {
        return Ok((Destination::Public(a.id.clone()), (*a).clone()));
    }
    ensure!(d.is_none(), "目标种类无同名字段，保留本条属性");
    let known: Vec<_> = if let Some(&id) = registered.first() {
        vec![s.attributes.get(id).context("来源属性不存在")?]
    } else {
        s.attributes
            .values()
            .filter(|a| a.status == AttributeStatus::Active && a.name.trim() == name)
            .collect()
    };
    ensure!(known.len() <= 1, "属性库中有多个同名定义");
    let mut a = known
        .first()
        .copied()
        .unwrap_or(sources[0].attribute)
        .clone();
    ensure!(a.status == AttributeStatus::Active, "来源属性已停用");
    if a.id.is_empty() {
        a.name = name.to_owned();
        a.multiple = sources.iter().any(|src| src.attribute.multiple);
        if a.kind == "option" {
            for src in sources {
                for option in &src.attribute.options {
                    if !a.options.contains(option) {
                        a.options.push(option.clone());
                    }
                }
            }
        }
        if a.kind == "reference" {
            ensure!(
                sources.iter().all(|src| src.attribute.target == a.target),
                "同名引用定义的目标范围不同"
            );
        }
    }
    Ok((Destination::NewBinding(a.clone()), a))
}

fn prepare(
    s: &Snapshot,
    d: Option<&Definition>,
    name: &str,
    sources: &[Source<'_>],
    requests: &BTreeMap<&str, &ItemVersion>,
) -> Result<(Destination, Attribute, Vec<Move>, usize)> {
    let (dest, a) = destination(s, d, name, sources)?;
    let mut moves = Vec::new();
    let mut skipped = 0;
    let mut counts = BTreeMap::new();
    for src in sources {
        *counts.entry(&src.item.id).or_insert(0) += 1;
    }
    for &src in sources {
        if counts[&src.item.id] > 1 {
            skipped += 1;
            continue;
        }
        let cells = match converted(s, src, &a) {
            Ok(cells) => cells,
            Err(e) if sources.len() == 1 => return Err(e),
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        let prior = match &dest {
            Destination::Category(id) => requests[src.item.id.as_str()]
                .values
                .get(id)
                .or_else(|| src.item.values.get(id)),
            Destination::Public(id) => src.item.public_values.get(id),
            Destination::NewBinding(_) => None,
        };
        if prior.is_some_and(|p| !p.is_empty() && !cells.is_empty() && p != &cells) {
            skipped += 1;
            continue;
        }
        moves.push(Move {
            item: src.item.id.clone(),
            own: src.field.id.clone(),
            cells,
        });
    }
    ensure!(
        !moves.is_empty(),
        "字段类型、角色或已有值冲突，保留本条属性"
    );
    // A new type inferred from free fields must not pick one interpretation
    // solely because its record sorts first.
    ensure!(
        !(matches!(dest, Destination::NewBinding(_)) && a.id.is_empty() && skipped > 0),
        "同名来源有歧义，保留本条属性"
    );
    Ok((dest, a, moves, skipped))
}

fn candidates(s: &Snapshot, req: &ClassifyRequest) -> Result<Vec<Candidate>> {
    let d = target(s, req)?;
    ensure!(!req.items.is_empty(), "请选择要归类的记录");
    let mut requests = BTreeMap::new();
    let mut groups: BTreeMap<&str, Vec<Source<'_>>> = BTreeMap::new();
    for version in &req.items {
        ensure!(
            requests.insert(version.id.as_str(), version).is_none(),
            "同一条记录重复选用"
        );
        let item = s.items.get(&version.id).context("所选记录不存在")?;
        revision(version.revision, item.revision)?;
        ensure!(
            item.definition_id.is_empty(),
            "本次仅支持将未分类记录归入种类"
        );
        for f in &item.own_fields {
            let a = if f.attribute.id.is_empty() {
                &f.attribute
            } else {
                s.attributes
                    .get(&f.attribute.id)
                    .context("来源属性不存在")?
            };
            groups.entry(f.name.trim()).or_default().push(Source {
                item,
                field: f,
                attribute: a,
            });
        }
    }
    let mut plan = Vec::new();
    for (name, sources) in groups {
        let count = sources
            .iter()
            .map(|v| &v.item.id)
            .collect::<BTreeSet<_>>()
            .len();
        let mut field = PreviewField {
            key: String::new(),
            name: name.to_owned(),
            kind: sources[0].attribute.kind.clone(),
            unit: sources[0].attribute.unit.clone(),
            count,
            default: false,
            conflict: String::new(),
            warning: String::new(),
        };
        let (destination, moves) = match prepare(s, d, name, &sources, &requests) {
            Err(e) => {
                field.conflict = e.to_string();
                (None, vec![])
            }
            Ok((dest, a, moves, skipped)) => {
                let target_id = match &dest {
                    Destination::NewBinding(_) => "",
                    Destination::Category(id) | Destination::Public(id) => id.as_str(),
                };
                let identity = serde_json::to_vec(&(name, target_id, &a))?;
                field.key = format!("{:x}", Sha256::digest(identity));
                field.kind.clone_from(&a.kind);
                field.unit.clone_from(&a.unit);
                field.default = !matches!(dest, Destination::NewBinding(_))
                    || req.items.len() == 1
                    || moves.len() > 1;
                if skipped > 0 {
                    field.warning = format!("有 {skipped} 项不兼容，将保留在本条属性");
                }
                (Some(dest), moves)
            }
        };
        plan.push(Candidate {
            field,
            destination,
            moves,
        });
    }
    Ok(plan)
}

pub fn preview(s: &Snapshot, req: &ClassifyRequest) -> Result<Preview> {
    let plan = candidates(s, req)?;
    let mut missing_required = Vec::new();
    if let Some(d) = s.definitions.get(&req.definition_id) {
        let mut populated = BTreeSet::new();
        for c in &plan {
            if let Some(Destination::Category(id)) = &c.destination {
                if chosen(req, &c.field) {
                    for m in &c.moves {
                        if !m.cells.is_empty() {
                            populated.insert((m.item.as_str(), id.as_str()));
                        }
                    }
                }
            }
        }
        for item in &req.items {
            for b in d.fields.iter().filter(|b| b.required && !b.retired) {
                if !populated.contains(&(item.id.as_str(), b.binding_id.as_str()))
                    && item.values.get(&b.binding_id).is_none_or(Vec::is_empty)
                {
                    missing_required.push(MissingField {
                        item_id: item.id.clone(),
                        binding_id: b.binding_id.clone(),
                    });
                }
            }
        }
    }
    Ok(Preview {
        fields: plan.into_iter().map(|c| c.field).collect(),
        missing_required,
    })
}

fn chosen(req: &ClassifyRequest, field: &PreviewField) -> bool {
    req.selected
        .as_ref()
        .map_or(field.default, |keys| keys.contains(&field.key))
}

pub fn apply(store: &Store, req: &ClassifyRequest) -> Result<Outcome> {
    if let Some(key) = &req.request_id {
        let key = Uuid::parse_str(key)
            .context("归类请求编号需为 UUID")?
            .to_string();
        let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(req)?));
        return store.mutate_with_receipt(&key, &digest, |s| commit(s, req));
    }
    store.mutate(|s| commit(s, req))
}

fn commit(s: &mut Snapshot, req: &ClassifyRequest) -> Result<Outcome> {
    let new = req.definition_id.is_empty();
    let name = req.name.trim();
    let id = if new {
        ensure!(!name.is_empty(), "请填写种类名称");
        let key = req.request_id.as_deref().context("缺少建类请求编号")?;
        Uuid::parse_str(key)
            .context("建类请求编号需为 UUID")?
            .to_string()
    } else {
        req.definition_id.clone()
    };
    let outcome = Outcome {
        definition_id: id.clone(),
        item_ids: req.items.iter().map(|v| v.id.clone()).collect(),
    };
    if new {
        ensure!(
            !s.definitions.contains_key(&id),
            "该请求编号已用于其他建类操作"
        );
        ensure!(
            !s.definitions
                .values()
                .any(|d| d.name.trim().to_lowercase() == name.to_lowercase()),
            "存在同名种类"
        );
    }
    let plan = candidates(s, req)?;
    let available: BTreeSet<_> = plan
        .iter()
        .filter(|c| c.destination.is_some())
        .map(|c| c.field.key.as_str())
        .collect();
    if let Some(selected) = &req.selected {
        ensure!(
            selected.iter().all(|k| available.contains(k.as_str())),
            "字段已变化，请重新预览"
        );
    }
    let mut definition = if new {
        Definition {
            id: id.clone(),
            name: name.to_owned(),
            fields: vec![],
            revision: 1,
        }
    } else {
        s.definitions[&id].clone()
    };
    for v in &req.items {
        let i = s.items.get_mut(&v.id).context("记录不存在")?;
        i.definition_id.clone_from(&id);
        i.revision += 1;
        for (key, cells) in &v.values {
            ensure!(
                definition
                    .fields
                    .iter()
                    .any(|b| !b.retired && &b.binding_id == key),
                "请检查补填的目标字段"
            );
            i.values.insert(key.clone(), cells.clone());
        }
    }
    for c in plan {
        if !chosen(req, &c.field) {
            continue;
        }
        let dest = match c.destination.context("字段无法合并")? {
            Destination::NewBinding(mut a) => {
                if a.id.is_empty() {
                    a.id = Uuid::new_v4().to_string();
                    a.revision = 1;
                    s.attributes.insert(a.id.clone(), a.clone());
                }
                let key = Uuid::new_v4().to_string();
                definition.fields.push(Binding {
                    retired: false,
                    binding_id: key.clone(),
                    label: c.field.name,
                    attribute_id: a.id,
                    required: false,
                    visible: true,
                });
                Destination::Category(key)
            }
            other => other,
        };
        for m in c.moves {
            let i = s.items.get_mut(&m.item).context("记录不存在")?;
            match &dest {
                Destination::NewBinding(_) => unreachable!(),
                Destination::Public(key) => {
                    if !m.cells.is_empty() {
                        i.public_values.insert(key.clone(), m.cells);
                    }
                }
                Destination::Category(key) => {
                    if !m.cells.is_empty() {
                        i.values.insert(key.clone(), m.cells);
                    }
                }
            }
            i.own_fields.retain(|f| f.id != m.own);
        }
    }
    if new {
        s.definitions.insert(id, definition);
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn own(name: &str, kind: &str, unit: &str, value: Value) -> Value {
        json!({"id":Uuid::new_v4().to_string(),"name":name,"attribute":{"name":name,"kind":kind,"unit":unit},
            "values":[{"value": value}]})
    }

    fn item(fields: Vec<Value>) -> Item {
        serde_json::from_value(json!({"name":"样品","kind":"material","own_fields":fields}))
            .unwrap()
    }

    fn version(item: &Item) -> Value {
        json!({"id":item.id,"revision":item.revision})
    }

    #[test]
    fn promote_compatible_units_keep_empty_cells_and_replay_after_restart() -> Result<()> {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let path = root.join("test.redb");
        let store = Store::open(&path)?;
        let a = store.save_item(
            item(vec![
                own("容量", "number", "nF", json!(100)),
                own("耐压", "number", "V", json!(0)),
            ]),
            true,
        )?;
        let b = store.save_item(item(vec![own("容量", "number", "µF", json!(1))]), true)?;
        let mut req: ClassifyRequest = serde_json::from_value(
            json!({"name":"电容","items":[version(&a),version(&b)],"request_id":Uuid::new_v4().to_string()}),
        )?;
        let p = preview(&store.snapshot()?, &req)?;
        assert!(p.fields.iter().find(|f| f.name == "容量").unwrap().default);
        assert!(!p.fields.iter().find(|f| f.name == "耐压").unwrap().default);
        req.selected = Some(p.fields.iter().map(|f| f.key.clone()).collect());
        // The preview is stale if even one record changes; no new category or
        // partial promotion may be visible when the second record conflicts.
        req.items[1].revision += 1;
        assert!(apply(&store, &req).is_err());
        assert!(store.snapshot()?.definitions.is_empty());
        req.items[1].revision -= 1;
        let result = apply(&store, &req)?;
        drop(store);
        let reopened = Store::open(&path)?;
        assert_eq!(apply(&reopened, &req)?.definition_id, result.definition_id);
        req.selected = Some(vec![]);
        assert!(apply(&reopened, &req).is_err());
        let s = reopened.snapshot()?;
        let kind = &s.definitions[&result.definition_id];
        assert_eq!(kind.fields.len(), 2);
        let capacity = &kind
            .fields
            .iter()
            .find(|f| f.label == "容量")
            .unwrap()
            .binding_id;
        let voltage = &kind
            .fields
            .iter()
            .find(|f| f.label == "耐压")
            .unwrap()
            .binding_id;
        assert_eq!(s.items[&a.id].values[capacity][0].value, json!(100));
        assert_eq!(s.items[&b.id].values[capacity][0].value, json!(1000));
        assert_eq!(s.items[&a.id].values[voltage][0].value, json!(0));
        assert!(!s.items[&b.id].values.contains_key(voltage));
        assert!(s.items[&a.id].own_fields.is_empty());
        assert_eq!(s.items[&b.id].revision, b.revision + 1);
        drop(reopened);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn existing_class_matches_roles_and_exposes_missing_required_values() -> Result<()> {
        let mut s = Snapshot::default();
        let id = Uuid::new_v4().to_string();
        let attr = Uuid::new_v4().to_string();
        let a: Attribute = serde_json::from_value(json!({"id":attr,"name":"厂商","kind":"text"}))?;
        s.attributes.insert(attr.clone(), a);
        let chip = Uuid::new_v4().to_string();
        let board = Uuid::new_v4().to_string();
        let d: Definition =
            serde_json::from_value(json!({"id":id,"name":"开发板","revision":1,"fields":[
            {"attribute_id":attr,"binding_id":chip,"label":"芯片厂商","required":true},
            {"attribute_id":attr,"binding_id":board,"label":"板厂","required":true}]}))?;
        s.definitions.insert(id.clone(), d);
        let mut i = item(vec![
            own("厂商", "text", "", json!("未知角色")),
            own("板厂", "text", "", json!("厂商 B")),
        ]);
        i.id = Uuid::new_v4().to_string();
        s.items.insert(i.id.clone(), i.clone());
        let mut req: ClassifyRequest = serde_json::from_value(
            json!({"definition_id":id,"definition_revision":1,"items":[version(&i)]}),
        )?;
        let p = preview(&s, &req)?;
        assert_eq!(p.missing_required.len(), 1);
        assert_eq!(p.missing_required[0].binding_id, chip);
        assert!(!p
            .fields
            .iter()
            .find(|f| f.name == "厂商")
            .unwrap()
            .conflict
            .is_empty());
        req.items[0].values.insert(
            chip.clone(),
            vec![Cell {
                value: json!("厂商 A"),
                role: String::new(),
            }],
        );
        commit(&mut s, &req)?;
        s.validate()?;
        assert_eq!(s.items[&i.id].own_fields.len(), 1);
        assert_eq!(s.items[&i.id].values[&board][0].value, json!("厂商 B"));
        assert_eq!(s.items[&i.id].values[&chip][0].value, json!("厂商 A"));
        Ok(())
    }

    #[test]
    fn unit_conversion_does_not_round_large_integers_or_underflow() -> Result<()> {
        assert!(scale(&json!(u64::MAX), -3).is_err());
        assert!(scale(&json!(1e-310), -15).is_err());
        assert_eq!(scale(&json!(0.125), 3)?, json!(125));
        Ok(())
    }

    #[test]
    fn promotion_preserves_public_value_and_false() -> Result<()> {
        let mut s = Snapshot::default();
        let key = Uuid::new_v4().to_string();
        let a = serde_json::from_value(json!({"id":key,"kind":"boolean","name":"已验证"}))?;
        s.attributes.insert(key.clone(), a);
        s.public_fields.insert(key.clone(), false);
        let mut first = item(vec![own("已验证", "boolean", "", json!(false))]);
        first.id = Uuid::new_v4().to_string();
        let mut second = item(vec![own("已验证", "boolean", "", json!(false))]);
        second.id = Uuid::new_v4().to_string();
        second.public_values.insert(
            key.clone(),
            vec![Cell {
                value: json!(true),
                role: String::new(),
            }],
        );
        s.items.insert(first.id.clone(), first.clone());
        s.items.insert(second.id.clone(), second.clone());
        let req: ClassifyRequest = serde_json::from_value(
            json!({"name":"器件","items":[version(&first),version(&second)],"request_id":Uuid::new_v4().to_string()}),
        )?;
        let p = preview(&s, &req)?;
        assert!(!p.fields[0].warning.is_empty());
        assert!(p.fields[0].default);
        let outcome = commit(&mut s, &req)?;
        s.validate()?;
        assert!(s.definitions[&outcome.definition_id].fields.is_empty());
        assert_eq!(
            s.items[&first.id].public_values[&key][0].value,
            json!(false)
        );
        assert!(s.items[&first.id].own_fields.is_empty());
        assert_eq!(s.items[&second.id].own_fields.len(), 1);
        assert_eq!(
            s.items[&second.id].public_values[&key][0].value,
            json!(true)
        );
        Ok(())
    }
}

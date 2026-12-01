use super::{Store, Temp};
use crate::model::{Attribute, AttributeStatus, Item};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn decode<T: DeserializeOwned>(raw: Value) -> T {
    serde_json::from_value(raw).unwrap()
}

#[test]
fn unclassified_fields_keep_values_and_protect_used_definitions() {
    let temp = Temp::new();
    let path = temp.0.join("inventory.redb");
    let store = Store::open(&path).unwrap();
    let property = store
        .save_attribute(decode(json!({"name":"已测试","kind":"boolean"})), true)
        .unwrap();
    let public = BTreeMap::from([(property.id.clone(), false)]);
    store
        .save_public_fields(public.clone(), BTreeMap::new())
        .unwrap();
    let count = store
        .save_attribute(decode(json!({"name":"针数","kind":"number"})), true)
        .unwrap();
    let record = store.save_item(decode(json!({
        "name":"插座","kind":"material",
        "own_fields":[
            {"name":"实装引脚","attribute":count,"values":[{"value":0}]},
            {"name":"形式","attribute":{"name":"形式","kind":"option","options":["弯","直"]},"values":[{"value":"弯"}]}
        ],
        "public_values":{property.id.clone():[{"value":false}]}
    })),true).unwrap();
    let mut changed: Attribute = count.clone();
    changed.unit = "V".into();
    assert!(store.save_attribute(changed, false).is_err());
    let mut trashed = count;
    trashed.status = AttributeStatus::Trashed;
    assert!(store.save_attribute(trashed, false).is_err());
    assert!(store
        .save_public_fields(BTreeMap::new(), public.clone())
        .is_err());
    assert!(store
        .save_public_fields(public.clone(), BTreeMap::new())
        .is_err());
    let mut invalid = record.clone();
    invalid.own_fields[1].values[0].value = json!("未知");
    assert!(store.save_item(invalid, false).is_err());
    drop(store);
    let state = Store::open(&path).unwrap().snapshot().unwrap();
    assert_eq!(state.public_fields, public);
    assert_eq!(state.items[&record.id], record);
    assert!(record.definition_id.is_empty());
}

#[test]
fn unclassified_references_share_one_cycle_check() {
    let temp = Temp::new();
    let store = Store::open(&temp.0.join("inventory.redb")).unwrap();
    let material = store
        .save_item(decode(json!({"name":"未知模块","kind":"material"})), true)
        .unwrap();
    let info = store.save_item(decode(json!({
      "name":"关联资料","kind":"list","own_fields":[
        {"name":"关联对象","attribute":{"name":"关联对象","kind":"reference","target":"*"},"values":[{"value":material.id}]}
      ]
    })), true).unwrap();
    let mut changed: Item = material.clone();
    changed.references.push(info.id.clone());
    let error = store.save_item(changed, false).unwrap_err().to_string();
    assert!(error.contains("成环") && error.contains("资料引用"));
    let relation = store
        .save_attribute(
            decode(json!({"name":"参考来源","kind":"reference","target":"*"})),
            true,
        )
        .unwrap();
    store
        .save_public_fields(
            BTreeMap::from([(relation.id.clone(), true)]),
            BTreeMap::new(),
        )
        .unwrap();
    let mut changed = material.clone();
    changed
        .public_values
        .insert(relation.id, decode(json!([{"value":info.id}])));
    assert!(store
        .save_item(changed, false)
        .unwrap_err()
        .to_string()
        .contains("成环"));
    assert_eq!(store.snapshot().unwrap().items[&material.id], material);
}

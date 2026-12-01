use super::{Place, Store, Temp};
use anyhow::Result;
use serde_json::{json, Value};
use std::sync::{Arc, Barrier};
use uuid::Uuid;

fn create_place(store: &Store, key: &str, name: &str) -> Result<Place> {
    store.mutate_once("create_place", key, &json!({ "name": name }), |s| {
        let place = serde_json::from_value(json!({ "name": name }))?;
        s.save_place(place, true)
    })
}

#[test]
fn simultaneous_retries_apply_once_and_replay_original_result_after_restart() -> Result<()> {
    let tmp = Temp::new();
    let path = tmp.0.join("inventory.redb");
    let store = Store::open(&path)?;
    let key = Uuid::new_v4().to_string();
    let start = Arc::new(Barrier::new(2));
    let (first, retry) = std::thread::scope(|threads| {
        let run = || {
            start.wait();
            create_place(&store, &key, "第二格")
        };
        let left = threads.spawn(run);
        let right = threads.spawn(run);
        (left.join().unwrap(), right.join().unwrap())
    });
    let original = first?;
    assert_eq!(retry?, original);
    let mut renamed = original.clone();
    renamed.name = "第二格（已整理）".to_owned();
    store.save_place(renamed.clone(), false)?;
    drop(store);

    let reopened = Store::open(&path)?;
    assert_eq!(create_place(&reopened, &key, "第二格")?, original);
    let snapshot = reopened.snapshot()?;
    assert_eq!(snapshot.places.len(), 1);
    assert_eq!(snapshot.places[&original.id].name, renamed.name);
    assert!(create_place(&reopened, &key, "不同数据").is_err());
    let reused: Result<Value> = reopened.mutate_once(
        "create_attribute",
        &key,
        &json!({"name":"第二格"}),
        |_| panic!("request ID collision must be detected before execution"),
    );
    assert!(reused.unwrap_err().to_string().contains("不同内容或操作"));
    Ok(())
}

#[test]
fn rejected_inventory_change_keeps_request_id_available_for_retry() -> Result<()> {
    let tmp = Temp::new();
    let store = Store::open(&tmp.0.join("inventory.redb"))?;
    let key = Uuid::new_v4().to_string();
    // This fails full snapshot validation after the provisional insert.
    assert!(create_place(&store, &key, "").is_err());
    assert!(store.snapshot()?.places.is_empty());
    let accepted = create_place(&store, &key, "A 格")?;
    assert_eq!(create_place(&store, &key, "A 格")?, accepted);
    Ok(())
}

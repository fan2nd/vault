use super::{pairs, rows, schema_entries, Temp};
use crate::store::Store;
use redb::{Database, TableDefinition};
use serde_json::json;
use std::collections::BTreeMap;

const BOARDS: &str = "00000000-0000-0000-0000-000000000001";
const COMPANIES: &str = "00000000-0000-0000-0000-000000000002";
const BOARD: &str = "00000000-0000-0000-0000-000000000003";
const CHIP_MAKER: &str = "00000000-0000-0000-0000-000000000004";
const BOARD_MAKER: &str = "00000000-0000-0000-0000-000000000005";
const MAKER_FIELD: &str = "00000000-0000-0000-0000-000000000006";
const CHIP_ROLE: &str = "00000000-0000-0000-0000-000000000007";
const BOARD_ROLE: &str = "00000000-0000-0000-0000-000000000008";
const TESTED: &str = "00000000-0000-0000-0000-000000000009";
const PLACE: &str = "00000000-0000-0000-0000-000000000010";
const FILE: &str = "00000000-0000-0000-0000-000000000011";
const DRAFT: &str = "00000000-0000-0000-0000-000000000012";
const LEGACY_ROLE: &str = "00000000-0000-0000-0000-000000000013";
const LOCAL_FIELD: &str = "00000000-0000-0000-0000-000000000014";
const SAVED_REQUEST: &str = "00000000-0000-0000-0000-000000000015";
const MANUAL_PATH: &str = "开发板/接线说明.txt";

// Freeze the schema 6 tables and JSON independently of the current writer.
fn write_schema_six(db: Database) {
    let tx = db.begin_write().unwrap();
    tx.open_table(TableDefinition::<&str, u64>::new("meta"))
        .unwrap()
        .insert("schema", 6)
        .unwrap();
    rows(
        &tx,
        "kinds",
        &[
            (BOARDS, json!({"id":BOARDS,"name":"开发板","revision":3})),
            (
                COMPANIES,
                json!({"id":COMPANIES,"name":"厂商","revision":1}),
            ),
        ],
    );
    rows(
        &tx,
        "attributes",
        &[
            (
                MAKER_FIELD,
                json!({"id":MAKER_FIELD,"name":"厂商","kind":"reference","target":COMPANIES,"revision":2}),
            ),
            (
                TESTED,
                json!({"id":TESTED,"name":"已测试","kind":"boolean","revision":1}),
            ),
        ],
    );
    pairs(
        &tx,
        "kind_attributes",
        &[
            (
                (BOARDS, CHIP_ROLE),
                json!({"attribute_id":MAKER_FIELD,"label":"芯片厂商","required":false,"visible":true,"position":0}),
            ),
            (
                (BOARDS, BOARD_ROLE),
                json!({"attribute_id":MAKER_FIELD,"label":"板厂","required":false,"visible":true,"position":1}),
            ),
            (
                (BOARDS, TESTED),
                json!({"attribute_id":TESTED,"required":false,"visible":true,"position":2}),
            ),
            (
                (BOARDS, LEGACY_ROLE),
                json!({"attribute_id":MAKER_FIELD,"label":"旧厂商","retired":true,"required":false,"visible":false,"position":3}),
            ),
        ],
    );
    rows(
        &tx,
        "records",
        &[
            (
                BOARD,
                json!({"id":BOARD,"name":"开发板 A","kind":"material","revision":7}),
            ),
            (
                CHIP_MAKER,
                json!({"id":CHIP_MAKER,"name":"甲","kind":"list","revision":1}),
            ),
            (
                BOARD_MAKER,
                json!({"id":BOARD_MAKER,"name":"乙","kind":"list","revision":1}),
            ),
        ],
    );
    {
        let mut memberships = tx
            .open_table(TableDefinition::<(&str, &str), ()>::new(
                "record_categories",
            ))
            .unwrap();
        for (record, kind) in [
            (BOARD, BOARDS),
            (CHIP_MAKER, COMPANIES),
            (BOARD_MAKER, COMPANIES),
        ] {
            memberships.insert((record, kind), ()).unwrap();
        }
    }
    {
        let mut values = tx
            .open_table(TableDefinition::<(&str, &str, &str), &str>::new(
                "kind_values",
            ))
            .unwrap();
        for (role, cells) in [
            (CHIP_ROLE, json!([{"value": CHIP_MAKER,"role":"主控"}])),
            (BOARD_ROLE, json!([{"value": BOARD_MAKER}])),
            (TESTED, json!([{"value": false}])),
            (LEGACY_ROLE, json!([{"value": BOARD_MAKER}])),
        ] {
            values
                .insert((BOARD, BOARDS, role), cells.to_string().as_str())
                .unwrap();
        }
    }
    rows(&tx, "public_fields", &[(TESTED, json!(false))]);
    pairs(
        &tx,
        "public_values",
        &[((BOARD, TESTED), json!([{"value": true}]))],
    );
    rows(&tx, "record_references", &[(BOARD, json!([BOARD_MAKER]))]);
    rows(
        &tx,
        "record_own_fields",
        &[(
            BOARD,
            json!([{
                "id":LOCAL_FIELD,"name":"针数","attribute":{"id":"","name":"针数","kind":"number"},
                "values":[{"value":0}]
            }]),
        )],
    );
    rows(
        &tx,
        "classification_receipts",
        &[(
            SAVED_REQUEST,
            json!(["legacy-request-digest",{"definition_id":BOARDS,"item_ids":[BOARD]}]),
        )],
    );
    rows(
        &tx,
        "places",
        &[(PLACE, json!({"id":PLACE,"name":"A 盒","revision":1}))],
    );
    pairs(&tx, "stock", &[((BOARD, PLACE), json!(0))]);
    rows(
        &tx,
        "files",
        &[(
            FILE,
            json!({
                "id":FILE,"title":"接线说明","original_name":"download.txt","relative_path":MANUAL_PATH,
                "size":3,"sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                "created_at":"2026-11-28T12:00:00Z"
            }),
        )],
    );
    pairs(
        &tx,
        "attachments",
        &[(
            (BOARD, FILE),
            json!({"owner_id":BOARD,"file_id":FILE,"purpose":"接线","revision":2}),
        )],
    );
    rows(
        &tx,
        "organization_drafts",
        &[(
            DRAFT,
            json!({
                "id":DRAFT,"revision":4,"definition_id":BOARDS,"definition_revision":3,
                "source":LEGACY_ROLE,"rows":{(BOARD):{"revision":7,"targets":[[BOARD_ROLE]]}}
            }),
        )],
    );
    tx.commit().unwrap();
}

#[test]
fn schema_six_reset_preserves_roles_stock_attachments_and_pending_draft_on_reopen() {
    let temp = Temp::new();
    let path = temp.0.join("inventory.redb");
    let manual = temp.0.join("files").join(MANUAL_PATH);
    std::fs::create_dir_all(manual.parent().unwrap()).unwrap();
    std::fs::write(&manual, b"abc").unwrap();
    write_schema_six(Database::create(&path).unwrap());

    for _ in 0..2 {
        let store = Store::open(&path).unwrap();
        let s = store.snapshot().unwrap();
        assert_eq!(s.public_fields.get(TESTED), Some(&false));
        assert_eq!(s.items[BOARD].definition_id, BOARDS);
        assert_eq!(s.items[BOARD].references, [BOARD_MAKER]);
        assert_eq!(s.items[BOARD].public_values[TESTED][0].value, true);
        assert_eq!(s.items[BOARD].own_fields[0].id, LOCAL_FIELD);
        assert_eq!(s.items[BOARD].own_fields[0].values[0].value, 0);
        let fields = &s.definitions[BOARDS].fields;
        assert_eq!(fields.len(), 4);
        assert_eq!(
            (
                fields[0].binding_id.as_str(),
                fields[0].attribute_id.as_str(),
                fields[0].label.as_str()
            ),
            (CHIP_ROLE, MAKER_FIELD, "芯片厂商")
        );
        assert_eq!(
            (
                fields[1].binding_id.as_str(),
                fields[1].attribute_id.as_str(),
                fields[1].label.as_str()
            ),
            (BOARD_ROLE, MAKER_FIELD, "板厂")
        );
        let item = &s.items[BOARD];
        assert_eq!(item.revision, 7);
        assert_eq!(item.values[CHIP_ROLE][0].value, json!(CHIP_MAKER));
        assert_eq!(item.values[CHIP_ROLE][0].role, "主控");
        assert_eq!(item.values[BOARD_ROLE][0].value, json!(BOARD_MAKER));
        assert_eq!(item.values[TESTED][0].value, json!(false));
        assert_eq!(item.quantities.get(PLACE), Some(&0));
        let link = &s.attachments[&format!("{BOARD}/{FILE}")];
        assert_eq!((link.purpose.as_str(), link.revision), ("接线", 2));
        assert_eq!(s.files[FILE].relative_path, MANUAL_PATH);
        assert_eq!(std::fs::read(&manual).unwrap(), b"abc");
        let draft = &s.drafts[DRAFT];
        assert_eq!(
            (
                draft.definition_id.as_str(),
                draft.definition_revision,
                draft.source.as_str(),
                draft.revision
            ),
            (BOARDS, 3, LEGACY_ROLE, 4)
        );
        assert_eq!(draft.rows[BOARD].revision, 7);
        assert_eq!(draft.rows[BOARD].targets, [vec![BOARD_ROLE]]);
    }

    {
        let db = Database::open(&path).unwrap();
        let tx = db.begin_read().unwrap();
        assert_eq!(schema_entries(&tx), BTreeMap::from([("schema".into(), 1)]));
        let receipts = tx
            .open_table(TableDefinition::<&str, &str>::new(
                "classification_receipts",
            ))
            .unwrap();
        assert_eq!(
            receipts.get(SAVED_REQUEST).unwrap().unwrap().value(),
            json!(["legacy-request-digest",{"definition_id":BOARDS,"item_ids":[BOARD]}])
                .to_string()
        );
    }
    // A preserved draft must still resolve its captured source, destination, and revisions.
    let store = Store::open(&path).unwrap();
    store
        .apply_batch(crate::organize::Batch {
            id: DRAFT.into(),
            revision: 4,
            items: [BOARD.to_owned()].into_iter().collect(),
        })
        .unwrap();
    let applied = store.snapshot().unwrap();
    assert!(!applied.drafts.contains_key(DRAFT));
    let values = &applied.items[BOARD].values;
    assert!(!values.contains_key(LEGACY_ROLE));
    assert_eq!(values[BOARD_ROLE][0].value, json!(BOARD_MAKER));
    assert_eq!(values[CHIP_ROLE][0].value, json!(CHIP_MAKER));
}

#[test]
fn mixed_schema_six_and_old_inventory_tables_are_preserved_on_refusal() {
    let temp = Temp::new();
    std::fs::create_dir_all(&temp.0).unwrap();
    let path = temp.0.join("inventory.redb");
    write_schema_six(Database::create(&path).unwrap());
    let old_record = json!({"id":BOARD,"name":"旧表里的记录","revision":1});
    {
        let db = Database::open(&path).unwrap();
        let tx = db.begin_write().unwrap();
        rows(&tx, "items", &[(BOARD, old_record.clone())]);
        tx.commit().unwrap();
    }
    let error = Store::open(&path).err().expect("refuse ambiguous layout");
    assert!(
        format!("{error:#}").contains("数据库格式不兼容"),
        "{error:#}"
    );
    let db = Database::open(&path).unwrap();
    let tx = db.begin_read().unwrap();
    assert_eq!(schema_entries(&tx), BTreeMap::from([("schema".into(), 6)]));
    let original = tx
        .open_table(TableDefinition::<&str, &str>::new("items"))
        .unwrap();
    assert_eq!(
        original.get(BOARD).unwrap().unwrap().value(),
        old_record.to_string()
    );
    let current = tx
        .open_table(TableDefinition::<&str, &str>::new("records"))
        .unwrap();
    let current: serde_json::Value =
        serde_json::from_str(current.get(BOARD).unwrap().unwrap().value()).unwrap();
    assert_eq!(current["revision"], 7);
}

#[test]
fn schema_six_invalid_rows_never_reset_the_version() {
    let temp = Temp::new();
    std::fs::create_dir_all(&temp.0).unwrap();
    let path = temp.0.join("inventory.redb");
    write_schema_six(Database::create(&path).unwrap());
    {
        let db = Database::open(&path).unwrap();
        let tx = db.begin_write().unwrap();
        // All tables and decodable records exist, but this would make the
        // general reference point to an unknown object.
        rows(&tx, "record_references", &[(BOARD, json!([SAVED_REQUEST]))]);
        tx.commit().unwrap();
    }
    let error = Store::open(&path)
        .err()
        .expect("invalid reference must prevent reset");
    assert!(format!("{error:#}").contains("校验失败"), "{error:#}");
    let db = Database::open(&path).unwrap();
    let tx = db.begin_read().unwrap();
    assert_eq!(schema_entries(&tx), BTreeMap::from([("schema".into(), 6)]));
    let refs = tx
        .open_table(TableDefinition::<&str, &str>::new("record_references"))
        .unwrap();
    assert_eq!(
        refs.get(BOARD).unwrap().unwrap().value(),
        json!([SAVED_REQUEST]).to_string()
    );
    let original = tx
        .open_table(TableDefinition::<(&str, &str, &str), &str>::new(
            "kind_values",
        ))
        .unwrap();
    assert_eq!(
        original
            .get((BOARD, BOARDS, TESTED))
            .unwrap()
            .unwrap()
            .value(),
        json!([{"value":false}]).to_string()
    );
}

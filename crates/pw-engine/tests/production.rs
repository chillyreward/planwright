//! Stage 6 through the commands: prices in, cut list, sheets, quote and exports out.

#![allow(clippy::unwrap_used, clippy::panic)] // test helpers outside #[test] functions

use pw_engine::Session;
use serde_json::{Value, json};

fn kitchen_flat() -> Session {
    let script: Value = serde_json::from_str(include_str!("../../../examples/kitchen-flat.json")).unwrap();
    let steps: Vec<(String, Value)> = script["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["cmd"].as_str().unwrap().to_owned(), s["params"].clone()))
        .collect();
    let mut s = Session::new();
    s.batch(&steps).unwrap();
    s
}

#[test]
fn prices_go_in_change_by_entry_and_come_out_again() {
    let mut s = kitchen_flat();
    s.execute(
        "price.set",
        &json!({ "boards": [{ "material": "white-melamine", "thickness": 18, "perSheet": 6400 }], "hardware": { "hinge": 300 }, "vatPercent": 16 }),
    )
    .unwrap();
    s.execute(
        "price.set",
        &json!({ "boards": [{ "material": "white-melamine", "thickness": 18, "perSheet": 6500 }] }),
    )
    .unwrap();
    let list = s.execute("price.list", &json!({})).unwrap();
    assert_eq!(list["boards"].as_array().unwrap().len(), 1);
    assert_eq!(list["boards"][0]["perSheet"], 6500);
    assert_eq!(list["hardware"]["hinge"], 300);
    // null removes a price; undo brings it back.
    s.execute("price.set", &json!({ "hardware": { "hinge": null } }))
        .unwrap();
    assert!(s.execute("price.list", &json!({})).unwrap()["hardware"]["hinge"].is_null());
    s.execute("undo", &json!({})).unwrap();
    assert_eq!(
        s.execute("price.list", &json!({})).unwrap()["hardware"]["hinge"],
        300
    );
    // Export and import into another design: the same list.
    let text = s.execute("price.export", &json!({})).unwrap()["json"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut other = Session::new();
    other
        .execute(
            "price.import",
            &json!({ "list": serde_json::from_str::<Value>(&text).unwrap() }),
        )
        .unwrap();
    assert_eq!(
        other.execute("price.list", &json!({})).unwrap(),
        s.execute("price.list", &json!({})).unwrap()
    );
}

#[test]
fn bad_settings_are_refused_and_change_nothing() {
    let mut s = kitchen_flat();
    let before = s.document().clone();
    assert!(s.execute("production.set", &json!({ "kerf": 30 })).is_err());
    assert!(s.execute("price.set", &json!({ "vatPercent": 160 })).is_err());
    assert!(
        s.execute("price.set", &json!({ "hardware": { "handle": -5 } }))
            .is_err()
    );
    assert_eq!(s.document(), &before);
    s.execute("production.set", &json!({ "sheet": [1220, 2440], "kerf": 3 }))
        .unwrap();
    assert_eq!(
        s.document().production.sheet,
        [2440, 1220],
        "length first, whichever way it was typed"
    );
}

#[test]
fn the_cut_list_quote_and_pack_agree() {
    let mut s = kitchen_flat();
    let sample: Value =
        serde_json::from_str(include_str!("../../../examples/price-list.sample.json")).unwrap();
    s.execute("price.import", &json!({ "list": sample })).unwrap();
    let cut = s.execute("cutlist.get", &json!({})).unwrap();
    let rows: usize = cut["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["rows"].as_array().unwrap())
        .map(|r| r["qty"].as_u64().unwrap() as usize)
        .sum();
    assert_eq!(rows, cut["parts"].as_u64().unwrap() as usize);
    assert!(cut["unplaced"].as_array().unwrap().is_empty());
    let q = s.execute("quote.get", &json!({})).unwrap();
    let sum: i64 = q["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["amount"].as_i64())
        .sum();
    assert_eq!(q["subtotal"].as_i64().unwrap(), sum);
    assert_eq!(
        q["total"].as_i64().unwrap(),
        sum + q["markup"].as_i64().unwrap() + q["vat"].as_i64().unwrap()
    );
    // The sample list has no price for the sage fronts: they are named, not guessed.
    assert!(
        q["missingPrices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m.as_str().unwrap().contains("Client sage"))
    );
    let pack = s
        .execute(
            "export.production",
            &json!({ "title": "Example flat", "date": "2026-12-26" }),
        )
        .unwrap();
    let titles: Vec<&str> = pack["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    assert_eq!(titles.first(), Some(&"Cut list"));
    assert_eq!(titles.last(), Some(&"Quote"));
    let layouts = titles.iter().filter(|t| t.starts_with("Sheet ")).count();
    assert_eq!(layouts as u64, cut["sheets"].as_u64().unwrap());
    let csv = s.execute("export.cutlist", &json!({})).unwrap()["csv"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        csv.lines().count() - 1,
        cut["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["rows"].as_array().unwrap().len())
            .sum::<usize>()
    );
}

#[test]
fn a_schema_3_design_opens_with_the_standard_sheet_and_no_prices() {
    let mut s = kitchen_flat();
    let mut v: Value = serde_json::from_str(&s.document().to_json().unwrap()).unwrap();
    v["schemaVersion"] = json!(3);
    v.as_object_mut().unwrap().remove("production");
    let mut t = Session::new();
    t.open_text(&v.to_string(), None).unwrap();
    assert_eq!(t.document().production, pw_doc::production::Production::default());
    assert_eq!(t.document().schema_version, pw_doc::SCHEMA_VERSION);
    let _ = s.execute("doc.info", &json!({}));
}

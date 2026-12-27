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

#[test]
fn board_sizes_offcuts_terms_and_cut_outs_through_the_commands() {
    let mut s = kitchen_flat();
    let before = s.execute("cutlist.get", &json!({})).unwrap();
    // Another size for white board: every white sheet takes it.
    s.execute(
        "production.set",
        &json!({ "sheets": [{ "material": "white-melamine", "thickness": 18, "size": [2800, 2070] }], "offcutMin": [400, 150] }),
    )
    .unwrap();
    let after = s.execute("cutlist.get", &json!({})).unwrap();
    for l in after["layouts"].as_array().unwrap() {
        let want = if l["material"] == "white-melamine" && l["thickness"] == 18 {
            json!([2800, 2070])
        } else {
            json!([2440, 1220])
        };
        assert_eq!(l["size"], want);
        for o in l["offcuts"].as_array().unwrap() {
            let (w, h) = (o["w"].as_i64().unwrap(), o["h"].as_i64().unwrap());
            assert!(w.max(h) >= 400 && w.min(h) >= 150, "{o}");
        }
    }
    assert!(after["sheets"].as_u64() <= before["sheets"].as_u64());
    // A size for a material that does not exist is refused and changes nothing.
    let rev = s.revision();
    assert!(
        s.execute(
            "production.set",
            &json!({ "sheets": [{ "material": "unobtainium", "size": [2800, 2070] }] })
        )
        .is_err()
    );
    assert_eq!(s.revision(), rev);

    // Quote terms and labels.
    s.execute(
        "quote.setTerms",
        &json!({ "client": "Wanjiku", "reference": "Q-0001", "discountPercent": 5, "depositPercent": 60, "terms": "Balance on fitting." }),
    )
    .unwrap();
    s.execute(
        "price.set",
        &json!({ "banding": [{ "material": "white-melamine", "perMetre": 40, "label": "1 mm PVC, white" }], "worktopCutout": 1500 }),
    )
    .unwrap();
    // A label alone keeps the price.
    s.execute(
        "price.set",
        &json!({ "banding": [{ "material": "white-melamine", "label": "2 mm PVC, white" }] }),
    )
    .unwrap();
    let list = s.execute("price.list", &json!({})).unwrap();
    assert_eq!(list["banding"][0]["perMetre"], 40);
    assert_eq!(list["banding"][0]["label"], "2 mm PVC, white");
    let q = s.execute("quote.get", &json!({})).unwrap();
    assert_eq!(q["discountPercent"], 5);
    assert_eq!(q["terms"]["client"], "Wanjiku");
    assert!(
        q["lines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["item"].as_str().unwrap().contains("2 mm PVC, white"))
    );
    assert!(
        s.execute("quote.setTerms", &json!({ "depositPercent": 120 }))
            .is_err()
    );

    // A sink in the first worktop: in the quote, drawn on the plan; one too close to the edge is
    // refused.
    let items = s.execute("item.list", &json!({})).unwrap();
    let top = items["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["is"] == "worktop" && i["width"].as_i64().unwrap_or(0) >= 1200)
        .map(|i| i["item"].as_str().unwrap().to_owned())
        .unwrap();
    s.execute(
        "worktop.addCutout",
        &json!({ "item": top, "kind": "sink", "width": 760, "depth": 440 }),
    )
    .unwrap();
    let q = s.execute("quote.get", &json!({})).unwrap();
    let line = q["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["item"].as_str().unwrap().starts_with("Worktop cut-outs"))
        .cloned()
        .unwrap();
    assert_eq!(
        (line["qty"].clone(), line["amount"].clone()),
        (json!("1"), json!(1500))
    );
    let rev = s.revision();
    assert!(
        s.execute(
            "worktop.updateCutout",
            &json!({ "item": top, "index": 0, "y": 5 })
        )
        .is_err()
    );
    assert_eq!(s.revision(), rev);
    let svg = s.execute("export.svg", &json!({})).unwrap()["svg"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!svg.is_empty());
    s.execute("worktop.deleteCutout", &json!({ "item": top, "index": 0 }))
        .unwrap();
    s.execute("undo", &json!({})).unwrap();
    let pdf = s
        .execute("export.production", &json!({ "date": "2026-12-27" }))
        .unwrap();
    assert!(pdf["pdf"].as_str().is_none_or(|p| !p.is_empty()));
}

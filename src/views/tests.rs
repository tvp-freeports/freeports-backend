//! The views on `tiny`, as the JSON the frontends receive; values from `tests/fixtures/README.md`.

use serde_json::{Value, json};

use super::*;
use crate::testing::{model, tiny_bare, tiny_without};

fn default(m: &Model) -> Vec<String> {
    m.target_lists.clone()
}

fn value<T: serde::Serialize>(v: T) -> Value {
    serde_json::to_value(v).unwrap()
}

fn find<'a>(rows: &'a Value, key: &str, wanted: Value) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r[key] == wanted)
        .unwrap_or_else(|| panic!("no {key} = {wanted}"))
}

fn has_warning(envelope: &Value, needle: &str) -> bool {
    envelope["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|w| w.as_str().unwrap().contains(needle))
}

mod envelope {
    use super::*;

    #[test]
    fn lists_coverage_and_warnings_travel_with_the_data() {
        let m = model("tiny");
        let v = value(funds(&m, default(&m)));
        assert_eq!(v["lists"], json!(["L1", "L2"]));
        assert_eq!(
            v["coverage"],
            json!({"holdings": 9, "without_adjusted_value": 1})
        );
        assert!(v["warnings"].is_array());
    }

    #[test]
    fn the_selection_is_echoed() {
        let m = model("tiny");
        let v = value(funds(&m, vec!["L2".into()]));
        assert_eq!(v["lists"], json!(["L2"]));
        assert_eq!(v["coverage"]["holdings"], 6);
    }
}

mod lists_and_reports {
    use super::*;

    #[test]
    fn every_list_of_the_input_database() {
        let m = model("tiny");
        let v = value(lists(&m, default(&m)));
        assert_eq!(
            v["data"],
            json!([
                {"name": "L1", "institution": "UN", "date": "2025-01-01", "companies": 2, "in_target": true},
                {"name": "L2", "institution": "NGO", "date": "2025-02-01", "companies": 2, "in_target": true},
                {"name": "L3", "institution": "NGO", "date": "2025-03-01", "companies": 1, "in_target": false},
            ])
        );
    }

    #[test]
    fn every_report() {
        let m = model("tiny");
        let v = value(reports(&m, default(&m)));
        assert_eq!(
            v["data"],
            json!([
                {"report": "R1", "date": "2025-12-31", "format": "FMT-A", "funds": 2, "holdings": 5},
                {"report": "R2", "date": "2025-06-30", "format": "FMT-B", "funds": 1, "holdings": 4},
            ])
        );
        assert!(v["warnings"].as_array().unwrap().is_empty());
    }

    #[test]
    fn reports_without_reports_csv() {
        let m = tiny_without(&["reports.csv"]);
        let v = value(reports(&m, default(&m)));
        assert_eq!(v["data"][0]["date"], Value::Null);
        assert!(has_warning(
            &v,
            "`reports.csv` is not in the additional source"
        ));
    }
}

mod funds_view {
    use super::*;

    #[test]
    fn fund_one_completely() {
        let m = model("tiny");
        let v = value(funds(&m, default(&m)));
        assert_eq!(
            v["data"][0],
            json!({
                "fund_id": 1,
                "name": "FUND ONE",
                "report": "R1",
                "report_date": "2025-12-31",
                "format": "FMT-A",
                "management_company": "Manager A",
                "investment_managers": ["Advisor C"],
                "fund_group": "G-EQUITY",
                "banking_groups": ["Bank X"],
                "sfdr": "Art. 8",
                "currency": "EUR",
                "total_net_assets": 2000000.0,
                "total_net_assets_eur": 2020000.0,
                "exposure": 30000.0,
                "exposure_pct": 0.015,
                "exposure_eur": 34900.0,
                "holdings": 3,
                "companies": 3,
                "by_list": {
                    "L1": {"exposure": 30000.0, "exposure_pct": 0.015, "exposure_eur": 30300.0, "holdings": 2},
                    "L2": {"exposure": 20000.0, "exposure_pct": 0.01, "exposure_eur": 24800.0, "holdings": 2},
                },
            })
        );
    }

    #[test]
    fn by_list_follows_the_selection() {
        let m = model("tiny");
        let v = value(funds(&m, vec!["L2".into()]));
        let keys: Vec<_> = v["data"][0]["by_list"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(keys, ["L2"]);
        assert_eq!(v["data"][0]["exposure"], 20000.0);
    }

    #[test]
    fn warnings_name_the_holdings_left_out() {
        let m = model("tiny");
        let v = value(funds(&m, default(&m)));
        assert!(
            has_warning(&v, "investment 3 (USD, fund 1 in EUR)"),
            "{}",
            v["warnings"]
        );
        assert!(
            has_warning(&v, "1 of 9 listed holdings has no adjusted value"),
            "{}",
            v["warnings"]
        );
        assert!(has_warning(&v, "investment 10"));
    }

    #[test]
    fn with_every_additional_file_absent_the_optional_fields_are_null() {
        let m = tiny_bare();
        let v = value(funds(&m, default(&m)));
        let one = &v["data"][0];
        for field in [
            "report_date",
            "format",
            "fund_group",
            "total_net_assets_eur",
            "exposure_eur",
        ] {
            assert_eq!(one[field], Value::Null, "{field}");
        }
        assert_eq!(one["banking_groups"], json!([]));
        // without run.json every list is a target, L3 too: Delta's 4 000 joins in
        assert_eq!(v["lists"], json!(["L1", "L2", "L3"]));
        assert_eq!(one["exposure"], 34000.0);
        for file in FUND_FILES {
            assert!(has_warning(&v, &format!("`{file}`")), "{file}");
        }
    }

    #[test]
    fn each_additional_file_absent_alone() {
        for (file, field, expected) in [
            ("reports.csv", "report_date", Value::Null),
            ("fund_grouping.csv", "fund_group", Value::Null),
            ("banking_groups_to_funds.csv", "banking_groups", json!([])),
            ("adjusted_values.csv", "exposure_eur", Value::Null),
            (
                "adjusted_fund_assets.csv",
                "total_net_assets_eur",
                Value::Null,
            ),
        ] {
            let m = tiny_without(&[file]);
            let v = value(funds(&m, default(&m)));
            assert_eq!(v["data"][0][field], expected, "{file}");
            assert!(has_warning(&v, &format!("`{file}`")), "{file}");
            // everything else stays
            assert_eq!(v["data"][0]["exposure"], 30000.0, "{file}");
        }
    }

    #[test]
    fn one_fund_with_history_and_name_changes() {
        let m = model("tiny");
        let v = value(fund(&m, default(&m), 2).unwrap());
        assert_eq!(v["data"]["fund_id"], 2);
        assert_eq!(v["data"]["exposure_pct"], 0.02);
        assert_eq!(
            v["data"]["name_changes"],
            json!([{"from": "2025-03-01", "type_of_event": "RENAMING", "old_name": "FUND 2 OLD", "report": "R1", "report_page": 20}])
        );
        assert_eq!(v["data"]["assets_history"][0]["total_net_assets"], 500000.0);
        assert_eq!(
            v["coverage"],
            json!({"holdings": 2, "without_adjusted_value": 0})
        );
    }

    #[test]
    fn an_unknown_fund_is_404() {
        let m = model("tiny");
        let e = fund(&m, default(&m), 99).unwrap_err();
        assert_eq!(e.status, axum::http::StatusCode::NOT_FOUND);
        assert!(e.message.contains("99"), "{}", e.message);
    }

    #[test]
    fn the_listed_holdings_of_a_fund() {
        let m = model("tiny");
        let v = value(fund_holdings(&m, default(&m), 1).unwrap());
        let ids: Vec<_> = v["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h["investment_id"].clone())
            .collect();
        // Delta (4) is only in L3
        assert_eq!(ids, [json!(1), json!(2), json!(3)]);
        assert_eq!(
            v["data"][1],
            json!({
                "investment_id": 2,
                "report": "R1",
                "report_page": 11,
                "triggering_text": "BETA CORP, CLASS A",
                "investee": "Beta",
                "lists": ["L1", "L2"],
                "financial_instrument": "EQUITY",
                "nominal_quantity": 50.0,
                "market_value": 20000.0,
                "currency": "EUR",
                "pct_net_assets": 0.01,
                "market_value_eur": 20200.0,
                "maturity": null,
                "interest_rate": null,
            })
        );
    }

    #[test]
    fn bonds_carry_their_details() {
        let m = model("tiny");
        let v = value(fund_holdings(&m, default(&m), 3).unwrap());
        let bond = find(&v["data"], "investment_id", json!(8));
        assert_eq!(bond["maturity"], "2029-06-30");
        assert_eq!(bond["interest_rate"], 0.02);
    }
}

mod groups_view {
    use super::*;

    #[test]
    fn banking_groups_with_covered_sums() {
        let m = model("tiny");
        let v = value(groups(&m, default(&m), true).unwrap());
        let y = find(&v["data"], "name", json!("Bank Y"));
        assert_eq!(y["details"], json!({"Country": "FR"}));
        assert_eq!(y["funds"], 2);
        assert_eq!(y["exposure_eur"], 19760.0);
        assert_eq!(y["total_net_assets_eur"], 505000.0);
        assert_eq!(y["exposure_pct"], 0.02);
        assert_eq!(
            y["covered"],
            json!({"funds": 1, "exposure_eur": 10100.0, "total_net_assets_eur": 505000.0})
        );
        assert_eq!(
            (y["holdings"].clone(), y["companies"].clone()),
            (json!(6), json!(3))
        );
        assert_eq!(y["by_list"]["L1"]["exposure_eur"], 16360.0);
        assert_eq!(y["by_list"]["L1"]["exposure_pct"], 0.016);
    }

    #[test]
    fn fund_groups_have_no_details_field() {
        let m = model("tiny");
        let v = value(groups(&m, default(&m), false).unwrap());
        let equity = find(&v["data"], "name", json!("G-EQUITY"));
        assert!(equity.get("details").is_none());
        // funds 1 and 3: 34 900 + 9 660; only fund 1 covered
        assert_eq!(equity["exposure_eur"], 44560.0);
        assert_eq!(equity["covered"]["funds"], 1);
        assert_eq!(equity["exposure_pct"], 34900.0 / 2020000.0);
    }

    #[test]
    fn an_undescribed_banking_group_has_null_details() {
        let m = tiny_without(&["banking_groups.csv"]);
        let v = value(groups(&m, default(&m), true).unwrap());
        assert_eq!(v["data"][0]["details"], Value::Null);
        assert!(has_warning(&v, "`banking_groups.csv`"));
    }

    #[test]
    fn without_the_mapping_the_group_views_are_503() {
        let m = tiny_without(&["banking_groups_to_funds.csv"]);
        let e = groups(&m, default(&m), true).unwrap_err();
        assert_eq!(e.status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            e.message.contains("`banking_groups_to_funds.csv`"),
            "{}",
            e.message
        );
        let m = tiny_without(&["fund_grouping.csv"]);
        let e = group(&m, default(&m), false, "G-EQUITY").unwrap_err();
        assert!(e.message.contains("`fund_grouping.csv`"), "{}", e.message);
    }

    #[test]
    fn one_group_with_its_funds_and_companies() {
        let m = model("tiny");
        let v = value(group(&m, default(&m), true, "Bank X").unwrap());
        assert_eq!(v["data"]["exposure_eur"], 45000.0);
        let members: Vec<_> = v["data"]["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["fund_id"].clone())
            .collect();
        assert_eq!(members, [json!(1), json!(2)]);
        let top: Vec<_> = v["data"]["top_companies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["name"].as_str().unwrap().to_owned(),
                    c["exposure_eur"].as_f64().unwrap(),
                )
            })
            .collect();
        // Beta 20 200 + 8 080, Alpha 10 100, Gamma 4 600 + 2 020
        assert_eq!(
            top,
            [
                ("Beta".into(), 28280.0),
                ("Alpha".into(), 10100.0),
                ("Gamma".into(), 6620.0)
            ]
        );
        assert_eq!(
            v["coverage"],
            json!({"holdings": 5, "without_adjusted_value": 0})
        );
    }

    #[test]
    fn an_unknown_group_is_404_listing_the_groups() {
        let m = model("tiny");
        let e = group(&m, default(&m), true, "Bank Z").unwrap_err();
        assert_eq!(e.status, axum::http::StatusCode::NOT_FOUND);
        assert!(e.message.contains("Bank X, Bank Y"), "{}", e.message);
    }
}

mod companies_view {
    use super::*;

    #[test]
    fn every_held_company() {
        let m = model("tiny");
        let v = value(companies(&m, default(&m)));
        assert_eq!(
            v["data"][0],
            json!({"name": "Alpha", "lists": ["L1"], "exposure_eur": 12860.0, "funds": 2, "banking_groups": 2, "holdings": 3})
        );
        assert_eq!(v["data"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn one_company_and_who_holds_it() {
        let m = model("tiny");
        let v = value(company(&m, default(&m), "Gamma").unwrap());
        assert_eq!(v["data"]["exposure_eur"], 8000.0);
        assert_eq!(
            v["data"]["held_by"][1],
            json!({"fund_id": 2, "fund_name": "FUND TWO", "banking_groups": ["Bank X", "Bank Y"], "investment_id": 6, "market_value": 2000.0, "currency": "EUR", "market_value_eur": 2020.0})
        );
    }

    #[test]
    fn a_company_outside_the_selection_is_404() {
        let m = model("tiny");
        let e = company(&m, vec!["L2".into()], "Alpha").unwrap_err();
        assert_eq!(e.status, axum::http::StatusCode::NOT_FOUND);
        assert!(company(&m, default(&m), "Nobody").is_err());
    }

    #[test]
    fn a_listed_company_that_is_not_held_answers_with_zeros() {
        let mut m = model("tiny");
        m.holdings
            .retain(|h| h.investee.as_deref() != Some("Gamma"));
        let v = value(company(&m, default(&m), "Gamma").unwrap());
        assert_eq!(v["data"]["holdings"], 0);
        assert_eq!(v["data"]["exposure_eur"], 0.0);
        assert_eq!(v["data"]["held_by"], json!([]));
    }

    #[test]
    fn without_mapping_banking_groups_are_null() {
        let m = tiny_without(&["banking_groups_to_funds.csv"]);
        let v = value(companies(&m, default(&m)));
        assert_eq!(v["data"][0]["banking_groups"], Value::Null);
        assert!(has_warning(&v, "`banking_groups_to_funds.csv`"));
    }
}

mod real {
    use super::*;

    #[test]
    fn every_view_answers() {
        let m = model("real");
        let d = default(&m);
        assert_eq!(
            value(funds(&m, d.clone()))["data"]
                .as_array()
                .unwrap()
                .len(),
            23
        );
        assert!(
            !value(groups(&m, d.clone(), true).unwrap())["data"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(
            !value(groups(&m, d.clone(), false).unwrap())["data"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(
            !value(companies(&m, d.clone()))["data"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        for f in &m.funds {
            fund(&m, d.clone(), f.id).unwrap();
            fund_holdings(&m, d.clone(), f.id).unwrap();
        }
        for g in m.banking_groups.as_ref().unwrap() {
            group(&m, d.clone(), true, &g.name).unwrap();
        }
    }
}

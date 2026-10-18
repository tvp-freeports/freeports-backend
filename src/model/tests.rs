use super::*;
use crate::testing::{model, tiny_bare, tiny_without};

fn names(groups: &[Group]) -> Vec<(&str, Vec<i64>)> {
    groups
        .iter()
        .map(|g| (g.name.as_str(), g.fund_ids.clone()))
        .collect()
}

mod holdings {
    use super::*;

    #[test]
    fn every_holding_in_file_order_with_its_adjusted_value() {
        let m = model("tiny");
        let ids: Vec<i64> = m.holdings.iter().map(|h| h.id).collect();
        assert_eq!(ids, (1..=10).collect::<Vec<_>>());
        assert_eq!(m.holdings[2].market_value_eur, Some(4600.0));
        assert_eq!(m.holdings[9].market_value_eur, None);
    }

    #[test]
    fn every_column_is_carried() {
        let h = &model("tiny").holdings[1];
        assert_eq!(h.fund_id, Some(1));
        assert_eq!(h.report.as_deref(), Some("R1"));
        assert_eq!(h.report_page, Some(11));
        assert_eq!(h.triggering_text.as_deref(), Some("BETA CORP, CLASS A"));
        assert_eq!(h.investee.as_deref(), Some("Beta"));
        assert_eq!(h.financial_instrument.as_deref(), Some("EQUITY"));
        assert_eq!(h.nominal_quantity, Some(50.0));
        assert_eq!(h.market_value, Some(20000.0));
        assert_eq!(h.currency.as_deref(), Some("EUR"));
        assert_eq!(h.pct_net_assets, Some(0.01));
    }

    #[test]
    fn bonds_have_their_add_infos() {
        let m = model("tiny");
        assert_eq!(m.holdings[3].maturity.as_deref(), Some("2030-01-01"));
        assert_eq!(m.holdings[7].interest_rate, Some(0.02));
        assert_eq!(m.holdings[0].maturity, None);
    }

    #[test]
    fn without_adjusted_values_no_holding_has_one() {
        let m = tiny_without(&["adjusted_values.csv"]);
        assert!(m.holdings.iter().all(|h| h.market_value_eur.is_none()));
        assert!(!m.has("adjusted_values.csv"));
    }
}

mod funds {
    use super::*;

    #[test]
    fn the_latest_net_assets_and_their_currency() {
        let m = model("tiny");
        let one = m.fund(1).unwrap();
        assert_eq!(one.total_net_assets, Some(2_000_000.0));
        assert_eq!(one.currency.as_deref(), Some("EUR"));
        assert_eq!(m.fund(3).unwrap().currency.as_deref(), Some("USD"));
    }

    #[test]
    fn the_history_is_oldest_first() {
        let m = model("tiny");
        let dates: Vec<_> = m
            .fund(1)
            .unwrap()
            .assets_history
            .iter()
            .map(|r| r.date.clone())
            .collect();
        assert_eq!(
            dates,
            [Some("2024-12-31".into()), Some("2025-12-31".into())]
        );
        assert_eq!(
            m.fund(1).unwrap().assets_history[0].total_assets,
            Some(1_100_000.0)
        );
    }

    #[test]
    fn names_managers_classification() {
        let m = model("tiny");
        let one = m.fund(1).unwrap();
        assert_eq!(one.name.as_deref(), Some("FUND ONE"));
        assert_eq!(one.management_company.as_deref(), Some("Manager A"));
        assert_eq!(one.investment_managers, ["Advisor C"]);
        assert_eq!(one.sfdr.as_deref(), Some("Art. 8"));
        assert_eq!(m.fund(2).unwrap().sfdr, None);
        assert_eq!(
            m.fund(3).unwrap().management_company.as_deref(),
            Some("Manager B")
        );
    }

    #[test]
    fn report_date_and_format_from_reports_csv() {
        let m = model("tiny");
        let three = m.fund(3).unwrap();
        assert_eq!(three.report_date.as_deref(), Some("2025-06-30"));
        assert_eq!(three.format.as_deref(), Some("FMT-B"));
        let bare = tiny_without(&["reports.csv"]);
        assert_eq!(bare.fund(3).unwrap().report_date, None);
    }

    #[test]
    fn groups_of_a_fund() {
        let m = model("tiny");
        let two = m.fund(2).unwrap();
        assert_eq!(two.fund_group.as_deref(), Some("G-MIXED"));
        assert_eq!(two.banking_groups, ["Bank X", "Bank Y"]);
    }

    #[test]
    fn adjusted_net_assets() {
        let m = model("tiny");
        assert_eq!(m.fund(1).unwrap().total_net_assets_eur, Some(2_020_000.0));
        assert_eq!(m.fund(3).unwrap().total_net_assets_eur, None);
    }

    #[test]
    fn name_changes() {
        let m = model("tiny");
        let change = &m.fund(2).unwrap().name_changes[0];
        assert_eq!(change.old_name.as_deref(), Some("FUND 2 OLD"));
        assert_eq!(change.type_of_event.as_deref(), Some("RENAMING"));
        assert_eq!(change.from.as_deref(), Some("2025-03-01"));
        assert!(m.fund(1).unwrap().name_changes.is_empty());
    }
}

mod lists {
    use super::*;

    #[test]
    fn every_list_with_its_company_count() {
        let m = model("tiny");
        let lists: Vec<_> = m
            .lists
            .iter()
            .map(|l| (l.name.as_str(), l.companies))
            .collect();
        assert_eq!(lists, [("L1", 2), ("L2", 2), ("L3", 1)]);
        assert_eq!(m.lists[0].institution.as_deref(), Some("UN"));
        assert_eq!(m.target_lists, ["L1", "L2"]);
    }

    #[test]
    fn the_lists_of_a_company_in_list_order() {
        let m = model("tiny");
        assert_eq!(m.company_lists["Beta"], ["L1", "L2"]);
        assert_eq!(m.company_lists["Delta"], ["L3"]);
    }
}

mod groups {
    use super::*;

    #[test]
    fn banking_groups_with_their_details() {
        let m = model("tiny");
        let groups = m.banking_groups.as_ref().unwrap();
        assert_eq!(
            names(groups),
            [("Bank X", vec![1, 2]), ("Bank Y", vec![2, 3])]
        );
        assert_eq!(
            groups[0].details,
            Some(vec![("Country".to_owned(), Some("IT".to_owned()))])
        );
    }

    #[test]
    fn fund_groups() {
        let m = model("tiny");
        let groups = m.fund_groups.as_ref().unwrap();
        assert_eq!(
            names(groups),
            [("G-EQUITY", vec![1, 3]), ("G-MIXED", vec![2])]
        );
        assert_eq!(groups[0].details, None);
    }

    #[test]
    fn without_the_mapping_there_are_no_groups() {
        let m = tiny_without(&["banking_groups_to_funds.csv", "fund_grouping.csv"]);
        assert_eq!(m.banking_groups, None);
        assert_eq!(m.fund_groups, None);
        assert!(m.fund(2).unwrap().banking_groups.is_empty());
    }

    #[test]
    fn without_descriptions_groups_have_no_details() {
        let m = tiny_without(&["banking_groups.csv"]);
        let groups = m.banking_groups.unwrap();
        assert_eq!(groups[0].details, None);
        assert_eq!(groups.len(), 2);
    }

    #[test]
    fn orphan_funds_are_left_out_of_groups() {
        let m = Model::build(&crate::testing::dataset_with(
            "tiny",
            Some(&crate::testing::fixture("tiny-variants/orphans-additional")),
        ));
        for group in m
            .banking_groups
            .iter()
            .chain(m.fund_groups.iter())
            .flatten()
        {
            assert!(!group.fund_ids.contains(&77), "{}", group.name);
        }
    }

    #[test]
    fn a_fund_in_two_banking_groups_on_real() {
        let m = model("real");
        let six = m.fund(6).unwrap();
        assert_eq!(six.banking_groups.len(), 2);
    }
}

mod reports {
    use super::*;

    #[test]
    fn every_report_with_date_and_format() {
        let m = model("tiny");
        let reports: Vec<_> = m
            .reports
            .iter()
            .map(|r| (r.report.as_str(), r.format.as_deref()))
            .collect();
        assert_eq!(reports, [("R1", Some("FMT-A")), ("R2", Some("FMT-B"))]);
    }

    #[test]
    fn without_any_additional_source() {
        let m = tiny_bare();
        assert_eq!(m.reports.len(), 2);
        assert!(m.reports.iter().all(|r| r.date.is_none()));
        assert_eq!(m.target_lists, ["L1", "L2", "L3"]);
    }
}

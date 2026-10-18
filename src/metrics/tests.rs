//! The expected values are those of `tests/fixtures/README.md`, computed by hand.

use super::*;
use crate::testing::{model, tiny_bare, tiny_without};

fn lists(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

/// (exposure, exposure_pct, exposure_eur, holdings, companies) of funds 1–3.
type Row = (Option<f64>, Option<f64>, Option<f64>, usize, usize);

fn fund_rows(m: &Model, selected: &[&str]) -> Vec<Row> {
    let selection = Selection::new(m, lists(selected));
    let all = all_funds(m, &selection);
    (1..=3)
        .map(|id| {
            let f = &all[&id];
            (
                f.exposure,
                f.exposure_pct,
                f.exposure_eur,
                f.holdings,
                f.companies.len(),
            )
        })
        .collect()
}

fn group<'a>(m: &'a Model, selected: &[&str], name: &str) -> GroupFigures<'a> {
    let selection = Selection::new(m, lists(selected));
    let all = all_funds(m, &selection);
    let g = m
        .banking_groups
        .as_ref()
        .unwrap()
        .iter()
        .find(|g| g.name == name)
        .unwrap();
    group_figures(m, &g.fund_ids, &all)
}

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-12)
}

mod selection {
    use super::*;

    #[test]
    fn the_default_is_the_target_lists() {
        let m = model("tiny");
        assert_eq!(check_lists(&m, None), Ok(lists(&["L1", "L2"])));
    }

    #[test]
    fn comma_separated_names_without_repeats() {
        let m = model("tiny");
        assert_eq!(check_lists(&m, Some("L2,L1,L2")), Ok(lists(&["L2", "L1"])));
    }

    #[test]
    fn a_list_that_is_not_a_target_is_refused_saying_why() {
        let m = model("tiny");
        let e = check_lists(&m, Some("L1,L3")).unwrap_err();
        assert!(e.contains("`L3` is not a target list"), "{e}");
        assert!(e.contains("L1, L2"), "{e}");
        let e = check_lists(&m, Some("L9")).unwrap_err();
        assert!(e.contains("not a list of the input database"), "{e}");
    }

    #[test]
    fn an_empty_name_is_refused() {
        let m = model("tiny");
        for value in ["", "L1,", ",L1"] {
            assert!(
                check_lists(&m, Some(value))
                    .unwrap_err()
                    .contains("no empty name")
            );
        }
    }

    #[test]
    fn a_company_in_two_lists_is_selected_once() {
        let m = model("tiny");
        let s = Selection::new(&m, lists(&["L1", "L2"]));
        assert_eq!(m.holdings.iter().filter(|h| s.listed(h)).count(), 9);
        assert!(s.names("Beta"));
        assert!(!s.names("Delta"));
    }
}

mod funds {
    use super::*;

    #[test]
    fn default_lists() {
        let m = model("tiny");
        assert_eq!(
            fund_rows(&m, &["L1", "L2"]),
            [
                (Some(30_000.0), Some(0.015), Some(34_900.0), 3, 3),
                (Some(10_000.0), Some(0.02), Some(10_100.0), 2, 2),
                (Some(11_250.0), Some(0.0375), Some(9_660.0), 4, 3),
            ]
        );
    }

    #[test]
    fn l1_only() {
        let m = model("tiny");
        assert_eq!(
            fund_rows(&m, &["L1"]),
            [
                (Some(30_000.0), Some(0.015), Some(30_300.0), 2, 2),
                (Some(8_000.0), Some(0.016), Some(8_080.0), 1, 1),
                (Some(9_750.0), Some(0.0325), Some(8_280.0), 3, 2),
            ]
        );
    }

    #[test]
    fn l2_only() {
        let m = model("tiny");
        assert_eq!(
            fund_rows(&m, &["L2"]),
            [
                (Some(20_000.0), Some(0.01), Some(24_800.0), 2, 2),
                (Some(10_000.0), Some(0.02), Some(10_100.0), 2, 2),
                (Some(7_500.0), Some(0.025), Some(6_900.0), 2, 2),
            ]
        );
    }

    #[test]
    fn the_union_is_not_the_sum_of_the_lists() {
        let m = model("tiny");
        let both = fund_rows(&m, &["L1", "L2"])[0].0.unwrap();
        let sum = fund_rows(&m, &["L1"])[0].0.unwrap() + fund_rows(&m, &["L2"])[0].0.unwrap();
        assert_eq!((both, sum), (30_000.0, 50_000.0));
    }

    #[test]
    fn a_holding_in_another_currency_is_left_out_of_exposure_only() {
        let m = model("tiny");
        let s = Selection::new(&m, lists(&["L1", "L2"]));
        let all = all_funds(&m, &s);
        assert_eq!(all[&1].foreign, [3]);
        assert!(all[&3].foreign.is_empty());
        // ...but it is in exposure_eur: 10 100 + 20 200 + 4 600
        assert_eq!(all[&1].exposure_eur, Some(34_900.0));
    }

    #[test]
    fn uncovered_holdings_are_counted() {
        let m = model("tiny");
        let all = all_funds(&m, &Selection::new(&m, lists(&["L1", "L2"])));
        assert_eq!(all[&3].uncovered, [10]);
        assert!(all[&1].uncovered.is_empty());
    }

    #[test]
    fn without_adjusted_values_the_eur_figures_are_unknown() {
        let m = tiny_without(&["adjusted_values.csv"]);
        let all = all_funds(&m, &Selection::new(&m, lists(&["L1", "L2"])));
        assert_eq!(all[&1].exposure_eur, None);
        assert!(all[&3].uncovered.is_empty());
        assert_eq!(all[&1].exposure, Some(30_000.0));
    }

    #[test]
    fn a_fund_whose_listed_holdings_are_all_uncovered_has_no_eur_exposure() {
        let m = model("tiny");
        // with L1 only, fund 3 holds Alpha 7 (covered), Beta 8 (covered), Alpha 10 (uncovered);
        // build a selection where only investment 10 counts by removing the others' values
        let mut m2 = m.clone();
        for h in &mut m2.holdings {
            if h.fund_id == Some(3) {
                h.market_value_eur = None;
            }
        }
        let all = all_funds(&m2, &Selection::new(&m2, lists(&["L1"])));
        assert_eq!(all[&3].exposure_eur, None);
        assert_eq!(all[&3].uncovered, [7, 8, 10]);
    }

    #[test]
    fn a_fund_without_listed_holdings_has_zero_exposure() {
        let mut m = model("tiny");
        m.holdings.retain(|h| h.fund_id != Some(2));
        let all = all_funds(&m, &Selection::new(&m, lists(&["L1"])));
        assert_eq!(all[&2].exposure, Some(0.0));
        assert_eq!(all[&2].exposure_pct, Some(0.0));
        assert_eq!(all[&2].exposure_eur, Some(0.0));
        assert_eq!(all[&2].holdings, 0);
    }

    #[test]
    fn a_fund_without_net_assets_has_no_exposure() {
        let mut m = model("tiny");
        let fund = m.funds.iter_mut().find(|f| f.id == 2).unwrap();
        fund.currency = None;
        fund.total_net_assets = None;
        let all = all_funds(&m, &Selection::new(&m, lists(&["L1", "L2"])));
        assert_eq!((all[&2].exposure, all[&2].exposure_pct), (None, None));
        assert!(all[&2].foreign.is_empty());
        assert_eq!(all[&2].exposure_eur, Some(10_100.0));
    }
}

mod groups {
    use super::*;

    #[test]
    fn bank_x_default() {
        let m = model("tiny");
        let g = group(&m, &["L1", "L2"], "Bank X");
        assert_eq!(g.funds, 2);
        assert_eq!(g.exposure_eur, Some(45_000.0));
        assert_eq!(g.total_net_assets_eur, Some(2_525_000.0));
        assert!(close(g.exposure_pct, 45_000.0 / 2_525_000.0));
        assert_eq!(
            g.covered,
            Covered {
                funds: 2,
                exposure_eur: 45_000.0,
                total_net_assets_eur: 2_525_000.0
            }
        );
        assert_eq!((g.holdings, g.companies.len()), (5, 3));
    }

    #[test]
    fn bank_y_default_partial_coverage() {
        let m = model("tiny");
        let g = group(&m, &["L1", "L2"], "Bank Y");
        assert_eq!(g.exposure_eur, Some(19_760.0));
        assert_eq!(g.total_net_assets_eur, Some(505_000.0));
        // fund 3 lacks adjusted net assets: only fund 2 is covered
        assert_eq!(
            g.covered,
            Covered {
                funds: 1,
                exposure_eur: 10_100.0,
                total_net_assets_eur: 505_000.0
            }
        );
        assert_eq!(g.exposure_pct, Some(0.02));
        assert_eq!((g.holdings, g.companies.len()), (6, 3));
    }

    #[test]
    fn l1_only() {
        let m = model("tiny");
        let x = group(&m, &["L1"], "Bank X");
        assert_eq!(x.exposure_eur, Some(38_380.0));
        assert!(close(x.exposure_pct, 0.0152));
        assert_eq!((x.holdings, x.companies.len()), (3, 2));
        let y = group(&m, &["L1"], "Bank Y");
        assert_eq!(y.exposure_eur, Some(16_360.0));
        assert_eq!(y.exposure_pct, Some(0.016));
        assert_eq!((y.holdings, y.companies.len()), (4, 2));
    }

    #[test]
    fn a_fund_in_two_groups_counts_fully_in_each() {
        let m = model("tiny");
        let x = group(&m, &["L1", "L2"], "Bank X");
        let y = group(&m, &["L1", "L2"], "Bank Y");
        // fund 2's 10 100 is in both
        assert_eq!(x.exposure_eur.unwrap() + y.exposure_eur.unwrap(), 64_760.0);
    }

    #[test]
    fn without_adjusted_net_assets_there_is_no_percentage() {
        let m = tiny_without(&["adjusted_fund_assets.csv"]);
        let g = group(&m, &["L1", "L2"], "Bank X");
        assert_eq!(g.total_net_assets_eur, None);
        assert_eq!(g.exposure_pct, None);
        assert_eq!(g.covered.funds, 0);
        assert_eq!(g.exposure_eur, Some(45_000.0));
    }

    #[test]
    fn without_adjusted_values_there_is_no_eur_exposure() {
        let m = tiny_without(&["adjusted_values.csv"]);
        let g = group(&m, &["L1", "L2"], "Bank X");
        assert_eq!(g.exposure_eur, None);
        assert_eq!(g.exposure_pct, None);
        assert_eq!(g.total_net_assets_eur, Some(2_525_000.0));
    }
}

mod companies {
    use super::*;

    #[test]
    fn every_held_listed_company() {
        let m = model("tiny");
        let all = companies(&m, &Selection::new(&m, lists(&["L1", "L2"])));
        let rows: Vec<_> = all
            .iter()
            .map(|c| (c.name, c.exposure_eur, c.funds.len(), c.holdings.len()))
            .collect();
        assert_eq!(
            rows,
            [
                // Alpha: 10 100 + 2 760 (inv. 10 uncovered)
                ("Alpha", Some(12_860.0), 2, 3),
                ("Beta", Some(33_800.0), 3, 3),
                ("Gamma", Some(8_000.0), 3, 3),
            ]
        );
    }

    #[test]
    fn banking_groups_of_a_company() {
        let m = model("tiny");
        let all = companies(&m, &Selection::new(&m, lists(&["L1"])));
        let alpha = &all[0];
        // Alpha is in funds 1 (Bank X) and 3 (Bank Y)
        assert_eq!(alpha.banking_groups.as_ref().unwrap().len(), 2);
        let bare = tiny_bare();
        let all = companies(&bare, &Selection::new(&bare, lists(&["L1"])));
        assert_eq!(all[0].banking_groups, None);
        assert_eq!(all[0].exposure_eur, None);
    }

    #[test]
    fn the_selection_decides_which_companies() {
        let m = model("tiny");
        let names: Vec<_> = companies(&m, &Selection::new(&m, lists(&["L2"])))
            .iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["Beta", "Gamma"]);
    }
}

mod coverage_counts {
    use super::*;

    #[test]
    fn listed_holdings_and_those_without_adjusted_value() {
        let m = model("tiny");
        let s = Selection::new(&m, lists(&["L1", "L2"]));
        let c = coverage(m.holdings.iter().filter(|h| s.listed(h)));
        assert_eq!(
            c,
            Coverage {
                holdings: 9,
                without_adjusted_value: 1
            }
        );
    }
}

mod real {
    use super::*;

    #[test]
    fn every_fund_and_group_computes() {
        let m = model("real");
        let s = Selection::new(&m, m.target_lists.clone());
        let all = all_funds(&m, &s);
        assert_eq!(all.len(), 23);
        for g in m.banking_groups.as_ref().unwrap() {
            let figures = group_figures(&m, &g.fund_ids, &all);
            if let Some(pct) = figures.exposure_pct {
                assert!((0.0..=1.0).contains(&pct), "{}: {pct}", g.name);
            }
        }
        // fund 23 has no adjusted net assets, investment 1 no adjusted value
        assert_eq!(m.fund(23).unwrap().total_net_assets_eur, None);
        assert!(all.values().any(|f| f.uncovered.contains(&1)));
    }
}

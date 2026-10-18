//! The query grammar of `/data/{class}/{table}` (`docs/api.md`): the horizontal-filtering,
//! `select`, `order`, `limit`/`offset` conventions of PostgREST, plus `join` for what PostgREST
//! does with foreign keys the files do not declare.
//!
//! Two steps, so that each can be tested alone: [`parse`] turns the query parameters into a
//! [`QueryPlan`] checking only their form; [`QueryPlan::apply`] runs the plan against the tables,
//! and that is where columns, tables and types are checked, because only then are they known.

mod apply;

use std::fmt;

use crate::catalog::Class;

pub use apply::{Answer, ApplyError, Tables, type_name};

/// A query that cannot be answered, in words that say how to fix it. Always the caller's fault
/// (`400`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryError(pub String);

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for QueryError {}

fn invalid(message: impl Into<String>) -> QueryError {
    QueryError(message.into())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Join {
    pub class: Class,
    pub table: String,
    pub left: String,
    pub right: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JoinHow {
    #[default]
    Inner,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Eq,
    Neq,
    Gt,
    Gte,
    Lt,
    Lte,
    /// `*` is the wildcard.
    Like,
    /// `like`, ignoring case.
    Ilike,
    In,
    IsNull,
}

const OPERATORS: &str = "eq, neq, gt, gte, lt, lte, like, ilike, in, is";

/// A filter on one column: `<column>=[not.]<op>.<value>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    pub column: String,
    pub negated: bool,
    pub op: Op,
    /// Empty for `is.null`, the alternatives for `in`, one value otherwise.
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggFn {
    Sum,
    Avg,
    Min,
    Max,
    Count,
}

impl AggFn {
    const ALL: [(&'static str, Self); 5] = [
        ("sum", Self::Sum),
        ("avg", Self::Avg),
        ("min", Self::Min),
        ("max", Self::Max),
        ("count", Self::Count),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(_, f)| *f == self)
            .map(|(name, _)| *name)
            .expect("every function is in ALL")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    Column(String),
    /// `<column>.<fn>()`, or `count()` with no column: the number of rows.
    Aggregate {
        func: AggFn,
        column: Option<String>,
    },
}

/// One item of `select`: `[<alias>:]<column>` or `[<alias>:][<column>.]<fn>()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectItem {
    pub alias: Option<String>,
    pub field: Field,
}

impl SelectItem {
    /// The name of the column this item produces: the alias, else the column, else the function
    /// (`sum`), as PostgREST names it.
    pub fn output_name(&self) -> &str {
        match (&self.alias, &self.field) {
            (Some(alias), _) => alias,
            (None, Field::Column(column)) => column,
            (None, Field::Aggregate { func, .. }) => func.name(),
        }
    }

    pub fn is_aggregate(&self) -> bool {
        matches!(self.field, Field::Aggregate { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderKey {
    pub column: String,
    pub descending: bool,
    pub nulls_last: bool,
}

/// Everything a query asks for, in the order it is applied.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryPlan {
    pub joins: Vec<Join>,
    pub join_how: JoinHow,
    pub filters: Vec<Filter>,
    /// Empty means `*`.
    pub select: Vec<SelectItem>,
    pub order: Vec<OrderKey>,
    pub offset: usize,
    pub limit: Option<usize>,
}

/// The parameters with a meaning of their own; any other parameter is a filter on the column it
/// names.
const RESERVED: [&str; 6] = ["select", "order", "limit", "offset", "join", "join_how"];
const REPEATABLE: [&str; 1] = ["join"];

/// Reads the query parameters, in the order given, into a plan. Only the form is checked here.
pub fn parse(params: &[(String, String)]) -> Result<QueryPlan, QueryError> {
    let mut plan = QueryPlan::default();
    let mut seen: Vec<&str> = Vec::new();
    for (key, value) in params {
        let Some(name) = RESERVED.iter().copied().find(|p| p == key) else {
            plan.filters.push(parse_filter(key, value)?);
            continue;
        };
        if !REPEATABLE.contains(&name) && seen.contains(&name) {
            return Err(invalid(format!("`{name}` may be given only once")));
        }
        seen.push(name);
        match name {
            "select" => plan.select = parse_select(value)?,
            "order" => plan.order = parse_order(value)?,
            "limit" => plan.limit = Some(count(name, value)?),
            "offset" => plan.offset = count(name, value)?,
            "join" => plan.joins.push(parse_join(value)?),
            "join_how" => plan.join_how = parse_join_how(value)?,
            _ => unreachable!("every reserved parameter is handled"),
        }
    }
    if seen.contains(&"join_how") && plan.joins.is_empty() {
        return Err(invalid("`join_how` needs at least one `join`"));
    }
    Ok(plan)
}

fn count(parameter: &str, value: &str) -> Result<usize, QueryError> {
    value.parse().map_err(|_| {
        invalid(format!(
            "`{parameter}` is \"{value}\", but it must be a whole number, 0 or more"
        ))
    })
}

/// `<column>=[not.]<op>.<value>`
fn parse_filter(column: &str, value: &str) -> Result<Filter, QueryError> {
    if column.is_empty() {
        return Err(invalid(format!(
            "a parameter has no name (\"={value}\"): a filter is `<column>=<op>.<value>`"
        )));
    }
    let (negated, rest) = match value.strip_prefix("not.") {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let Some((op_name, operand)) = rest.split_once('.') else {
        return Err(invalid(format!(
            "`{column}={value}` is not a filter: the form is `{column}=<op>.<value>`, e.g. \
             `{column}=eq.EUR`; the operators are {OPERATORS}, and `not.` before one negates it. \
             The parameters that are not filters are {}",
            RESERVED.join(", ")
        )));
    };
    let op = match op_name {
        "eq" => Op::Eq,
        "neq" => Op::Neq,
        "gt" => Op::Gt,
        "gte" => Op::Gte,
        "lt" => Op::Lt,
        "lte" => Op::Lte,
        "like" => Op::Like,
        "ilike" => Op::Ilike,
        "in" => Op::In,
        "is" => Op::IsNull,
        _ => {
            return Err(invalid(format!(
                "`{column}={value}` uses the operator `{op_name}`, but the operators are \
                 {OPERATORS}"
            )));
        }
    };
    let values = match op {
        Op::IsNull if operand == "null" => Vec::new(),
        Op::IsNull => {
            return Err(invalid(format!(
                "`{column}={value}`: `is` takes only `null` (`is.null`, `not.is.null`)"
            )));
        }
        Op::In => parse_list(column, value, operand)?,
        _ if operand.is_empty() => {
            return Err(invalid(format!(
                "`{column}={value}`: `{op_name}` needs a value; an empty cell has no value, so to \
                 find empty cells write `{column}=is.null`"
            )));
        }
        _ => vec![operand.to_owned()],
    };
    Ok(Filter {
        column: column.to_owned(),
        negated,
        op,
        values,
    })
}

/// The alternatives of `in`: `(a,b,"c,d")`, double quotes protecting commas and parentheses.
fn parse_list(column: &str, value: &str, operand: &str) -> Result<Vec<String>, QueryError> {
    let form = || {
        invalid(format!(
            "`{column}={value}`: the form of `in` is `in.(<value>,<value>,…)`, with double quotes \
             around a value that contains a comma, e.g. `in.(EUR,USD)`"
        ))
    };
    let inner = operand
        .strip_prefix('(')
        .and_then(|o| o.strip_suffix(')'))
        .ok_or_else(form)?;
    let mut values = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    for c in inner.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                was_quoted = true;
            }
            ',' if !quoted => {
                values.push((std::mem::take(&mut current), was_quoted));
                was_quoted = false;
            }
            _ => current.push(c),
        }
    }
    if quoted {
        return Err(form());
    }
    values.push((current, was_quoted));
    if values.iter().any(|(v, q)| v.is_empty() && !q) {
        return Err(invalid(format!(
            "`{column}={value}`: a value of `in` is empty; to find empty cells write \
             `{column}=is.null`"
        )));
    }
    Ok(values.into_iter().map(|(v, _)| v).collect())
}

/// `select=<item>,<item>,…`
fn parse_select(value: &str) -> Result<Vec<SelectItem>, QueryError> {
    if value == "*" {
        return Ok(Vec::new());
    }
    value.split(',').map(parse_select_item).collect()
}

fn parse_select_item(item: &str) -> Result<SelectItem, QueryError> {
    let item = item.trim();
    if item.is_empty() {
        return Err(invalid(
            "`select` has an empty item: the form is `select=<column>,<column>,…`",
        ));
    }
    if item == "*" {
        return Err(invalid(
            "`select` may be `*` alone, not `*` among other columns",
        ));
    }
    if item.contains("::") {
        return Err(invalid(format!(
            "`select` item `{item}`: casts (`::`) are not supported"
        )));
    }
    let (alias, body) = match item.split_once(':') {
        Some((alias, body)) if !alias.is_empty() && !body.is_empty() => {
            (Some(alias.to_owned()), body)
        }
        Some(_) => {
            return Err(invalid(format!(
                "`select` item `{item}`: an alias is written `<alias>:<column>`"
            )));
        }
        None => (None, item),
    };
    let Some(call) = body.strip_suffix("()") else {
        return Ok(SelectItem {
            alias,
            field: Field::Column(body.to_owned()),
        });
    };
    let (column, func_name) = match call.rsplit_once('.') {
        Some((column, func)) => (Some(column.to_owned()), func),
        None => (None, call),
    };
    let func = AggFn::ALL
        .iter()
        .find(|(name, _)| *name == func_name)
        .map(|(_, f)| *f)
        .ok_or_else(|| {
            invalid(format!(
                "`select` item `{item}` uses the function `{func_name}`, but the functions are \
                 {}",
                AggFn::ALL.map(|(name, _)| format!("{name}()")).join(", ")
            ))
        })?;
    match (&column, func) {
        (Some(c), _) if c.is_empty() => Err(invalid(format!(
            "`select` item `{item}`: the form is `<column>.{func_name}()`"
        ))),
        (None, AggFn::Count) | (Some(_), _) => Ok(SelectItem {
            alias,
            field: Field::Aggregate { func, column },
        }),
        (None, _) => Err(invalid(format!(
            "`select` item `{item}`: `{func_name}()` needs a column, `<column>.{func_name}()`; \
             only `count()` stands alone"
        ))),
    }
}

/// `order=<column>[.asc|.desc][.nullsfirst|.nullslast],…`
fn parse_order(value: &str) -> Result<Vec<OrderKey>, QueryError> {
    value
        .split(',')
        .map(|key| {
            let mut column = key.trim();
            let mut nulls = None;
            let mut descending = None;
            // Read the modifiers from the right: a column name may itself contain a dot
            // (`funds.Name`, after a join).
            loop {
                if let Some(rest) = column.strip_suffix(".nullsfirst") {
                    nulls.get_or_insert(false);
                    column = rest;
                } else if let Some(rest) = column.strip_suffix(".nullslast") {
                    nulls.get_or_insert(true);
                    column = rest;
                } else if let Some(rest) = column.strip_suffix(".desc") {
                    descending.get_or_insert(true);
                    column = rest;
                } else if let Some(rest) = column.strip_suffix(".asc") {
                    descending.get_or_insert(false);
                    column = rest;
                } else {
                    break;
                }
            }
            if column.is_empty() {
                return Err(invalid(format!(
                    "`order` is \"{value}\": the form is `order=<column>[.asc|.desc],…`"
                )));
            }
            let descending = descending.unwrap_or(false);
            Ok(OrderKey {
                column: column.to_owned(),
                descending,
                // As in SQL: empty cells count as larger than any value.
                nulls_last: nulls.unwrap_or(!descending),
            })
        })
        .collect()
}

/// `<class>/<table>:<left column>=<right column>`
fn parse_join(value: &str) -> Result<Join, QueryError> {
    let form = || {
        invalid(format!(
            "`join` is \"{value}\", but its form is `<class>/<table>:<left column>=<right column>`, \
             e.g. `output/funds:Fund ID=ID`"
        ))
    };
    let (target, on) = value.split_once(':').ok_or_else(form)?;
    let (class, table) = target.split_once('/').ok_or_else(form)?;
    let (left, right) = on.split_once('=').ok_or_else(form)?;
    if table.is_empty() || left.is_empty() || right.is_empty() {
        return Err(form());
    }
    let class = Class::from_segment(class).ok_or_else(|| {
        invalid(format!(
            "`join` names the class `{class}`, but the classes are {}",
            class_names()
        ))
    })?;
    Ok(Join {
        class,
        table: table.to_owned(),
        left: left.to_owned(),
        right: right.to_owned(),
    })
}

pub(crate) fn class_names() -> String {
    Class::ALL.map(Class::segment).join(", ")
}

fn parse_join_how(value: &str) -> Result<JoinHow, QueryError> {
    match value {
        "inner" => Ok(JoinHow::Inner),
        "left" => Ok(JoinHow::Left),
        _ => Err(invalid(format!(
            "`join_how` is \"{value}\", but it must be `inner` or `left`"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn plan(pairs: &[(&str, &str)]) -> QueryPlan {
        parse(&params(pairs)).unwrap()
    }

    fn error(pairs: &[(&str, &str)]) -> String {
        parse(&params(pairs)).unwrap_err().0
    }

    mod parameters {
        use super::*;

        #[test]
        fn no_parameter_is_the_whole_table() {
            assert_eq!(plan(&[]), QueryPlan::default());
        }

        #[test]
        fn a_reserved_parameter_given_twice_is_refused() {
            for (name, value) in [
                ("select", "ID"),
                ("order", "ID"),
                ("limit", "1"),
                ("offset", "1"),
                ("join_how", "left"),
            ] {
                let mut pairs = vec![("join", "output/funds:Fund ID=ID")];
                pairs.extend([(name, value), (name, value)]);
                let e = error(&pairs);
                assert!(
                    e.contains(&format!("`{name}` may be given only once")),
                    "{e}"
                );
            }
        }

        #[test]
        fn a_parameter_with_no_name_is_refused() {
            assert!(error(&[("", "eq.1")]).contains("has no name"));
        }

        #[test]
        fn limit_and_offset_are_whole_numbers() {
            let p = plan(&[("limit", "50"), ("offset", "100")]);
            assert_eq!((p.limit, p.offset), (Some(50), 100));
            assert_eq!(plan(&[("limit", "0")]).limit, Some(0));
            for value in ["-1", "1.5", "ten", ""] {
                for name in ["limit", "offset"] {
                    let e = error(&[(name, value)]);
                    assert!(e.contains("whole number"), "{name}={value}: {e}");
                }
            }
        }
    }

    mod filter {
        use super::*;

        fn one(column: &str, value: &str) -> Filter {
            plan(&[(column, value)]).filters.remove(0)
        }

        #[test]
        fn every_single_value_operator() {
            for (name, op) in [
                ("eq", Op::Eq),
                ("neq", Op::Neq),
                ("gt", Op::Gt),
                ("gte", Op::Gte),
                ("lt", Op::Lt),
                ("lte", Op::Lte),
                ("like", Op::Like),
                ("ilike", Op::Ilike),
            ] {
                let f = one("Fund ID", &format!("{name}.4"));
                assert_eq!(
                    f,
                    Filter {
                        column: "Fund ID".into(),
                        negated: false,
                        op,
                        values: vec!["4".into()]
                    }
                );
            }
        }

        #[test]
        fn not_negates_any_operator() {
            let f = one("Currency", "not.eq.EUR");
            assert!(f.negated);
            assert_eq!(f.op, Op::Eq);
            let f = one("Currency", "not.is.null");
            assert!(f.negated);
            assert_eq!(f.op, Op::IsNull);
        }

        #[test]
        fn is_takes_only_null() {
            assert!(one("Currency", "is.null").values.is_empty());
            let e = error(&[("Currency", "is.true")]);
            assert!(e.contains("`is` takes only `null`"), "{e}");
        }

        #[test]
        fn in_reads_a_parenthesised_list() {
            assert_eq!(
                one("Currency", "in.(EUR,USD,CHF)").values,
                ["EUR", "USD", "CHF"]
            );
            assert_eq!(one("Currency", "in.(EUR)").values, ["EUR"]);
        }

        #[test]
        fn in_values_may_be_quoted() {
            assert_eq!(
                one("Investee", r#"in.("Acme, Inc.",Beta,"(x)")"#).values,
                ["Acme, Inc.", "Beta", "(x)"]
            );
        }

        #[test]
        fn malformed_in_is_refused_with_the_form() {
            for value in ["in.EUR,USD", "in.(EUR", r#"in.("EUR)"#] {
                let e = error(&[("Currency", value)]);
                assert!(e.contains("in.(<value>,<value>,…)"), "{value}: {e}");
            }
            let e = error(&[("Currency", "in.(EUR,,USD)")]);
            assert!(e.contains("is empty"), "{e}");
            assert!(error(&[("Currency", "in.()")]).contains("is empty"));
        }

        #[test]
        fn a_value_may_contain_dots() {
            assert_eq!(one("Market value", "gt.1.5").values, ["1.5"]);
            assert_eq!(one("Report", "eq.a.pdf").values, ["a.pdf"]);
        }

        #[test]
        fn an_empty_value_points_at_is_null() {
            let e = error(&[("Currency", "eq.")]);
            assert!(e.contains("needs a value"), "{e}");
            assert!(e.contains("`Currency=is.null`"), "{e}");
        }

        #[test]
        fn an_unknown_operator_is_refused_listing_the_operators() {
            let e = error(&[("Currency", "equals.EUR")]);
            assert!(e.contains("`equals`"), "{e}");
            assert!(e.contains(OPERATORS), "{e}");
        }

        #[test]
        fn a_value_without_operator_is_refused_with_the_form_and_the_reserved_names() {
            let e = error(&[("Currency", "EUR")]);
            assert!(e.contains("`Currency=<op>.<value>`"), "{e}");
            assert!(e.contains("select, order, limit"), "{e}");
            // A misspelt reserved parameter reads as a filter and gets the same hint.
            assert!(error(&[("limt", "5")]).contains("select, order, limit"));
        }

        #[test]
        fn filters_accumulate_even_on_the_same_column() {
            let p = plan(&[("Market value", "gt.10"), ("Market value", "lt.100")]);
            assert_eq!(p.filters.len(), 2);
        }

        #[test]
        fn a_joined_column_name_with_a_dot_is_a_filter_too() {
            assert_eq!(one("funds.Name", "eq.F1").column, "funds.Name");
        }
    }

    mod select {
        use super::*;

        fn items(value: &str) -> Vec<SelectItem> {
            plan(&[("select", value)]).select
        }

        fn column(name: &str) -> SelectItem {
            SelectItem {
                alias: None,
                field: Field::Column(name.into()),
            }
        }

        #[test]
        fn columns_in_order() {
            assert_eq!(
                items("Investee,Market value"),
                [column("Investee"), column("Market value")]
            );
        }

        #[test]
        fn star_is_every_column() {
            assert!(items("*").is_empty());
            assert!(error(&[("select", "*,ID")]).contains("`*` alone"));
        }

        #[test]
        fn spaces_around_items_are_ignored() {
            assert_eq!(items("ID, Investee"), [column("ID"), column("Investee")]);
        }

        #[test]
        fn aliases() {
            let i = items("name:Investee");
            assert_eq!(i[0].alias.as_deref(), Some("name"));
            assert_eq!(i[0].output_name(), "name");
            for value in [":Investee", "name:"] {
                assert!(error(&[("select", value)]).contains("<alias>:<column>"));
            }
        }

        #[test]
        fn aggregates_and_their_default_names() {
            for (name, func) in AggFn::ALL {
                let i = items(&format!("Market value.{name}()"));
                assert_eq!(
                    i[0].field,
                    Field::Aggregate {
                        func,
                        column: Some("Market value".into())
                    }
                );
                assert_eq!(i[0].output_name(), name);
            }
        }

        #[test]
        fn count_alone_counts_rows() {
            let i = items("count()");
            assert_eq!(
                i[0].field,
                Field::Aggregate {
                    func: AggFn::Count,
                    column: None
                }
            );
            let e = error(&[("select", "sum()")]);
            assert!(e.contains("only `count()` stands alone"), "{e}");
        }

        #[test]
        fn an_aggregate_of_a_joined_column() {
            let i = items("total:funds.ID.max()");
            assert_eq!(
                i[0].field,
                Field::Aggregate {
                    func: AggFn::Max,
                    column: Some("funds.ID".into())
                }
            );
            assert_eq!(i[0].output_name(), "total");
        }

        #[test]
        fn an_unknown_function_is_refused_listing_the_functions() {
            let e = error(&[("select", "Market value.total()")]);
            assert!(e.contains("`total`"), "{e}");
            assert!(e.contains("sum(), avg(), min(), max(), count()"), "{e}");
        }

        #[test]
        fn malformed_items_are_refused() {
            assert!(error(&[("select", "ID,")]).contains("empty item"));
            assert!(error(&[("select", ".sum()")]).contains("`<column>.sum()`"));
            assert!(error(&[("select", "ID::text")]).contains("casts"));
        }
    }

    mod order {
        use super::*;

        fn keys(value: &str) -> Vec<(String, bool, bool)> {
            plan(&[("order", value)])
                .order
                .into_iter()
                .map(|k| (k.column, k.descending, k.nulls_last))
                .collect()
        }

        #[test]
        fn direction_and_sql_default_for_empty_cells() {
            assert_eq!(
                keys("Market value.desc,Investee,ID.asc"),
                [
                    ("Market value".into(), true, false),
                    ("Investee".into(), false, true),
                    ("ID".into(), false, true),
                ]
            );
        }

        #[test]
        fn explicit_placement_of_empty_cells() {
            assert_eq!(
                keys("Market value.desc.nullslast,ID.nullsfirst"),
                [
                    ("Market value".into(), true, true),
                    ("ID".into(), false, false)
                ]
            );
        }

        #[test]
        fn a_column_with_a_dot_keeps_it() {
            assert_eq!(
                keys("funds.Name.desc"),
                [("funds.Name".into(), true, false)]
            );
        }

        #[test]
        fn an_empty_key_is_refused() {
            for value in ["", ".desc", "ID,"] {
                assert!(
                    error(&[("order", value)]).contains("order=<column>"),
                    "{value}"
                );
            }
        }
    }

    mod join {
        use super::*;

        #[test]
        fn the_full_form() {
            let p = plan(&[("join", "output/funds:Fund ID=ID")]);
            assert_eq!(
                p.joins,
                [Join {
                    class: Class::Output,
                    table: "funds".into(),
                    left: "Fund ID".into(),
                    right: "ID".into(),
                }]
            );
            assert_eq!(p.join_how, JoinHow::Inner);
        }

        #[test]
        fn joins_repeat_and_every_class_is_accepted() {
            let p = plan(&[
                ("join", "input-db/lists:List name=Name"),
                ("join", "additional/reports:Report=Report"),
            ]);
            assert_eq!(p.joins[0].class, Class::InputDb);
            assert_eq!(p.joins[1].class, Class::Additional);
        }

        #[test]
        fn an_unknown_class_is_refused_listing_the_classes() {
            let e = error(&[("join", "inputdb/lists:A=B")]);
            assert!(e.contains("`inputdb`"), "{e}");
            assert!(e.contains("output, additional, input-db"), "{e}");
        }

        #[test]
        fn malformed_joins_are_refused_with_the_form() {
            for value in [
                "funds:Fund ID=ID",
                "output/funds",
                "output/funds:Fund ID",
                "output/:Fund ID=ID",
                "output/funds:=ID",
                "output/funds:Fund ID=",
                "",
            ] {
                let e = error(&[("join", value)]);
                assert!(
                    e.contains("<class>/<table>:<left column>=<right column>"),
                    "{value}: {e}"
                );
            }
        }

        #[test]
        fn join_how() {
            let j = ("join", "output/funds:Fund ID=ID");
            assert_eq!(plan(&[j, ("join_how", "left")]).join_how, JoinHow::Left);
            assert_eq!(plan(&[j, ("join_how", "inner")]).join_how, JoinHow::Inner);
            let e = error(&[j, ("join_how", "outer")]);
            assert!(e.contains("`inner` or `left`"), "{e}");
            let e = error(&[("join_how", "left")]);
            assert!(e.contains("needs at least one `join`"), "{e}");
        }
    }
}

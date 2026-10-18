//! Running a [`QueryPlan`] against the tables: join → filter → group_by/agg → select/distinct →
//! sort → offset/limit (`docs/api.md`).
//!
//! Every column a step names is checked against the table as it is at that step, so that a typo
//! is a message listing the columns available there rather than an engine error.

use std::collections::HashSet;
use std::fmt;

use polars::prelude::*;

use super::{AggFn, Field, Filter, JoinHow, Op, QueryError, QueryPlan, SelectItem, invalid};
use crate::catalog::Class;

/// The tables a query may join, by class and name.
pub trait Tables {
    fn table(&self, class: Class, name: &str) -> Option<&DataFrame>;
    fn names(&self, class: Class) -> Vec<&str>;
}

/// The rows asked for, and how many rows matched before `offset`/`limit`.
#[derive(Debug, Clone)]
pub struct Answer {
    pub frame: DataFrame,
    pub total: usize,
}

#[derive(Debug)]
pub enum ApplyError {
    /// The query names something that is not there, or asks something the types do not allow.
    Query(QueryError),
    /// A query that passed every check and still failed: a fault of the node, not the caller.
    Engine(PolarsError),
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Query(e) => write!(f, "{e}"),
            Self::Engine(e) => write!(f, "the query could not be run: {e}"),
        }
    }
}

impl std::error::Error for ApplyError {}

impl From<QueryError> for ApplyError {
    fn from(e: QueryError) -> Self {
        Self::Query(e)
    }
}

impl From<PolarsError> for ApplyError {
    fn from(e: PolarsError) -> Self {
        Self::Engine(e)
    }
}

/// How a column type is called in messages and in the `/data` index.
pub fn type_name(dtype: &DataType) -> &'static str {
    if dtype.is_integer() {
        "integer"
    } else if dtype.is_float() {
        "number"
    } else if dtype.is_string() {
        "text"
    } else if dtype.is_bool() {
        "boolean"
    } else {
        "other"
    }
}

fn column_list(schema: &Schema) -> String {
    schema
        .iter_names()
        .map(|n| format!("`{n}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The type of `column`, or a message saying which parameter named a column that is not there.
fn column_type(schema: &Schema, column: &str, parameter: &str) -> Result<DataType, QueryError> {
    schema.get(column).cloned().ok_or_else(|| {
        invalid(format!(
            "{parameter} names the column `{column}`, which is not in the table at that point; \
             the columns are {}",
            column_list(schema)
        ))
    })
}

impl QueryPlan {
    pub fn apply(&self, base: &DataFrame, tables: &dyn Tables) -> Result<Answer, ApplyError> {
        let mut frame = base.clone().lazy();

        for join in &self.joins {
            frame = self.join(frame, join, tables)?;
        }

        let schema = frame.collect_schema()?;
        for filter in &self.filters {
            let dtype = column_type(&schema, &filter.column, "a filter")?;
            frame = frame.filter(predicate(filter, &dtype)?);
        }

        if !self.select.is_empty() {
            frame = self.select(frame)?;
        }

        if !self.order.is_empty() {
            let schema = frame.collect_schema()?;
            for key in &self.order {
                column_type(&schema, &key.column, "`order`")?;
            }
            let names: Vec<PlSmallStr> = self
                .order
                .iter()
                .map(|k| k.column.as_str().into())
                .collect();
            let options = SortMultipleOptions::new()
                .with_order_descending_multi(self.order.iter().map(|k| k.descending))
                .with_nulls_last_multi(self.order.iter().map(|k| k.nulls_last))
                .with_maintain_order(true);
            frame = frame.sort(names, options);
        }

        let all = frame.collect()?;
        let total = all.height();
        let offset = self.offset.min(total);
        let length = self.limit.unwrap_or(total).min(total - offset);
        Ok(Answer {
            frame: all.slice(offset as i64, length),
            total,
        })
    }

    fn join(
        &self,
        mut frame: LazyFrame,
        join: &super::Join,
        tables: &dyn Tables,
    ) -> Result<LazyFrame, ApplyError> {
        let class = join.class;
        let Some(right) = tables.table(class, &join.table) else {
            return Err(invalid(format!(
                "`join` names the table `{class}/{}`, which this node does not serve; the tables \
                 of {class} are {}",
                join.table,
                tables.names(class).join(", ")
            ))
            .into());
        };
        let schema = frame.collect_schema()?;
        let left_type = column_type(&schema, &join.left, "`join`")?;
        let right_schema = right.schema();
        let Some(right_type) = right_schema.get(&join.right) else {
            return Err(invalid(format!(
                "`join` names the column `{}`, which is not in `{class}/{}`; its columns are {}",
                join.right,
                join.table,
                column_list(right_schema)
            ))
            .into());
        };
        if &left_type != right_type {
            return Err(invalid(format!(
                "`join` matches `{}` ({}) with `{}` ({}): the two columns must have the same type",
                join.left,
                type_name(&left_type),
                join.right,
                type_name(right_type)
            ))
            .into());
        }

        // A column of the joined table keeps its name unless the table already has one by that
        // name; then it is called `<table>.<name>`.
        let mut existing = Vec::new();
        let mut renamed = Vec::new();
        let mut right_key = join.right.clone();
        for name in right_schema.iter_names() {
            if !schema.contains(name) {
                continue;
            }
            let prefixed = format!("{}.{name}", join.table);
            if schema.contains(&prefixed) {
                return Err(invalid(format!(
                    "`join` of `{class}/{}` would add the column `{prefixed}`, which the table \
                     already has: a table can be joined only once",
                    join.table
                ))
                .into());
            }
            if name == join.right.as_str() {
                right_key = prefixed.clone();
            }
            existing.push(name.clone());
            renamed.push(PlSmallStr::from(prefixed));
        }
        let right = right.clone().lazy().rename(existing, renamed, true);

        let how = match self.join_how {
            JoinHow::Inner => JoinType::Inner,
            JoinHow::Left => JoinType::Left,
        };
        Ok(frame
            .join_builder()
            .with(right)
            .left_on([col(join.left.as_str())])
            .right_on([col(right_key.as_str())])
            .how(how)
            .coalesce(JoinCoalesce::KeepColumns)
            .maintain_order(MaintainOrderJoin::Left)
            .finish())
    }

    /// `select`, grouping as PostgREST does: when it has an aggregate, its plain columns are
    /// the groups.
    fn select(&self, mut frame: LazyFrame) -> Result<LazyFrame, ApplyError> {
        let schema = frame.collect_schema()?;
        let mut keys = Vec::new();
        let mut aggregates = Vec::new();
        for item in &self.select {
            let name = item.output_name();
            match &item.field {
                Field::Column(column) => {
                    column_type(&schema, column, "`select`")?;
                    keys.push(col(column.as_str()).alias(name));
                }
                Field::Aggregate { func, column } => {
                    aggregates.push(aggregate(&schema, *func, column.as_deref())?.alias(name));
                }
            }
        }
        let outputs: Vec<&str> = self.select.iter().map(SelectItem::output_name).collect();
        let mut seen = HashSet::new();
        if let Some(name) = outputs.iter().find(|name| !seen.insert(**name)) {
            return Err(invalid(format!(
                "`select` would produce two columns called `{name}`: give one an alias, e.g. \
                 `total:Market value.sum()`"
            ))
            .into());
        }

        Ok(if aggregates.is_empty() {
            frame.select(keys)
        } else if keys.is_empty() {
            frame.select(aggregates)
        } else {
            frame
                .group_by_stable(keys)
                .agg(aggregates)
                .select(outputs.into_iter().map(col).collect::<Vec<_>>())
        })
    }
}

fn aggregate(schema: &Schema, func: AggFn, column: Option<&str>) -> Result<Expr, QueryError> {
    let Some(column) = column else {
        return Ok(len());
    };
    let dtype = column_type(schema, column, "`select`")?;
    let expression = col(column);
    Ok(match func {
        AggFn::Sum | AggFn::Avg if !dtype.is_primitive_numeric() => {
            return Err(invalid(format!(
                "`select` asks for `{column}.{}()`, but `{column}` is a column of {}: `sum()` and \
                 `avg()` need numbers",
                func.name(),
                type_name(&dtype)
            )));
        }
        AggFn::Sum => expression.sum(),
        AggFn::Avg => expression.mean(),
        AggFn::Min => expression.min(),
        AggFn::Max => expression.max(),
        AggFn::Count => expression.count(),
    })
}

/// The literal `value` as the type of `column`, so that `Fund ID=eq.4` compares integers.
fn literal(column: &str, dtype: &DataType, value: &str) -> Result<Expr, QueryError> {
    let mismatch = |what: &str| {
        invalid(format!(
            "a filter compares `{column}`, a column of {what}s, with \"{value}\", which is not \
             a{} {what}",
            if what.starts_with('i') { "n" } else { "" }
        ))
    };
    if dtype.is_integer() {
        value
            .parse::<i64>()
            .map(lit)
            .map_err(|_| mismatch("integer"))
    } else if dtype.is_float() {
        value
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(lit)
            .ok_or_else(|| mismatch("number"))
    } else if dtype.is_string() {
        Ok(lit(value.to_owned()))
    } else {
        Err(invalid(format!(
            "a filter names `{column}`, a column of type {dtype} that cannot be compared"
        )))
    }
}

/// A `like` pattern as an anchored regular expression: `*` matches anything, the rest is
/// literal.
fn like_regex(pattern: &str, ignore_case: bool) -> String {
    const SPECIAL: &str = r"\.+*?()|[]{}^$#&-~";
    let mut regex = String::from(if ignore_case { "(?si)^" } else { "(?s)^" });
    for c in pattern.chars() {
        match c {
            '*' => regex.push_str(".*"),
            c if SPECIAL.contains(c) => {
                regex.push('\\');
                regex.push(c);
            }
            c => regex.push(c),
        }
    }
    regex.push('$');
    regex
}

fn predicate(filter: &Filter, dtype: &DataType) -> Result<Expr, QueryError> {
    let column = col(filter.column.as_str());
    let value = || literal(&filter.column, dtype, &filter.values[0]);
    let positive = match filter.op {
        Op::Eq => column.eq(value()?),
        Op::Neq => column.neq(value()?),
        Op::Gt => column.gt(value()?),
        Op::Gte => column.gt_eq(value()?),
        Op::Lt => column.lt(value()?),
        Op::Lte => column.lt_eq(value()?),
        Op::In => {
            let mut alternatives = filter
                .values
                .iter()
                .map(|v| literal(&filter.column, dtype, v).map(|l| column.clone().eq(l)));
            let first = alternatives.next().expect("`in` has at least one value")?;
            alternatives.try_fold(first, |any, next| Ok::<_, QueryError>(any.or(next?)))?
        }
        Op::Like | Op::Ilike if !dtype.is_string() => {
            return Err(invalid(format!(
                "a filter matches `{}` against a pattern, but it is a column of {}: `like` and \
                 `ilike` apply to text",
                filter.column,
                type_name(dtype)
            )));
        }
        Op::Like | Op::Ilike => column.str().contains(
            lit(like_regex(&filter.values[0], filter.op == Op::Ilike)),
            true,
        ),
        Op::IsNull => column.is_null(),
    };
    Ok(if filter.negated {
        positive.not()
    } else {
        positive
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::query::parse;

    struct Set(BTreeMap<(Class, &'static str), DataFrame>);

    impl Tables for Set {
        fn table(&self, class: Class, name: &str) -> Option<&DataFrame> {
            self.0
                .iter()
                .find(|((c, n), _)| *c == class && *n == name)
                .map(|(_, f)| f)
        }
        fn names(&self, class: Class) -> Vec<&str> {
            self.0
                .keys()
                .filter(|(c, _)| *c == class)
                .map(|(_, n)| *n)
                .collect()
        }
    }

    fn holdings() -> DataFrame {
        df!(
            "ID" => [1i64, 2, 3, 4, 5, 6],
            "Report" => ["r1", "r1", "r1", "r1", "r2", "r2"],
            "Investee" => ["Acme", "Beta", "Acme", "Gamma", "beta corp", "Del.ta"],
            "Market value" => [Some(100.0), Some(50.0), Some(200.0), None, Some(10.0), Some(5.5)],
            "Currency" => [Some("EUR"), Some("EUR"), Some("USD"), Some("EUR"), None, Some("EUR")],
            "Fund ID" => [1i64, 1, 2, 2, 3, 9],
        )
        .unwrap()
    }

    fn tables() -> Set {
        let funds = df!(
            "ID" => [1i64, 2, 3],
            "Report" => ["r1", "r1", "r2"],
            "Name" => ["F1", "F2", "F3"],
        )
        .unwrap();
        let reports =
            df!("Report" => ["r1", "r2"], "Date" => ["2025-06-30", "2025-03-31"]).unwrap();
        Set(BTreeMap::from([
            ((Class::Output, "investments"), holdings()),
            ((Class::Output, "funds"), funds),
            ((Class::Additional, "reports"), reports),
        ]))
    }

    fn run(pairs: &[(&str, &str)]) -> Result<Answer, ApplyError> {
        let params: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        parse(&params).unwrap().apply(&holdings(), &tables())
    }

    fn answer(pairs: &[(&str, &str)]) -> Answer {
        run(pairs).unwrap()
    }

    fn refused(pairs: &[(&str, &str)]) -> String {
        match run(pairs).unwrap_err() {
            ApplyError::Query(e) => e.0,
            ApplyError::Engine(e) => panic!("an engine error where a message was expected: {e}"),
        }
    }

    fn ints(frame: &DataFrame, column: &str) -> Vec<Option<i64>> {
        frame
            .column(column)
            .unwrap()
            .cast(&DataType::Int64)
            .unwrap()
            .i64()
            .unwrap()
            .into_iter()
            .collect()
    }

    fn ids(frame: &DataFrame) -> Vec<i64> {
        ints(frame, "ID").into_iter().map(Option::unwrap).collect()
    }

    fn texts(frame: &DataFrame, column: &str) -> Vec<Option<String>> {
        frame
            .column(column)
            .unwrap()
            .str()
            .unwrap()
            .into_iter()
            .map(|v| v.map(str::to_owned))
            .collect()
    }

    fn floats(frame: &DataFrame, column: &str) -> Vec<Option<f64>> {
        frame
            .column(column)
            .unwrap()
            .f64()
            .unwrap()
            .into_iter()
            .collect()
    }

    fn names(frame: &DataFrame) -> Vec<String> {
        frame
            .get_column_names()
            .into_iter()
            .map(|n| n.to_string())
            .collect()
    }

    fn filtered(column: &str, value: &str) -> Vec<i64> {
        ids(&answer(&[(column, value)]).frame)
    }

    #[test]
    fn no_parameter_returns_every_row_in_order() {
        let a = answer(&[]);
        assert_eq!(ids(&a.frame), [1, 2, 3, 4, 5, 6]);
        assert_eq!(a.total, 6);
        assert_eq!(names(&a.frame), names(&holdings()));
    }

    mod filter {
        use super::*;

        #[test]
        fn eq_on_integers_numbers_and_text() {
            assert_eq!(filtered("Fund ID", "eq.1"), [1, 2]);
            assert_eq!(filtered("Market value", "eq.100"), [1]);
            assert_eq!(filtered("Market value", "eq.5.5"), [6]);
            assert_eq!(filtered("Currency", "eq.USD"), [3]);
        }

        #[test]
        fn neq_leaves_out_empty_cells() {
            assert_eq!(filtered("Currency", "neq.EUR"), [3]);
        }

        #[test]
        fn orderings() {
            assert_eq!(filtered("Market value", "gt.50"), [1, 3]);
            assert_eq!(filtered("Market value", "gte.50"), [1, 2, 3]);
            assert_eq!(filtered("Market value", "lt.50"), [5, 6]);
            assert_eq!(filtered("Market value", "lte.50"), [2, 5, 6]);
        }

        #[test]
        fn orderings_on_text_are_lexicographic() {
            assert_eq!(filtered("Investee", "lt.B"), [1, 3]);
        }

        #[test]
        fn in_matches_any_alternative() {
            assert_eq!(filtered("Fund ID", "in.(2,3)"), [3, 4, 5]);
            assert_eq!(filtered("Currency", "in.(USD)"), [3]);
        }

        #[test]
        fn like_matches_the_whole_value_with_star_as_wildcard() {
            assert_eq!(filtered("Investee", "like.Acme"), [1, 3]);
            assert_eq!(filtered("Investee", "like.*eta*"), [2, 5]);
            assert_eq!(filtered("Investee", "like.B*"), [2]);
            assert_eq!(filtered("Investee", "like.Acm"), Vec::<i64>::new());
        }

        #[test]
        fn ilike_ignores_case() {
            assert_eq!(filtered("Investee", "ilike.BETA*"), [2, 5]);
        }

        #[test]
        fn like_takes_other_characters_literally() {
            assert_eq!(filtered("Investee", "like.Del.ta"), [6]);
            assert_eq!(filtered("Investee", "like.D..ta"), Vec::<i64>::new());
            assert_eq!(filtered("Investee", "like.(x)|Acme"), Vec::<i64>::new());
        }

        #[test]
        fn is_null_and_negations() {
            assert_eq!(filtered("Market value", "is.null"), [4]);
            assert_eq!(filtered("Currency", "not.is.null"), [1, 2, 3, 4, 6]);
            assert_eq!(filtered("Fund ID", "not.in.(1,2)"), [5, 6]);
            assert_eq!(filtered("Investee", "not.ilike.*E*"), [4]);
        }

        #[test]
        fn a_negated_comparison_leaves_out_empty_cells_as_in_sql() {
            assert_eq!(filtered("Currency", "not.eq.EUR"), [3]);
        }

        #[test]
        fn filters_are_anded() {
            let a = answer(&[("Currency", "eq.EUR"), ("Fund ID", "eq.2")]);
            assert_eq!(ids(&a.frame), [4]);
            let a = answer(&[("Market value", "gt.10"), ("Market value", "lt.150")]);
            assert_eq!(ids(&a.frame), [1, 2]);
        }

        #[test]
        fn an_unknown_column_lists_the_columns() {
            let e = refused(&[("Curency", "eq.EUR")]);
            assert!(e.contains("a filter names the column `Curency`"), "{e}");
            assert!(e.contains("`ID`, `Report`, `Investee`"), "{e}");
        }

        #[test]
        fn a_value_of_the_wrong_type_is_refused() {
            let e = refused(&[("Fund ID", "eq.one")]);
            assert!(e.contains("a column of integers"), "{e}");
            assert!(e.contains("not an integer"), "{e}");
            assert!(refused(&[("Fund ID", "eq.1.5")]).contains("not an integer"));
            assert!(refused(&[("Market value", "gt.lots")]).contains("not a number"));
            assert!(refused(&[("Market value", "gt.NaN")]).contains("not a number"));
            assert!(refused(&[("Fund ID", "in.(1,x)")]).contains("\"x\""));
        }

        #[test]
        fn like_on_a_number_is_refused() {
            let e = refused(&[("Market value", "like.1*")]);
            assert!(e.contains("apply to text"), "{e}");
        }
    }

    mod join {
        use super::*;

        #[test]
        fn inner_join_keeps_matching_rows_and_left_order() {
            let a = answer(&[("join", "output/funds:Fund ID=ID")]);
            assert_eq!(ids(&a.frame), [1, 2, 3, 4, 5]);
            assert_eq!(
                texts(&a.frame, "Name"),
                ["F1", "F1", "F2", "F2", "F3"].map(|s| Some(s.to_owned()))
            );
        }

        #[test]
        fn colliding_columns_are_prefixed_and_the_key_is_kept() {
            let a = answer(&[("join", "output/funds:Fund ID=ID")]);
            assert_eq!(
                names(&a.frame),
                [
                    "ID",
                    "Report",
                    "Investee",
                    "Market value",
                    "Currency",
                    "Fund ID",
                    "funds.ID",
                    "funds.Report",
                    "Name"
                ]
            );
            assert_eq!(ints(&a.frame, "funds.ID")[0], Some(1));
        }

        #[test]
        fn left_join_keeps_every_row() {
            let a = answer(&[("join", "output/funds:Fund ID=ID"), ("join_how", "left")]);
            assert_eq!(ids(&a.frame), [1, 2, 3, 4, 5, 6]);
            assert_eq!(texts(&a.frame, "Name")[5], None);
        }

        #[test]
        fn joins_chain_and_filters_see_joined_columns() {
            let a = answer(&[
                ("join", "output/funds:Fund ID=ID"),
                ("join", "additional/reports:Report=Report"),
                ("Date", "eq.2025-03-31"),
                ("funds.Report", "eq.r2"),
            ]);
            assert_eq!(ids(&a.frame), [5]);
            assert!(names(&a.frame).contains(&"reports.Report".to_owned()));
        }

        #[test]
        fn an_unknown_table_lists_the_tables_of_its_class() {
            let e = refused(&[("join", "output/fund:Fund ID=ID")]);
            assert!(e.contains("`output/fund`"), "{e}");
            assert!(e.contains("funds, investments"), "{e}");
        }

        #[test]
        fn unknown_columns_on_either_side() {
            let e = refused(&[("join", "output/funds:Fund=ID")]);
            assert!(e.contains("`join` names the column `Fund`"), "{e}");
            let e = refused(&[("join", "output/funds:Fund ID=Id")]);
            assert!(e.contains("`Id`, which is not in `output/funds`"), "{e}");
            assert!(e.contains("`ID`, `Report`, `Name`"), "{e}");
        }

        #[test]
        fn columns_of_different_types_are_refused() {
            let e = refused(&[("join", "output/funds:Investee=ID")]);
            assert!(e.contains("(text) with `ID` (integer)"), "{e}");
        }

        #[test]
        fn the_same_table_twice_is_refused() {
            let e = refused(&[
                ("join", "output/funds:Fund ID=ID"),
                ("join", "output/funds:Fund ID=ID"),
            ]);
            assert!(e.contains("can be joined only once"), "{e}");
        }
    }

    mod select {
        use super::*;

        #[test]
        fn columns_in_the_given_order_with_aliases() {
            let a = answer(&[("select", "name:Investee,ID")]);
            assert_eq!(names(&a.frame), ["name", "ID"]);
            assert_eq!(a.total, 6);
        }

        #[test]
        fn plain_columns_beside_an_aggregate_are_the_groups() {
            let a = answer(&[(
                "select",
                "Fund ID,Market value.sum(),n:Market value.count(),count()",
            )]);
            assert_eq!(names(&a.frame), ["Fund ID", "sum", "n", "count"]);
            // groups in order of first appearance
            assert_eq!(ints(&a.frame, "Fund ID"), [1, 2, 3, 9].map(Some));
            assert_eq!(floats(&a.frame, "sum"), [150.0, 200.0, 10.0, 5.5].map(Some));
            // `<column>.count()` counts values, `count()` counts rows
            assert_eq!(ints(&a.frame, "n"), [2, 1, 1, 1].map(Some));
            assert_eq!(ints(&a.frame, "count"), [2, 2, 1, 1].map(Some));
        }

        #[test]
        fn the_output_keeps_the_select_order_when_an_aggregate_comes_first() {
            let a = answer(&[("select", "count(),Currency")]);
            assert_eq!(names(&a.frame), ["count", "Currency"]);
        }

        #[test]
        fn every_function() {
            let a = answer(&[
                ("Currency", "eq.EUR"),
                (
                    "select",
                    "Currency,Market value.avg(),Investee.min(),Market value.max()",
                ),
            ]);
            assert_eq!(floats(&a.frame, "avg"), [Some(155.5 / 3.0)]);
            assert_eq!(texts(&a.frame, "min"), [Some("Acme".to_owned())]);
            assert_eq!(floats(&a.frame, "max"), [Some(100.0)]);
        }

        #[test]
        fn aggregates_alone_give_one_row() {
            let a = answer(&[("select", "Market value.sum(),count()")]);
            assert_eq!(a.total, 1);
            assert_eq!(floats(&a.frame, "sum"), [Some(365.5)]);
            assert_eq!(ints(&a.frame, "count"), [Some(6)]);
        }

        #[test]
        fn grouping_by_a_column_and_counting_gives_its_distinct_values() {
            let a = answer(&[("select", "Investee,count()")]);
            assert_eq!(a.total, 5);
        }

        #[test]
        fn empty_cells_form_their_own_group() {
            let a = answer(&[("select", "Currency,count()")]);
            assert_eq!(texts(&a.frame, "Currency")[2], None);
        }

        #[test]
        fn aggregates_of_joined_columns() {
            let a = answer(&[
                ("join", "output/funds:Fund ID=ID"),
                ("select", "Name,funds.ID.max()"),
            ]);
            assert_eq!(ints(&a.frame, "max"), [1, 2, 3].map(Some));
        }

        #[test]
        fn sum_and_avg_of_text_are_refused() {
            for func in ["sum", "avg"] {
                let e = refused(&[("select", &format!("Investee.{func}()"))]);
                assert!(e.contains("a column of text"), "{e}");
            }
        }

        #[test]
        fn two_columns_with_the_same_name_ask_for_an_alias() {
            let e = refused(&[("select", "Market value.sum(),Fund ID.sum()")]);
            assert!(e.contains("two columns called `sum`"), "{e}");
            assert!(e.contains("alias"), "{e}");
            assert!(refused(&[("select", "ID,ID")]).contains("`ID`"));
        }

        #[test]
        fn unknown_columns_are_refused() {
            let e = refused(&[("select", "Name")]);
            assert!(e.contains("`select` names the column `Name`"), "{e}");
            let e = refused(&[("select", "Value.sum()")]);
            assert!(e.contains("`select` names the column `Value`"), "{e}");
        }
    }

    mod order_and_paging {
        use super::*;

        #[test]
        fn ascending_puts_empty_cells_last_and_descending_first() {
            assert_eq!(
                ids(&answer(&[("order", "Market value")]).frame),
                [6, 5, 2, 1, 3, 4]
            );
            assert_eq!(
                ids(&answer(&[("order", "Market value.desc")]).frame),
                [4, 3, 1, 2, 5, 6]
            );
        }

        #[test]
        fn empty_cells_where_asked() {
            assert_eq!(
                ids(&answer(&[("order", "Market value.desc.nullslast")]).frame),
                [3, 1, 2, 5, 6, 4]
            );
            assert_eq!(
                ids(&answer(&[("order", "Market value.nullsfirst")]).frame),
                [4, 6, 5, 2, 1, 3]
            );
        }

        #[test]
        fn several_keys_and_stable() {
            let a = answer(&[("order", "Report,Investee.desc")]);
            // byte order: lower-case `beta corp` sorts after `Del.ta`
            assert_eq!(ids(&a.frame), [4, 2, 1, 3, 5, 6]);
            let a = answer(&[("order", "Report")]);
            assert_eq!(ids(&a.frame), [1, 2, 3, 4, 5, 6]);
        }

        #[test]
        fn order_sees_the_selected_columns_and_aliases() {
            let a = answer(&[
                ("select", "Fund ID,total:Market value.sum()"),
                ("order", "total.desc"),
            ]);
            assert_eq!(ints(&a.frame, "Fund ID"), [2, 1, 3, 9].map(Some));
            let e = refused(&[("select", "Fund ID,count()"), ("order", "Investee")]);
            assert!(e.contains("`order` names the column `Investee`"), "{e}");
            assert!(e.contains("not in the table at that point"), "{e}");
        }

        #[test]
        fn offset_and_limit_page_and_total_counts_every_match() {
            let a = answer(&[("limit", "2"), ("offset", "1")]);
            assert_eq!((ids(&a.frame), a.total), (vec![2, 3], 6));
            let a = answer(&[("Currency", "eq.EUR"), ("limit", "2")]);
            assert_eq!((ids(&a.frame), a.total), (vec![1, 2], 4));
        }

        #[test]
        fn paging_past_the_end_is_empty() {
            let a = answer(&[("offset", "10")]);
            assert_eq!((a.frame.height(), a.total), (0, 6));
            assert_eq!(ids(&answer(&[("offset", "5"), ("limit", "10")]).frame), [6]);
            assert_eq!(answer(&[("limit", "0")]).frame.height(), 0);
        }

        #[test]
        fn paging_applies_after_ordering() {
            let a = answer(&[("order", "Market value.desc.nullslast"), ("limit", "1")]);
            assert_eq!(ids(&a.frame), [3]);
        }
    }
}

//! Tables as JSON (an array of row objects, columns in table order) or CSV.
//!
//! Numbers are written with every digit they have — the shortest text that reads back as the
//! same `f64` — because amounts are never rounded.

use polars::prelude::*;
use serde_json::{Map, Number, Value};

/// The rows of `frame` as JSON objects; an empty cell is `null`.
pub fn frame_to_json(frame: &DataFrame) -> Value {
    let columns: Vec<(String, Vec<Value>)> = frame
        .columns()
        .iter()
        .map(|column| (column.name().to_string(), cells(column)))
        .collect();
    let rows = (0..frame.height())
        .map(|i| {
            let row: Map<String, Value> = columns
                .iter()
                .map(|(name, values)| (name.clone(), values[i].clone()))
                .collect();
            Value::Object(row)
        })
        .collect();
    Value::Array(rows)
}

fn cells(column: &Column) -> Vec<Value> {
    let dtype = column.dtype();
    if dtype.is_integer() {
        let values = column.cast(&DataType::Int64).expect("integers fit in i64");
        values
            .i64()
            .expect("cast to i64")
            .into_iter()
            .map(|v| v.map_or(Value::Null, Value::from))
            .collect()
    } else if dtype.is_float() {
        let values = column
            .cast(&DataType::Float64)
            .expect("floats widen to f64");
        values
            .f64()
            .expect("cast to f64")
            .into_iter()
            .map(|v| {
                v.and_then(Number::from_f64)
                    .map_or(Value::Null, Value::Number)
            })
            .collect()
    } else if dtype.is_bool() {
        column
            .bool()
            .expect("a boolean column")
            .into_iter()
            .map(|v| v.map_or(Value::Null, Value::Bool))
            .collect()
    } else {
        let values = column
            .cast(&DataType::String)
            .expect("any column casts to text");
        values
            .str()
            .expect("cast to text")
            .into_iter()
            .map(|v| v.map_or(Value::Null, |s| Value::String(s.to_owned())))
            .collect()
    }
}

/// `frame` as CSV with a header line; an empty cell is written empty, as in the source files.
pub fn frame_to_csv(frame: &mut DataFrame) -> PolarsResult<Vec<u8>> {
    let mut bytes = Vec::new();
    CsvWriter::new(&mut bytes)
        .include_header(true)
        .finish(frame)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> DataFrame {
        df!(
            "ID" => [1i64, 2],
            "Name" => [Some("A, B"), None],
            "Value" => [Some(2877761847.0), Some(0.029500000000000002)],
            "Missing" => [None::<f64>, Some(1.5)],
        )
        .unwrap()
    }

    mod json {
        use super::*;

        #[test]
        fn rows_are_objects_with_columns_in_table_order() {
            let value = frame_to_json(&sample());
            let text = serde_json::to_string(&value[0]).unwrap();
            assert_eq!(
                text,
                r#"{"ID":1,"Name":"A, B","Value":2877761847.0,"Missing":null}"#
            );
        }

        #[test]
        fn every_digit_survives() {
            let value = frame_to_json(&sample());
            assert_eq!(value[1]["Value"].as_f64(), Some(0.029500000000000002));
            assert!(
                serde_json::to_string(&value)
                    .unwrap()
                    .contains("0.029500000000000002")
            );
        }

        #[test]
        fn empty_cells_are_null() {
            let value = frame_to_json(&sample());
            assert_eq!(value[1]["Name"], Value::Null);
        }

        #[test]
        fn counts_are_integers() {
            let frame = df!("count" => [3u32]).unwrap();
            assert_eq!(frame_to_json(&frame)[0]["count"], Value::from(3));
        }

        #[test]
        fn an_empty_table_is_an_empty_array() {
            assert_eq!(frame_to_json(&sample().head(Some(0))), Value::Array(vec![]));
        }
    }

    mod csv {
        use super::*;

        #[test]
        fn header_quoting_and_empty_cells() {
            let text = String::from_utf8(frame_to_csv(&mut sample()).unwrap()).unwrap();
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines[0], "ID,Name,Value,Missing");
            assert!(lines[1].starts_with("1,\"A, B\","), "{text}");
            assert!(lines[2].starts_with("2,,"), "{text}");
        }

        #[test]
        fn every_digit_survives() {
            let text = String::from_utf8(frame_to_csv(&mut sample()).unwrap()).unwrap();
            let lines: Vec<&str> = text.lines().collect();
            let value = |line: &str| line.split(',').nth_back(1).unwrap().parse::<f64>().unwrap();
            assert_eq!(value(lines[1]), 2877761847.0);
            assert_eq!(value(lines[2]), 0.029500000000000002);
        }
    }
}

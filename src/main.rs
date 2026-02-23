use polars::prelude::*;






fn main() -> Result<(), Box<dyn std::error::Error>> {
    let investments_schema: Schema = Schema::from_iter(vec![
        Field::new(PlSmallStr::from_str("Document"), DataType::String),
        Field::new(PlSmallStr::from_str("Report page"), DataType::UInt32),
        Field::new(PlSmallStr::from_str("Report date"), DataType::Date),
        Field::new(PlSmallStr::from_str("Investee legal name"), DataType::String),
        Field::new(PlSmallStr::from_str("Investee"), DataType::String),
        Field::new(PlSmallStr::from_str("Matched investment"), DataType::String),
        Field::new(PlSmallStr::from_str("Financial investment"), DataType::String),
        Field::new(PlSmallStr::from_str("Nominal value/Quantity"), DataType::Float64),
        Field::new(PlSmallStr::from_str("Market value (before value adjustments)"), DataType::Float64),
        Field::new(PlSmallStr::from_str("Market value in EUR as of June 2025"), DataType::Float64),
        Field::new(PlSmallStr::from_str("Fund"), DataType::String),
        Field::new(PlSmallStr::from_str("Fund group"), DataType::String),
        Field::new(PlSmallStr::from_str("Management company"), DataType::String),
        Field::new(PlSmallStr::from_str("Investment manager"), DataType::String),
        Field::new(PlSmallStr::from_str("Associated banking group"), DataType::String),
        Field::new(PlSmallStr::from_str("OHCHR23"), DataType::UInt32),
        Field::new(PlSmallStr::from_str("OHCHR25"), DataType::UInt32),
        Field::new(PlSmallStr::from_str("UNSR_OPT"), DataType::UInt32),
        Field::new(PlSmallStr::from_str("DBIO24"), DataType::UInt32),
        Field::new(PlSmallStr::from_str("DBIO25"), DataType::UInt32),
        Field::new(PlSmallStr::from_str("Format"), DataType::String)
    ]);

    let df_csv = CsvReadOptions::default()
    .with_has_header(true)
    .with_schema(Some(Arc::new(investments_schema)))
    .with_parse_options(CsvParseOptions::default().with_try_parse_dates(true))
    .try_into_reader_with_file_path(Some("df.csv".into()))?
    .finish()?;
    println!("{df_csv}");
    
    Ok(())
}

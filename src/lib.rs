use polars::prelude::*;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use serde::Deserialize;
use axum_extra::extract::Query;
use axum::{
    extract::rejection::JsonRejection,
    http::StatusCode,
    Router,
    serve,
    routing::get,
    response::Json
};

const INVESTMENTS_CSV: &str = "investments.csv";

pub async fn start_app() {
    let app = Router::new()
    .route("/investments", get(|params| async {get_investments(params)}))
    .route("/banks", get(|| async {get_banks()}))
    .route("/funds", get(|| async {get_funds()}));
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    serve(listener, app).await.unwrap();
}


fn lazy_get_investments() -> PolarsResult<CsvReader<File>> {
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

    CsvReadOptions::default()
    .with_has_header(true)
    .with_schema(Some(Arc::new(investments_schema)))
    .with_parse_options(CsvParseOptions::default().with_try_parse_dates(true))
    .try_into_reader_with_file_path(Some(INVESTMENTS_CSV.into()))
}


fn get_df_investments(fields: Option<Vec<String>>, filter: Option<Vec<String>>) -> PolarsResult<DataFrame> {
    let mut query=lazy_get_investments()?.finish();
    query=match fields {
        None => Ok(query?),
        Some(f) => {
            if f.len() == 1 {
                query=query?
                .unique_stable(Some(&f),UniqueKeepStrategy::Any,None)?
                .sort(&f,Default::default());
            }
            query?.select(f)
        }
    };
    
    query
}


#[derive(Deserialize)]
#[derive(Debug)]
struct GetQueryParameters {
    field: Option<Vec<String>>,
    filter: Option<Vec<String>>
}



pub fn get_investments(Query(params): Query<GetQueryParameters>) -> Result<Json<Value>,StatusCode> {
    let mut df = get_df_investments(
        params.field,
        params.filter,
    ).map_err(|_| StatusCode::BAD_REQUEST)?;
    let mut buf = Vec::new();
    JsonWriter::new(&mut buf)
    .with_json_format(JsonFormat::Json)
    .finish(&mut df).map_err(|_| StatusCode::BAD_REQUEST)?;

    Json::from_bytes(&buf).map_err(|_| StatusCode::BAD_REQUEST)
}


pub fn get_banks() -> Result<Json<Value>,StatusCode> {
    let mut df = get_df_investments(
        Some(vec!["Associated banking group".into()]),None
    ).map_err(|_| StatusCode::BAD_REQUEST)?;
    let mut buf = Vec::new();
    JsonWriter::new(&mut buf)
    .with_json_format(JsonFormat::Json)
    .finish(&mut df).map_err(|_| StatusCode::BAD_REQUEST)?;
    Json::from_bytes(&buf).map_err(|_| StatusCode::BAD_REQUEST)
}
pub fn get_funds() -> Result<Json<Value>,StatusCode> {
    let mut df = get_df_investments(
        Some(vec!["Fund".into()]),None
    ).map_err(|_| StatusCode::BAD_REQUEST)?;
    let mut buf = Vec::new();
    JsonWriter::new(&mut buf)
    .with_json_format(JsonFormat::Json)
    .finish(&mut df).map_err(|_| StatusCode::BAD_REQUEST)?;
    Json::from_bytes(&buf).map_err(|_| StatusCode::BAD_REQUEST)
}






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
use tower_http::cors::{CorsLayer, Any};
use http::{Method, HeaderValue};

const INVESTMENTS_CSV: &str = "investments.csv";

const ALLOW_CORS_ORIGIN: &str = "http://localhost:5173";
 




pub async fn start_app() {
    let cors = CorsLayer::new()
    .allow_origin(ALLOW_CORS_ORIGIN.parse::<HeaderValue>().unwrap())
    .allow_methods([Method::GET])
    .allow_headers(Any);
    let app = Router::new()
    .route("/investments", get(get_investments))
    .route("/banks", get(get_banks))
    .route("/funds", get(get_funds))
    .layer(cors);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    serve(listener, app).await.unwrap();
}


fn lazy_get_investments() -> LazyCsvReader {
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

    LazyCsvReader::new(PlRefPath::new(INVESTMENTS_CSV))
    .with_has_header(true)
    .with_schema(Some(Arc::new(investments_schema)))
    .with_try_parse_dates(true)
}


async fn get_df_investments(
    fields: Option<Vec<PlSmallStr>>,
    group_by: Option<Vec<PlSmallStr>>,
    filter: Option<HashMap<PlSmallStr,String>>
) -> PolarsResult<DataFrame> {
    tokio::task::spawn_blocking(|| {
        let mut query=lazy_get_investments().finish()?;
        query=match filter {
            None => query,
            Some(f) => {
                for (k,v) in f {
                    query=query.filter(col(k).cast(DataType::String).eq(lit(v)))
                }
                query
            }
        };
        query=match group_by {
            None => query,
            Some(g) => {
                query.group_by(g.into_iter().map(|n| col(n)).collect::<Vec<_>>()).agg([
                    col("Market value in EUR as of June 2025").sum().alias("market value"),
                    col("Market value (before value adjustments)").sum().alias("raw market value")
                ])
            }
        };
        query=match fields {
            None => query,
            Some(f) => {
                if f.len() == 1 {
                    query=query
                    .unique_stable(
                        Some(Selector::ByName{
                            names: f.clone().into(),
                            strict: true
                        }),UniqueKeepStrategy::Any)
                    .sort(f.clone(),Default::default());
                }
                query.select(f.into_iter().map(|n| col(n)).collect::<Vec<_>>())
            }
        };
        query.collect()
    }).await.unwrap()
}


#[derive(Deserialize)]
#[derive(Debug)]
struct GetQueryParameters {
    #[serde(default, rename = "field")]
    fields: Option<Vec<PlSmallStr>>,
    group_by: Option<Vec<PlSmallStr>>,
    #[serde(flatten)]
    filter: Option<HashMap<PlSmallStr,String>>
}



pub async fn get_investments(Query(params): Query<GetQueryParameters>) -> Result<Json<Value>,StatusCode> {
    let mut df = get_df_investments(
        params.fields,
        params.group_by,
        params.filter,
    ).await.map_err(|_| StatusCode::BAD_REQUEST)?;
    let mut buf = Vec::new();
    JsonWriter::new(&mut buf)
    .with_json_format(JsonFormat::Json)
    .finish(&mut df).map_err(|_| StatusCode::BAD_REQUEST)?;

    Json::from_bytes(&buf).map_err(|_| StatusCode::BAD_REQUEST)
}


pub async fn get_banks() -> Result<Json<Value>,StatusCode> {
    let mut df = get_df_investments(
        Some(vec!["Associated banking group".into()]),None,None
    ).await.map_err(|_| StatusCode::BAD_REQUEST)?;
    let mut buf = Vec::new();
    JsonWriter::new(&mut buf)
    .with_json_format(JsonFormat::Json)
    .finish(&mut df).map_err(|_| StatusCode::BAD_REQUEST)?;
    Json::from_bytes(&buf).map_err(|_| StatusCode::BAD_REQUEST)
}
pub async fn get_funds() -> Result<Json<Value>,StatusCode> {
    let mut df = get_df_investments(
        Some(vec!["Fund".into()]),None,None
    ).await.map_err(|_| StatusCode::BAD_REQUEST)?;
    let mut buf = Vec::new();
    JsonWriter::new(&mut buf)
    .with_json_format(JsonFormat::Json)
    .finish(&mut df).map_err(|_| StatusCode::BAD_REQUEST)?;
    Json::from_bytes(&buf).map_err(|_| StatusCode::BAD_REQUEST)
}






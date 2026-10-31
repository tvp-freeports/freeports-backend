//! The HTTP surface of the node (`docs/api.md`).

pub(crate) mod data;
pub(crate) mod grants;
pub(crate) mod node;
pub(crate) mod views;

use std::sync::Arc;
use std::time::Instant;

use axum::Router;
use axum::http::{HeaderName, HeaderValue, Method, header};
use axum::routing::get;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

use crate::config::CorsOrigins;
use crate::dataset::Dataset;
use crate::model::Model;

/// The settings the routes need, beyond the data.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The browser origins allowed to call the API.
    pub cors_origins: CorsOrigins,
    /// The public URL of the format repository, overriding the one `run.json` records.
    pub formats_repo_url: Option<String>,
}

impl Options {
    pub fn from_settings(settings: &crate::config::Settings) -> Self {
        Self {
            cors_origins: settings.cors_origins.clone(),
            formats_repo_url: settings.formats_repo_url.clone(),
        }
    }
}

/// What every request reads: the data as loaded, the model built from it, and the node's own
/// state.
#[derive(Clone)]
pub struct AppState {
    pub dataset: Arc<Dataset>,
    pub model: Arc<Model>,
    pub formats_repo_url: Option<Arc<str>>,
    pub started: Instant,
}

/// Every route of the node over `dataset`.
pub fn app(dataset: Arc<Dataset>, options: &Options) -> Router {
    let model = Arc::new(Model::build(&dataset));
    let state = AppState {
        dataset,
        model,
        formats_repo_url: options.formats_repo_url.as_deref().map(Arc::from),
        started: Instant::now(),
    };
    Router::new()
        .route("/", get(node::root))
        .route("/health", get(node::health))
        .route("/openapi.json", get(node::openapi))
        .route("/traceability", get(node::traceability))
        .route("/grants", get(grants::index))
        .route("/grants/{part}", get(grants::part))
        .route("/lists", get(views::lists))
        .route("/reports", get(views::reports))
        .route("/funds", get(views::funds))
        .route("/funds/{fund_id}", get(views::fund))
        .route("/funds/{fund_id}/holdings", get(views::fund_holdings))
        .route("/banking-groups", get(views::banking_groups))
        .route("/banking-groups/{name}", get(views::banking_group))
        .route("/fund-groups", get(views::fund_groups))
        .route("/fund-groups/{name}", get(views::fund_group))
        .route("/companies", get(views::companies))
        .route("/companies/{name}", get(views::company))
        .route("/data", get(data::index))
        .route("/data/output/{name}", get(data::output_table))
        .route("/data/additional/{name}", get(data::additional_table))
        .route("/data/input-db/{name}", get(data::input_db_table))
        .route("/data/output/run", get(data::run_document))
        .route("/data/output/replay", get(data::replay_document))
        .route(
            "/data/additional/additional",
            get(data::additional_document),
        )
        .route("/data/input-db/metadata", get(data::metadata_document))
        .route("/data/{class}/{name}", get(data::unknown_class))
        .with_state(state)
        .layer(axum::middleware::from_fn(crate::logging::request))
        .layer(cors_layer(&options.cors_origins))
}

fn cors_layer(origins: &CorsOrigins) -> CorsLayer {
    let allow = match origins {
        CorsOrigins::Any => AllowOrigin::from(Any),
        CorsOrigins::List(list) => AllowOrigin::list(
            list.iter()
                .map(|o| HeaderValue::from_str(o).expect("origins are checked by the settings")),
        ),
    };
    CorsLayer::new()
        .allow_origin(allow)
        .allow_methods([Method::GET, Method::HEAD])
        .allow_headers([header::ACCEPT])
        // Without this a page on another origin cannot read how many rows matched.
        .expose_headers([HeaderName::from_static("content-range")])
}

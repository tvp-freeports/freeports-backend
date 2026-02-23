use freeports_backend::start_app;
use axum::{
    Router,
    serve,
    routing::get,
};

#[tokio::main]
async fn main() {
    start_app().await;
}



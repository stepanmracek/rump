mod cache;
mod error;
mod handlers;
mod models;
mod mpd;
mod routes;
mod state;
mod templates;
mod text;

use crate::cache::AlbumArtCache;
use crate::mpd::Mpd;
use crate::routes::create_router;
use crate::state::AppState;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};
use tower_http::trace::TraceLayer;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let album_art_cache: Arc<Mutex<AlbumArtCache>> = Mutex::new(AlbumArtCache::new()).into();

    let (event_tx, _) = broadcast::channel(16);
    let mpd = Mpd::start(event_tx.clone())
        .await
        .expect("Failed to connect to MPD");

    let state = AppState {
        mpd,
        album_art_cache,
        event_tx,
    };

    let app = create_router(state).layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8000").await.unwrap();
    tracing::info!("listening on {}", listener.local_addr().unwrap());
    axum::serve(listener, app).await.unwrap();
}

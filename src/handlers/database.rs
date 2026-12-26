use crate::error::AppError;
use crate::handlers::library::render_page;
use crate::mpd;
use crate::state::AppState;
use crate::templates as t;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;

pub async fn get_database(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    let stats = state.mpd.stats().await?;
    let tabs = t::TabsTemplate {
        database_active: true,
        ..Default::default()
    };
    let mpd_addr = mpd::mpd_addr();
    let template = t::DatabaseTemplate { mpd_addr, stats };
    render_page(&state.mpd, &headers, tabs, template).await
}

pub async fn update_db(State(state): State<AppState>) -> Result<(), AppError> {
    state.mpd.update_db().await?;
    Ok(())
}

pub async fn update_status(State(state): State<AppState>) -> Result<impl IntoResponse, AppError> {
    let updating = state.mpd.get_status().await?.ubdating_db;
    let template = t::DatabaseUpdateStatusTemplate { updating };
    Ok(template)
}

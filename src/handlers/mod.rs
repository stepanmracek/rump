pub mod album_art;
pub mod controls;
pub mod database;
pub mod library;
pub mod now_playing;
pub mod playlist;
pub mod status;

use crate::error::AppError;
use crate::mpd::Mpd;
use crate::templates as t;
use axum::http::HeaderMap;
use axum::response::IntoResponse;

pub async fn render_page<P: std::fmt::Display>(
    mpd: &Mpd,
    headers: &HeaderMap,
    tab: t::Tab,
    page: P,
) -> Result<impl IntoResponse, AppError> {
    let tabs = t::TabsTemplate::from(tab);
    if headers.contains_key("HX-Request") {
        Ok(t::HtmxResponse { tabs, page }.into_response())
    } else {
        let error = mpd.stats().await.err().map(|e| e.to_string());
        Ok(t::IndexTemplate { error, page, tabs }.into_response())
    }
}

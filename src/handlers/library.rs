use crate::error::AppError;
use crate::models::{ArtistAlbumQuery, ArtistQuery, GenericQuery};
use crate::mpd::Mpd;
use crate::state::AppState;
use crate::templates as t;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;

pub async fn get_library(
    State(state): State<AppState>,
    Query(artists_search_query): Query<GenericQuery>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    let tabs = t::TabsTemplate {
        library_active: true,
        ..Default::default()
    };

    let query = artists_search_query.q;
    let artists = state.mpd.get_artists(&query).await?;
    let template = t::LibraryTemplate::new(artists, query);
    render_page(&state.mpd, &headers, tabs, template).await
}

pub async fn get_albums(
    State(state): State<AppState>,
    Query(query): Query<ArtistQuery>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    let albums = state.mpd.get_albums(&query.artist).await?;
    let tabs = t::TabsTemplate {
        library_active: true,
        ..Default::default()
    };
    let template = t::AlbumsTemplate {
        artist: query.artist,
        albums,
    };
    render_page(&state.mpd, &headers, tabs, template).await
}

pub async fn get_songs(
    State(state): State<AppState>,
    Query(q): Query<ArtistAlbumQuery>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    let songs = state.mpd.get_songs(&q.artist, &q.album).await?;
    let tabs = t::TabsTemplate {
        library_active: true,
        ..Default::default()
    };
    let template = t::AlbumSongsTemplate {
        artist: q.artist,
        album: q.album,
        songs,
    };
    render_page(&state.mpd, &headers, tabs, template).await
}

pub async fn render_page<P: std::fmt::Display>(
    mpd: &Mpd,
    headers: &HeaderMap,
    tabs: t::TabsTemplate,
    page: P,
) -> Result<impl IntoResponse, AppError> {
    if headers.contains_key("HX-Request") {
        Ok(t::HtmxResponse { tabs, page }.into_response())
    } else {
        let error = mpd.stats().await.err().map(|e| e.to_string());
        Ok(t::IndexTemplate { error, page, tabs }.into_response())
    }
}

pub async fn get_index(
    state: State<AppState>,
    artists_search_query: Query<GenericQuery>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    get_library(state, artists_search_query, headers).await
}

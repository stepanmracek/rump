use crate::models::ArtistAlbumQuery;
use crate::state::AppState;
use crate::{cache::get_set, error::AppError};
use axum::extract::{Query, State};
use axum::http::header;
use axum::response::IntoResponse;

pub async fn get_cover(
    State(state): State<AppState>,
    Query(q): Query<ArtistAlbumQuery>,
) -> Result<impl IntoResponse, AppError> {
    let cache_key = (q.artist.clone(), q.album.clone());
    let bytes = get_set(cache_key, state.album_art_cache, &state.mpd).await?;
    let content_type = match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Png) => "image/png",
        Ok(image::ImageFormat::WebP) => "image/webp",
        Ok(image::ImageFormat::Gif) => "image/gif",
        _ => "image/jpeg",
    };
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            // Covers practically never change; let the browser reuse them across pages
            // and across the player bar re-renders.
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        bytes,
    ))
}

use crate::error::AppError;
use crate::handlers::library::render_index;
use crate::mpd::Mpd;
use crate::state::AppState;
use crate::templates as t;
use askama::Template;
use axum::extract::ws::{WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use mpd_client::client::Subsystem;
use tokio::sync::broadcast::error::RecvError;

pub async fn get_now_playing(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, AppError> {
    let tabs = t::TabsTemplate {
        now_playing_active: true,
        ..Default::default()
    };

    if headers.contains_key("HX-Request") {
        Ok(t::NowPlayingTemplate { tabs: Some(tabs) }.into_response())
    } else {
        let index = render_index(
            &state.mpd,
            t::Page::NowPlaying(t::NowPlayingTemplate { tabs: None }),
            tabs,
        )
        .await?;
        Ok(index.into_response())
    }
}

pub async fn get_now_playing_content(
    State(state): State<AppState>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_ws_now_playing(state, socket))
}

/// Pushes the now-playing content whenever MPD reports a relevant change. Progress between
/// updates is interpolated in the browser (see `assets/app.js`), so no polling is needed.
async fn handle_ws_now_playing(state: AppState, mut socket: WebSocket) {
    let mpd = state.mpd;
    let mut rx = state.event_tx.subscribe();

    if send_now_playing_content(&mpd, &mut socket).await.is_err() {
        return;
    }

    loop {
        let refresh = match rx.recv().await {
            Ok(Subsystem::Player | Subsystem::Queue | Subsystem::Options) => true,
            Ok(_) => false,
            // Missed some events; the current state is all we need anyway.
            Err(RecvError::Lagged(_)) => true,
            Err(RecvError::Closed) => return,
        };
        if refresh && send_now_playing_content(&mpd, &mut socket).await.is_err() {
            return;
        }
    }
}

async fn send_now_playing_content(mpd: &Mpd, socket: &mut WebSocket) -> anyhow::Result<()> {
    let status = mpd.get_status().await?;
    let template = t::NowPlayingContentTemplate { status }.render()?;
    socket.send(template.into()).await?;

    Ok(())
}

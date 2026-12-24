use crate::mpd::{Album, Song, SongInQueue, Status};
use askama::Template;
use itertools::Itertools;

pub enum Page {
    Library(LibraryTemplate),
    Albums(AlbumsTemplate),
    Songs(AlbumSongsTemplate),
    NowPlaying(NowPlayingTemplate),
    Database(DatabaseTemplate),
    Playlist(PlaylistTemplate),
}

impl std::fmt::Display for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Page::Library(p) => p.fmt(f),
            Page::Albums(p) => p.fmt(f),
            Page::Songs(p) => p.fmt(f),
            Page::NowPlaying(p) => p.fmt(f),
            Page::Database(p) => p.fmt(f),
            Page::Playlist(p) => p.fmt(f),
        }
    }
}

#[derive(Template)]
#[template(path = "index.html")]
pub struct IndexTemplate {
    pub error: Option<String>,
    pub page: Page,
    pub tabs: TabsTemplate,
}

#[derive(Template, Default)]
#[template(path = "tabs.html")]
pub struct TabsTemplate {
    pub library_active: bool,
    pub playlist_active: bool,
    pub database_active: bool,
    pub now_playing_active: bool,
}

#[derive(Template)]
#[template(path = "library.html")]
pub struct LibraryTemplate {
    pub tabs: Option<TabsTemplate>,
    pub artists: Vec<(char, Vec<String>)>,
    pub query: String,
}

fn first_letter(s: &str) -> char {
    s.chars()
        .next()
        .unwrap_or_default()
        .to_uppercase()
        .next()
        .unwrap_or_default()
}

impl LibraryTemplate {
    pub fn new(
        tabs: Option<TabsTemplate>,
        artists_vec: Vec<String>,
        query: Option<String>,
    ) -> Self {
        let mut artists_vec = artists_vec.clone();
        artists_vec.sort_by_key(|a| a.to_lowercase());

        let artists = if artists_vec.len() <= 20 {
            vec![(' ', artists_vec)]
        } else {
            artists_vec
                .into_iter()
                .group_by(|artist| first_letter(artist))
                .into_iter()
                .map(|(key, group)| (key, group.collect_vec()))
                .collect_vec()
        };
        Self {
            tabs,
            artists,
            query: query.unwrap_or_default(),
        }
    }

    pub fn no_results(&self) -> bool {
        self.artists.iter().all(|(_, artists)| artists.is_empty())
    }
}

#[derive(Template)]
#[template(path = "albums.html")]
pub struct AlbumsTemplate {
    pub tabs: Option<TabsTemplate>,
    pub artist: String,
    pub albums: Vec<Album>,
}

#[derive(Template)]
#[template(path = "status.html")]
pub struct StatusTemplate {
    pub status: Status,
    pub background: Gradient,
}

#[derive(Clone, Copy)]
pub struct Gradient {
    pub start: Color,
    pub end: Color,
}

impl Default for Gradient {
    fn default() -> Self {
        Self {
            start: Color {
                r: 108,
                g: 95,
                b: 38,
            },
            end: Color {
                r: 52,
                g: 59,
                b: 98,
            },
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub fn from_floats(f: &[f32; 3]) -> Self {
        Self {
            r: (f[0] * 255.0).round() as u8,
            g: (f[1] * 255.0).round() as u8,
            b: (f[2] * 255.0).round() as u8,
        }
    }
}

#[derive(Template)]
#[template(path = "playlist.html")]
pub struct PlaylistTemplate {
    pub tabs: Option<TabsTemplate>,
}

#[derive(Template)]
#[template(path = "playlist_songs.html")]
pub struct PlaylistSongsTemplate {
    pub songs: Vec<SongInQueue>,
    pub status: Status,
}

#[derive(Template)]
#[template(path = "album_songs.html")]
pub struct AlbumSongsTemplate {
    pub tabs: Option<TabsTemplate>,
    pub artist: String,
    pub album: String,
    pub songs: Vec<Song>,
}

#[derive(Template)]
#[template(path = "database.html")]
pub struct DatabaseTemplate {
    pub tabs: Option<TabsTemplate>,
    pub mpd_addr: String,
    pub stats: mpd_client::responses::Stats,
}

#[derive(Template)]
#[template(path = "database_update_status.html")]
pub struct DatabaseUpdateStatusTemplate {
    pub updating: bool,
}

#[derive(Template)]
#[template(path = "now_playing.html")]
pub struct NowPlayingTemplate {
    pub tabs: Option<TabsTemplate>,
}

#[derive(Template)]
#[template(path = "now_playing_content.html")]
pub struct NowPlayingContentTemplate {
    pub status: Status,
}

mod filters {
    use chrono::DateTime;
    use std::fmt::Error;

    pub fn duration(total_seconds: u64) -> ::askama::Result<String> {
        let minutes = (total_seconds / 60) % 60;
        let hours = (total_seconds / 3600) % 24;
        let days = total_seconds / 86400;
        Ok(if days > 0 {
            format!("{days}d {hours}h {minutes}m")
        } else if hours > 0 {
            format!("{hours}h {minutes}m")
        } else {
            format!("{minutes}m {}s", total_seconds % 60)
        })
    }

    pub fn duration_m_s(total_seconds: &&f64) -> ::askama::Result<String> {
        let total_seconds = (**total_seconds) as u64;
        let seconds = total_seconds % 60;
        let minutes = total_seconds / 60;
        Ok(format!("{}:{:0>2}", minutes, seconds))
    }

    pub fn first_char<T: std::fmt::Display>(s: T) -> ::askama::Result<String> {
        Ok(s.to_string()
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_else(|| "#".to_string()))
    }

    pub fn datetime(unix_timestamp: &u64) -> ::askama::Result<String> {
        let secs = *unix_timestamp as i64;
        let datetime = DateTime::from_timestamp(secs, 0).ok_or(::askama::Error::Fmt(Error))?;
        Ok(format!("{}", datetime.format("%Y-%m-%d %H:%M UTC")))
    }
}

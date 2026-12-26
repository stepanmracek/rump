use crate::mpd::{Album, AlbumHit, Song, SongInQueue, Status};
use crate::text;
use askama::Template;
use itertools::Itertools;

#[derive(Template)]
#[template(path = "index.html")]
pub struct IndexTemplate<P: std::fmt::Display> {
    pub error: Option<String>,
    pub page: P,
    pub tabs: TabsTemplate,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Library,
    Playlist,
    NowPlaying,
    Database,
}

#[derive(Template, Default)]
#[template(path = "tabs.html")]
pub struct TabsTemplate {
    library_active: bool,
    playlist_active: bool,
    database_active: bool,
    now_playing_active: bool,
}

impl From<Tab> for TabsTemplate {
    fn from(tab: Tab) -> Self {
        match tab {
            Tab::Library => Self {
                library_active: true,
                ..Default::default()
            },
            Tab::Playlist => Self {
                playlist_active: true,
                ..Default::default()
            },
            Tab::NowPlaying => Self {
                now_playing_active: true,
                ..Default::default()
            },
            Tab::Database => Self {
                database_active: true,
                ..Default::default()
            },
        }
    }
}

#[derive(Template)]
#[template(source = "{{ tabs|e(\"none\") }}{{ page|e(\"none\") }}", ext = "html")]
pub struct HtmxResponse<P: std::fmt::Display> {
    pub tabs: TabsTemplate,
    pub page: P,
}

#[derive(Template)]
#[template(path = "library.html")]
pub struct LibraryTemplate {
    pub artists: Vec<(char, Vec<String>)>,
    pub albums: Vec<AlbumHit>,
    pub query: String,
}

/// Section an artist is listed under: its first letter without accents, uppercased
/// ("Årabrot" → `A`), or `#` for names starting with a digit, punctuation or anything
/// else that isn't a letter.
const NON_LETTER_GROUP: char = '#';

fn first_letter(folded: &str) -> char {
    match folded.chars().next() {
        Some(c) if c.is_alphabetic() => c.to_uppercase().next().unwrap_or(c),
        _ => NON_LETTER_GROUP,
    }
}

impl LibraryTemplate {
    pub fn new(artists_vec: Vec<String>, albums: Vec<AlbumHit>, query: Option<String>) -> Self {
        // Sort accent-insensitively with `#` first; `group_by` only merges adjacent items.
        let mut keyed = artists_vec
            .into_iter()
            .map(|artist| {
                let folded = text::fold(&artist);
                (first_letter(&folded), folded, artist)
            })
            .collect_vec();
        keyed.sort_by(|(l1, f1, a1), (l2, f2, a2)| {
            (*l1 != NON_LETTER_GROUP, f1, a1).cmp(&(*l2 != NON_LETTER_GROUP, f2, a2))
        });

        let artists = if keyed.len() <= 20 {
            vec![(
                ' ',
                keyed.into_iter().map(|(_, _, artist)| artist).collect(),
            )]
        } else {
            keyed
                .into_iter()
                .group_by(|(letter, _, _)| *letter)
                .into_iter()
                .map(|(letter, group)| (letter, group.map(|(_, _, artist)| artist).collect()))
                .collect_vec()
        };
        Self {
            artists,
            albums,
            query: query.unwrap_or_default(),
        }
    }

    pub fn no_artists(&self) -> bool {
        self.artists.iter().all(|(_, artists)| artists.is_empty())
    }

    pub fn no_results(&self) -> bool {
        self.no_artists() && self.albums.is_empty()
    }
}

#[derive(Template)]
#[template(path = "albums.html")]
pub struct AlbumsTemplate {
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
pub struct PlaylistTemplate;

#[derive(Template)]
#[template(path = "playlist_songs.html")]
pub struct PlaylistSongsTemplate {
    pub songs: Vec<SongInQueue>,
    pub status: Status,
}

#[derive(Template)]
#[template(path = "album_songs.html")]
pub struct AlbumSongsTemplate {
    pub artist: String,
    pub album: String,
    pub songs: Vec<Song>,
}

#[derive(Template)]
#[template(path = "database.html")]
pub struct DatabaseTemplate {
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
pub struct NowPlayingTemplate;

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

    pub fn datetime(unix_timestamp: &u64) -> ::askama::Result<String> {
        let secs = *unix_timestamp as i64;
        let datetime = DateTime::from_timestamp(secs, 0).ok_or(::askama::Error::Fmt(Error))?;
        Ok(format!("{}", datetime.format("%Y-%m-%d %H:%M UTC")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups(names: &[&str]) -> Vec<(char, Vec<String>)> {
        // > 20 artists so the list is split into letter groups
        let mut all: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        all.extend((0..20).map(|i| format!("Zz{i:02}")));
        LibraryTemplate::new(all, vec![], None).artists
    }

    #[test]
    fn non_letters_share_one_group_listed_first() {
        let g = groups(&[
            "Amenra",
            "-123 minut",
            "108",
            "...And You Will Know Us",
            "~tilde",
            "65daysofstatic",
        ]);
        assert_eq!(g[0].0, '#');
        assert_eq!(
            g[0].1,
            [
                "-123 minut",
                "...And You Will Know Us",
                "108",
                "65daysofstatic",
                "~tilde"
            ]
        );
        assert_eq!(g[1], ('A', vec!["Amenra".to_string()]));
        assert_eq!(g.iter().filter(|(k, _)| *k == '#').count(), 1);
    }

    #[test]
    fn letters_are_grouped_ignoring_case_and_accents() {
        let g = groups(&[
            "alt-J",
            "Archive",
            "Årabrot",
            "Architects",
            "Ólafur Arnalds",
            "Øystein Sevåg",
            "Čechomor",
            "Cult of Luna",
        ]);
        let group = |letter: char| {
            g.iter()
                .find(|(k, _)| *k == letter)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        assert_eq!(group('A'), ["alt-J", "Årabrot", "Architects", "Archive"]);
        assert_eq!(group('O'), ["Ólafur Arnalds", "Øystein Sevåg"]);
        assert_eq!(group('C'), ["Čechomor", "Cult of Luna"]);
        assert!(g.iter().all(|(k, _)| k.is_ascii() || *k == '#'));
    }
}

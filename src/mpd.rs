use anyhow::Result;
use bytes::{Bytes, BytesMut};
use mpd_client::client::{CommandError, ConnectionEvent, ConnectionEvents, Subsystem};
use mpd_client::responses::PlayState;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};

pub struct Album {
    pub album_name: String,
    pub year: Option<i32>,
}

/// An album found by library search, with the artist it is listed under.
pub struct AlbumHit {
    pub artist: String,
    pub album_name: String,
}

pub struct Status {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    // pub year: Option<i32>,
    pub play_state: mpd_client::responses::PlayState,
    pub has_next: bool,
    pub has_prev: bool,
    pub has_song: bool,
    pub repeat: bool,
    pub random: bool,
    // pub consume: bool,
    pub updating_db: bool,
    pub elapsed: Option<f64>,
    pub duration: Option<f64>,
}

impl Status {
    pub fn is_playing(&self) -> bool {
        self.play_state == PlayState::Playing
    }

    /// Progress of the current song in percent (0-100).
    pub fn progress(&self) -> Option<f64> {
        match (self.elapsed, self.duration) {
            (Some(elapsed), Some(duration)) if duration > 0.0 => {
                Some((elapsed * 100.0 / duration).clamp(0.0, 100.0))
            }
            _ => None,
        }
    }
}

pub struct SongInQueue {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

pub struct Song {
    pub url: String,
    // pub artist: String,
    // pub album: String,
    pub title: String,
    pub year: Option<i32>,
}

/// Placeholder for albums without (readable) art. Embedded so it doesn't depend on the
/// working directory the server was started from.
/// MPD protocol error code for a missing file or resource.
const ACK_ERROR_NO_EXIST: u64 = 50;

pub static FALLBACK_COVER: &[u8] = include_bytes!("../assets/lp.png");

/// Max size of one binary chunk requested from MPD (see `Mpd::connect`).
const BINARY_LIMIT: usize = 4 * 1024 * 1024;

type SharedClient = Arc<RwLock<mpd_client::Client>>;

/// Delay before trying to reopen a lost MPD connection.
const RECONNECT_DELAY: std::time::Duration = std::time::Duration::from_secs(5);

/// Access to MPD over separate connections, so traffic on one never delays another:
///
/// - **commands**: everything the UI asks for (status, playback, queue, library).
/// - **covers**: album art only. A large embedded cover can keep a connection busy for
///   a second or more; on the command connection that would stall every click.
/// - **events** (owned by its supervisor task, see [`Mpd::start`]): never sends commands,
///   so it sits in MPD's `idle` all the time and reports changes within milliseconds.
///   `mpd_client` waits 100 ms after the last command before it idles again, so on a
///   shared connection every change notification arrived at least 100 ms late, and
///   not at all while commands kept coming (e.g. a page of covers loading).
#[derive(Clone)]
pub struct Mpd {
    commands: SharedClient,
    covers: SharedClient,
}

pub fn get_single_tag_value<T>(
    song: &mpd_client::responses::Song,
    tag: &mpd_client::tag::Tag,
) -> Option<T>
where
    T: std::str::FromStr,
{
    song.tags
        .get(tag)
        .and_then(|tag_values| tag_values.first())
        .and_then(|d| d.parse::<T>().ok())
}

pub fn mpd_addr() -> String {
    let host = std::env::var("MPD_HOST").unwrap_or("localhost".to_string());
    let port = std::env::var("MPD_PORT").unwrap_or("6600".to_string());
    format!("{host}:{port}")
}

pub fn scale_down_if_needed(bytes: BytesMut, max_size: u32) -> Result<Bytes> {
    let img = image::load_from_memory(&bytes)?;
    if img.width() > max_size {
        let resized = image::imageops::resize(
            &img,
            max_size,
            max_size,
            image::imageops::FilterType::Triangle,
        );
        // JPEG is ~8x smaller than PNG for photographic cover art.
        let rgb = image::DynamicImage::ImageRgba8(resized).into_rgb8();
        let mut cursor = std::io::Cursor::new(vec![]);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, 88).encode_image(&rgb)?;
        Ok(Bytes::from(cursor.into_inner()))
    } else {
        Ok(bytes.freeze())
    }
}

/// `find` command for all songs of an album.
fn album_songs(artist: &str, album: &str) -> mpd_client::commands::Find {
    mpd_client::commands::Find::new(
        mpd_client::filter::Filter::new(
            mpd_client::tag::Tag::Artist,
            mpd_client::filter::Operator::Equal,
            artist.replace("\"", "\\\""),
        )
        .and(mpd_client::filter::Filter::new(
            mpd_client::tag::Tag::Album,
            mpd_client::filter::Operator::Equal,
            album.replace("\"", "\\\""),
        )),
    )
}

/// Keeps one MPD connection alive: waits until it closes, then reconnects (retrying every
/// [`RECONNECT_DELAY`]) and swaps the new client into `client`. With `event_tx`, the
/// connection's change notifications are forwarded there.
async fn supervise(
    name: &'static str,
    client: SharedClient,
    mut events: ConnectionEvents,
    event_tx: Option<broadcast::Sender<Subsystem>>,
) {
    loop {
        while let Some(event) = events.next().await {
            if let (Some(tx), ConnectionEvent::SubsystemChange(subsystem)) = (&event_tx, event) {
                let _ = tx.send(subsystem);
            }
        }

        tracing::warn!("MPD {name} connection lost, reconnecting...");
        loop {
            tokio::time::sleep(RECONNECT_DELAY).await;
            match Mpd::connect().await {
                Ok((new_client, new_events)) => {
                    *client.write().await = new_client;
                    events = new_events;
                    tracing::info!("Reconnected MPD {name} connection");
                    if let Some(tx) = &event_tx {
                        // Changes may have been missed while disconnected.
                        let _ = tx.send(Subsystem::Player);
                    }
                    break;
                }
                Err(e) => tracing::error!("Failed to reconnect MPD {name} connection: {e}"),
            }
        }
    }
}

impl Mpd {
    /// Opens all connections and spawns a task per connection that reopens it when lost.
    /// MPD change notifications from the event connection are forwarded to `event_tx`.
    pub async fn start(event_tx: broadcast::Sender<Subsystem>) -> Result<Self> {
        let (commands, commands_events) = Self::connect().await?;
        let (covers, covers_events) = Self::connect().await?;
        let (events, events_events) = Self::connect().await?;

        let mpd = Self {
            commands: Arc::new(RwLock::new(commands)),
            covers: Arc::new(RwLock::new(covers)),
        };
        tokio::spawn(supervise(
            "command",
            mpd.commands.clone(),
            commands_events,
            None,
        ));
        tokio::spawn(supervise("cover", mpd.covers.clone(), covers_events, None));
        // The event connection's client is only held so the connection stays open.
        let events = Arc::new(RwLock::new(events));
        tokio::spawn(supervise("event", events, events_events, Some(event_tx)));

        Ok(mpd)
    }

    pub async fn connect() -> Result<(mpd_client::Client, mpd_client::client::ConnectionEvents)> {
        let addr = mpd_addr();
        let connection = tokio::net::TcpStream::connect(addr).await?;
        let (mpd_client, connection_events) = mpd_client::Client::connect(connection).await?;

        // MPD sends binary data (album art) in 8 KiB chunks by default. Each `readpicture`
        // chunk makes MPD re-parse the whole audio file, so a ~2 MB embedded cover took
        // ~240 round trips (>10 s). One large chunk brings that down to well under a second.
        // Older MPD versions (< 0.22.4) don't know this command; that's not fatal.
        if let Err(e) = mpd_client
            .command(mpd_client::commands::SetBinaryLimit(BINARY_LIMIT))
            .await
        {
            tracing::warn!("Failed to raise MPD binarylimit, album art will load slowly: {e}");
        }

        Ok((mpd_client, connection_events))
    }

    pub async fn get_artists(&self, name_filter: &Option<String>) -> Result<Vec<String>> {
        let cmd = mpd_client::commands::List::new(mpd_client::tag::Tag::Artist);
        let response = self.commands.read().await.command(cmd).await?;

        let name_filter = name_filter.as_deref().map(crate::text::fold);
        Ok(response
            .into_iter()
            .filter(|artist| match &name_filter {
                Some(name_filter) => crate::text::fold(artist).contains(name_filter),
                None => true,
            })
            .collect::<Vec<_>>())
    }

    /// Albums whose title contains `query`, ignoring case and accents.
    pub async fn search_albums(&self, query: &str) -> Result<Vec<AlbumHit>> {
        let query = crate::text::fold(query);
        if query.is_empty() {
            return Ok(Vec::new());
        }
        // One `list album group artist` for the whole library, filtered locally.
        let cmd = mpd_client::commands::List::new(mpd_client::tag::Tag::Album)
            .group_by([mpd_client::tag::Tag::Artist]);
        let response = self.commands.read().await.command(cmd).await?;

        let mut hits = response
            .grouped_values()
            .filter(|(album, _)| !album.is_empty() && crate::text::fold(album).contains(&query))
            .map(|(album, [artist])| AlbumHit {
                artist: artist.to_string(),
                album_name: album.to_string(),
            })
            .collect::<Vec<_>>();
        hits.sort_by_cached_key(|hit| {
            (
                crate::text::fold(&hit.album_name),
                crate::text::fold(&hit.artist),
            )
        });
        Ok(hits)
    }

    pub async fn get_songs(&self, artist: &str, album: &str) -> Result<Vec<Song>> {
        let cmd = album_songs(artist, album);
        let mut result = self.commands.read().await.command(cmd).await?;

        result.sort_by_key(|song| song.number());
        Ok(result
            .into_iter()
            .map(|song| Song {
                // artist: get_single_tag_value(&song, &mpd_client::tag::Tag::Artist).unwrap_or_default(),
                // album: get_single_tag_value(&song, &mpd_client::tag::Tag::Album).unwrap_or_default(),
                title: get_single_tag_value(&song, &mpd_client::tag::Tag::Title)
                    .unwrap_or_default(),
                year: get_single_tag_value(&song, &mpd_client::tag::Tag::Date),
                url: song.url,
            })
            .collect())
    }

    pub async fn album_art(&self, artist: &str, album: &str) -> Result<Bytes> {
        let fallback = || Bytes::from_static(FALLBACK_COVER);

        // Both the lookup and the (possibly slow) art transfer use the cover connection.
        let covers = self.covers.read().await;
        let Some(url) = covers
            .command(album_songs(artist, album))
            .await?
            .into_iter()
            .min_by_key(|song| song.number())
            .map(|first_song| first_song.url)
        else {
            return Ok(fallback());
        };

        let art = match covers.album_art(&url).await {
            Ok(art) => art,
            // ACK [50] "No file exists": MPD found neither embedded art nor a
            // cover file. That's a definitive answer, so show the placeholder.
            // Other errors may be transient and are propagated (not cached).
            Err(CommandError::ErrorResponse { error, .. }) if error.code == ACK_ERROR_NO_EXIST => {
                None
            }
            Err(e) => return Err(e.into()),
        }
        .and_then(|(bytes, _)| match scale_down_if_needed(bytes, 256) {
            Ok(art) => Some(art),
            Err(e) => {
                tracing::warn!("Unreadable album art for {artist} - {album}: {e}");
                None
            }
        });

        Ok(art.unwrap_or_else(fallback))
    }

    pub async fn get_albums(&self, artist: &str) -> Result<Vec<Album>> {
        // One `find` for all of the artist's songs, grouped by album locally.
        let cmd = mpd_client::commands::Find::new(mpd_client::filter::Filter::new(
            mpd_client::tag::Tag::Artist,
            mpd_client::filter::Operator::Equal,
            artist.replace("\"", "\\\""),
        ));
        let songs = self.commands.read().await.command(cmd).await?;

        // album name -> ((disc, track) of the first track seen so far, year of that track)
        let mut by_album: std::collections::BTreeMap<String, ((u64, u64), Option<i32>)> =
            std::collections::BTreeMap::new();
        for song in &songs {
            let album_name = song.album().unwrap_or_default().to_string();
            let number = song.number();
            let year = get_single_tag_value(song, &mpd_client::tag::Tag::Date);
            let entry = by_album.entry(album_name).or_insert((number, year));
            // Take the year from the album's first track, matching `get_songs` ordering
            // (ties keep MPD's order, like its stable sort).
            if number < entry.0 {
                *entry = (number, year);
            }
        }

        let mut albums = by_album
            .into_iter()
            .map(|(album_name, (_, year))| Album { album_name, year })
            .collect::<Vec<_>>();
        albums.sort_by_key(|album| album.year);
        Ok(albums)
    }

    pub async fn get_status(&self) -> Result<Status> {
        let (status, current_song) = self
            .commands
            .read()
            .await
            .command_list((
                mpd_client::commands::Status,
                mpd_client::commands::CurrentSong,
            ))
            .await?;

        let play_state = status.state;
        let has_song = status.current_song.is_some();
        let has_next = play_state != PlayState::Stopped
            && status
                .current_song
                .is_some_and(|current_song| current_song.0 .0 + 1 < status.playlist_length);
        let has_prev = play_state != PlayState::Stopped && has_song;

        let title = current_song
            .as_ref()
            .and_then(|song| song.song.title().map(|s| s.to_string()));
        let artist = current_song
            .as_ref()
            .and_then(|song| song.song.artists().first().map(|s| s.to_string()));
        let album = current_song
            .as_ref()
            .and_then(|song| song.song.album().map(|s| s.to_string()));
        // let year = current_song
        //     .as_ref()
        //     .and_then(|song| get_single_tag_value::<i32>(&song.song, &mpd_client::tag::Tag::Date));
        let elapsed = status.elapsed.map(|e| e.as_secs_f64());
        let duration = status.duration.map(|d| d.as_secs_f64());

        Ok(Status {
            title,
            artist,
            album,
            // year,
            play_state,
            has_next,
            has_prev,
            has_song,
            // consume: status.consume,
            repeat: status.repeat,
            random: status.random,
            updating_db: status.update_job.is_some(),
            elapsed,
            duration,
        })
    }

    pub async fn prev(&self) -> Result<()> {
        self.commands
            .read()
            .await
            .command(mpd_client::commands::Previous)
            .await?;
        Ok(())
    }

    pub async fn next(&self) -> Result<()> {
        self.commands
            .read()
            .await
            .command(mpd_client::commands::Next)
            .await?;
        Ok(())
    }

    pub async fn pause(&self, pause: bool) -> Result<()> {
        self.commands
            .read()
            .await
            .command(mpd_client::commands::SetPause(pause))
            .await?;
        Ok(())
    }

    pub async fn seek(&self, position: std::time::Duration) -> Result<()> {
        self.commands
            .read()
            .await
            .command(mpd_client::commands::Seek(
                mpd_client::commands::SeekMode::Absolute(position),
            ))
            .await?;
        Ok(())
    }

    pub async fn play(&self) -> Result<()> {
        self.commands
            .read()
            .await
            .command(mpd_client::commands::Play::current())
            .await?;
        Ok(())
    }

    pub async fn play_song(&self, song_id: u64) -> Result<()> {
        self.commands
            .read()
            .await
            .command(mpd_client::commands::Play::song(
                mpd_client::commands::SongId(song_id),
            ))
            .await?;
        Ok(())
    }

    pub async fn play_song_by_url(&self, url: &str) -> Result<()> {
        let song_id = self
            .commands
            .read()
            .await
            .command_list((
                mpd_client::commands::ClearQueue,
                mpd_client::commands::Add::uri(url),
            ))
            .await?
            .1;
        self.play_song(song_id.0).await?;
        Ok(())
    }

    pub async fn append_song_by_url(&self, url: &str) -> Result<()> {
        self.commands
            .read()
            .await
            .command(mpd_client::commands::Add::uri(url))
            .await?;
        Ok(())
    }

    pub async fn get_playlist(&self) -> Result<Vec<SongInQueue>> {
        let (queue, current_song) = self
            .commands
            .read()
            .await
            .command_list((
                mpd_client::commands::Queue,
                mpd_client::commands::CurrentSong,
            ))
            .await?;

        Ok(queue
            .iter()
            .map(|song| SongInQueue {
                id: song.id.0,
                artist: song
                    .song
                    .artists()
                    .first()
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
                title: song.song.title().map(|s| s.to_string()).unwrap_or_default(),
                playing: current_song
                    .as_ref()
                    .is_some_and(|current_song| current_song.id == song.id),
            })
            .collect())
    }

    pub async fn remove_from_playlist(&self, song_id: u64) -> Result<()> {
        self.commands
            .read()
            .await
            .command(mpd_client::commands::Delete::id(song_id.into()))
            .await?;
        Ok(())
    }

    pub async fn clear_playlist(&self) -> Result<()> {
        self.commands
            .read()
            .await
            .command(mpd_client::commands::ClearQueue)
            .await?;
        Ok(())
    }

    pub async fn append_album_to_playlist(&self, artist: &str, album: &str) -> Result<()> {
        let songs = self.get_songs(artist, album).await?;
        let commands = songs
            .iter()
            .map(|song| mpd_client::commands::Add::uri(&song.url))
            .collect::<Vec<_>>();
        self.commands.read().await.command_list(commands).await?;
        Ok(())
    }

    pub async fn play_album(&self, artist: &str, album: &str) -> Result<()> {
        self.clear_playlist().await?;
        let songs = self.get_songs(artist, album).await?;
        let commands = songs
            .iter()
            .map(|song| mpd_client::commands::Add::uri(&song.url))
            .collect::<Vec<_>>();
        let ids = self.commands.read().await.command_list(commands).await?;
        if let Some(id) = ids.first() {
            self.play_song(id.0).await?;
        }
        Ok(())
    }

    pub async fn toggle_repeat(&self) -> Result<()> {
        let repeat = self
            .commands
            .read()
            .await
            .command(mpd_client::commands::Status)
            .await?
            .repeat;
        self.commands
            .read()
            .await
            .command(mpd_client::commands::SetRepeat(!repeat))
            .await?;
        Ok(())
    }

    pub async fn toggle_random(&self) -> Result<()> {
        let random = self
            .commands
            .read()
            .await
            .command(mpd_client::commands::Status)
            .await?
            .random;
        self.commands
            .read()
            .await
            .command(mpd_client::commands::SetRandom(!random))
            .await?;
        Ok(())
    }

    pub async fn stats(&self) -> Result<mpd_client::responses::Stats> {
        Ok(self
            .commands
            .read()
            .await
            .command(mpd_client::commands::Stats)
            .await?)
    }

    pub async fn update_db(&self) -> Result<()> {
        self.commands
            .read()
            .await
            .command(mpd_client::commands::Update::new())
            .await?;
        Ok(())
    }
}

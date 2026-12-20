use base64::Engine;
use image::RgbaImage;
use serde_json::{json, Value};
use std::{
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
use windows::{
    core::Result,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Storage::Streams::DataReader,
};
#[derive(Clone, Default)]
pub struct Track {
    title: String,
    artist: String,
    source: String,
    name: String,
    pid: u32,
    position: u64,
    duration: u64,
    seekable: bool,
    connected: bool,
    sample: Option<Instant>,
    pub playing: bool,
    art: Option<RgbaImage>,
    url: String,
}
impl Track {
    pub fn visible(&self) -> bool {
        !self.source.is_empty()
    }
    pub fn label(&self) -> String {
        if self.artist.is_empty() {
            self.title.clone()
        } else {
            format!("{} · {}", self.title, self.artist)
        }
    }
    pub fn model(&self) -> Value {
        let volume = crate::controls::audio("").unwrap_or_default();
        let mut tone = "#343943".to_string();
        if let Some(img) = &self.art {
            let mut rgb = [0u64; 3];
            for p in img.pixels().step_by(17) {
                for (i, c) in rgb.iter_mut().enumerate() {
                    *c += u64::from(p[2 - i])
                }
            }
            let count = img.pixels().step_by(17).len() as u64;
            let tint = |i: usize| 32 + rgb[i] / count.max(1) / 5;
            tone = format!("#{:02x}{:02x}{:02x}", tint(0), tint(1), tint(2))
        }
        let elapsed = if self.playing {
            self.sample.map_or(0, |t| t.elapsed().as_secs())
        } else {
            0
        };
        json!({"title":self.title,"artist":self.artist,"cover":self.url,"playing":self.playing,"level":volume["level"],
        "source":self.name,"pid":self.pid,"mixer":crate::mixer::sessions(None).unwrap_or_default(),"tone":tone,
        "duration":self.duration,"position":(self.position+elapsed).min(self.duration),"canSeek":self.seekable,"connected":self.connected})
    }
    pub fn cover(&self, s: i32) -> RgbaImage {
        let n = s.max(1) as u32;
        let mut img = self
            .art
            .as_ref()
            .map(|pic| image::imageops::resize(pic, n, n, image::imageops::FilterType::Triangle))
            .unwrap_or_else(|| RgbaImage::from_pixel(n, n, image::Rgba([144, 98, 61, 255])));
        for (x, y, p) in img.enumerate_pixels_mut() {
            let r = n as f32 * 0.23;
            if (r - x.min(n - 1 - x) as f32)
                .max(0.)
                .hypot((r - y.min(n - 1 - y) as f32).max(0.))
                > r + 0.3
            {
                p.0 = [0; 4]
            }
        }
        img
    }
}
fn art(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<(RgbaImage, String)> {
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let n = stream.Size().ok()?;
    if !(1..=8_388_608).contains(&n) {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let count = reader.LoadAsync(n as u32).ok()?.join().ok()?;
    let mut data = vec![0; count as usize];
    reader.ReadBytes(&mut data).ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut img = reader
        .decode()
        .ok()?
        .resize_to_fill(256, 256, image::imageops::FilterType::Triangle)
        .into_rgba8();
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).ok()?;
    for p in img.pixels_mut() {
        p.0.swap(0, 2)
    }
    crate::skin::premultiply(&mut img);
    Some((
        img,
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png.into_inner())
        ),
    ))
}
fn playing(s: &Session) -> bool {
    s.GetPlaybackInfo()
        .and_then(|i| i.PlaybackStatus())
        .is_ok_and(|v| v == Status::Playing)
}
fn current(manager: &Manager, old: &Track, command: bool) -> Result<Option<Session>> {
    let sessions = manager.GetSessions()?;
    let mut previous = manager.GetCurrentSession().ok().filter(|s| {
        s.SourceAppUserModelId()
            .is_ok_and(|id| id == old.source.as_str())
    });
    let mut active = manager.GetCurrentSession().ok().filter(playing);
    for i in 0..sessions.Size()? {
        let s = sessions.GetAt(i)?;
        if previous.is_none()
            && s.SourceAppUserModelId()
                .is_ok_and(|id| id == old.source.as_str())
        {
            previous = Some(s.clone());
        }
        if active.is_none() && playing(&s) {
            active = Some(s)
        }
    }
    Ok(crate::behavior::choose_session(previous, active, command))
}
fn update(manager: &Manager, cmd: &str, old: &Track) -> Result<Option<Track>> {
    let Some(session) = current(manager, old, !cmd.is_empty())? else {
        if !old.visible() {
            return Ok(None);
        }
        if crate::mixer::alive(old.pid) {
            return Ok(old.connected.then(|| Track {
                connected: false,
                playing: false,
                seekable: false,
                ..old.clone()
            }));
        }
        return Ok(Some(Track::default()));
    };
    match cmd {
        "prev" => {
            session.TrySkipPreviousAsync()?.join()?;
        }
        "next" => {
            session.TrySkipNextAsync()?.join()?;
        }
        "toggle" => {
            session.TryTogglePlayPauseAsync()?.join()?;
        }
        _ => {
            if let Some(sec) = cmd
                .strip_prefix("seek:")
                .and_then(|s| s.parse::<u32>().ok())
            {
                if old.seekable && u64::from(sec) <= old.duration {
                    session
                        .TryChangePlaybackPositionAsync(i64::from(sec) * 10_000_000)?
                        .join()?;
                }
            }
        }
    }
    let playing = playing(&session);
    let source = session.SourceAppUserModelId()?.to_string();
    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    let mut title = props.Title()?.to_string();
    let mut artist = props.Artist()?.to_string();
    if title.is_empty() && source == old.source {
        title = old.title.clone();
        artist = old.artist.clone()
    }
    let same = source == old.source && title == old.title && artist == old.artist;
    let timeline = session.GetTimelineProperties().ok();
    let position = timeline
        .as_ref()
        .and_then(|t| t.Position().ok())
        .map_or(0, |t| t.Duration.max(0) as u64 / 10_000_000);
    let duration = timeline
        .and_then(|t| t.EndTime().ok())
        .map_or(0, |t| t.Duration.max(0) as u64 / 10_000_000);
    let seekable = session
        .GetPlaybackInfo()
        .and_then(|p| p.Controls())
        .and_then(|c| c.IsPlaybackPositionEnabled())
        .unwrap_or(false);
    let expected = old.position
        + old
            .sample
            .filter(|_| old.playing)
            .map_or(0, |t| t.elapsed().as_secs());
    if same
        && old.connected
        && playing == old.playing
        && duration == old.duration
        && seekable == old.seekable
        && cmd.is_empty()
        && (position == old.position || position.abs_diff(expected) < 3)
    {
        return Ok(None);
    }
    let mut track = if same {
        old.clone()
    } else {
        let (art, url) = art(&props)
            .map(|(img, url)| (Some(img), url))
            .unwrap_or_default();
        let (pid, name) = crate::mixer::owner(&source)
            .unwrap_or_else(|| (0, source.rsplit('!').next().unwrap_or(&source).to_owned()));
        Track {
            source,
            title,
            artist,
            art,
            url,
            pid,
            name,
            ..Default::default()
        }
    };
    track.connected = true;
    track.playing = playing;
    track.position = position;
    track.duration = duration;
    track.sample = Some(Instant::now());
    track.seekable = seekable;
    Ok(Some(track))
}
struct Worker {
    tx: Sender<String>,
    rx: Receiver<Option<Track>>,
}
impl Worker {
    fn new() -> Self {
        let (tx, commands) = mpsc::channel::<String>();
        let (out, rx) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            use windows::Win32::System::Com::*;
            let init = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut manager = None;
            let mut last = Track::default();
            let mut failed = 0;
            while let Ok(cmd) = commands.recv() {
                let result = (|| {
                    if manager.is_none() {
                        manager = Some(Manager::RequestAsync()?.join()?)
                    }
                    update(manager.as_ref().unwrap(), &cmd, &last)
                })();
                let next = match result {
                    Ok(track) => {
                        failed = 0;
                        track
                    }
                    Err(_) => {
                        manager = None;
                        failed += 1;
                        (failed >= 3 && last.visible() && !crate::mixer::alive(last.pid))
                            .then(Track::default)
                    }
                };
                if let Some(t) = &next {
                    last = t.clone()
                }
                if out.send(next).is_err() {
                    break;
                }
            }
            drop(manager);
            if init.is_ok() {
                CoUninitialize()
            }
        });
        Self { tx, rx }
    }
}
#[derive(Default)]
pub struct Player {
    pub track: Track,
    worker: Option<Worker>,
    next: Option<Instant>,
    busy: bool,
}
impl Player {
    pub fn command(&mut self, cmd: &str) {
        if let Some(w) = &self.worker {
            let _ = w.tx.send(cmd.to_owned());
            self.next = None
        }
    }
    pub fn poll(&mut self, now: Instant, enabled: bool) -> bool {
        if !enabled {
            if self.worker.is_some() {
                *self = Self::default();
                return true;
            }
            return false;
        }
        let w = self.worker.get_or_insert_with(Worker::new);
        let mut changed = false;
        while let Ok(next) = w.rx.try_recv() {
            self.busy = false;
            if let Some(track) = next {
                self.track = track;
                changed = true
            }
        }
        if !self.busy && self.next.is_none_or(|t| t <= now) {
            self.busy = w.tx.send(String::new()).is_ok();
            self.next =
                Some(now + Duration::from_millis(if self.track.playing { 600 } else { 1050 }))
        }
        changed
    }
}

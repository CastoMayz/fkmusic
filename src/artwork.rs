use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Cursor,
    process::Stdio,
    time::{Duration, Instant},
};

use iced::{Color, Task, widget::image::Handle};
use image::{ImageReader, Limits};
use tokio::{io::AsyncReadExt, process::Command};

use crate::{Message, source::checked_artwork};

const CONCURRENT: usize = 6;
const THUMBNAIL_CACHE_SIZE: usize = 256;
const COVER_CACHE_SIZE: usize = 4;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const THUMBNAIL: u32 = 160;
const COVER_EDGE: u32 = 960;
const FAILURE_RETRY: Duration = Duration::from_secs(12);

#[derive(Clone, Copy)]
pub enum ArtworkKind {
    Thumbnail,
    Cover,
}

#[derive(Default)]
pub struct Artwork {
    thumbnails: ImageCache,
    covers: ImageCache,
}

#[derive(Default)]
struct ImageCache {
    images: HashMap<String, ImageEntry>,
    order: VecDeque<String>,
    loading: HashSet<String>,
}

enum ImageEntry {
    Ready {
        handle: Handle,
        accent: Option<Color>,
    },
    RetryAfter(Instant),
}

impl ImageCache {
    fn get(&self, url: &str) -> Option<Handle> {
        match self.images.get(url)? {
            ImageEntry::Ready { handle, .. } => Some(handle.clone()),
            ImageEntry::RetryAfter(_) => None,
        }
    }

    fn accent(&self, url: &str) -> Option<Color> {
        match self.images.get(url)? {
            ImageEntry::Ready { accent, .. } => *accent,
            ImageEntry::RetryAfter(_) => None,
        }
    }

    fn begin(&mut self, url: &str, now: Instant) -> bool {
        match self.images.get(url) {
            Some(ImageEntry::Ready { .. }) => return false,
            Some(ImageEntry::RetryAfter(retry)) if *retry > now => return false,
            Some(ImageEntry::RetryAfter(_)) => {
                self.images.remove(url);
                self.order.retain(|entry| entry != url);
            }
            None => {}
        }
        self.loading.insert(url.to_owned())
    }
}

impl Artwork {
    pub fn get(&self, url: &str) -> Option<Handle> {
        self.thumbnails.get(url)
    }

    pub fn cover(&self, url: &str) -> Option<Handle> {
        self.covers.get(url)
    }

    pub fn accent(&self, url: &str) -> Option<Color> {
        self.thumbnails
            .accent(url)
            .or_else(|| self.covers.accent(url))
    }

    fn cache_mut(&mut self, kind: ArtworkKind) -> &mut ImageCache {
        match kind {
            ArtworkKind::Thumbnail => &mut self.thumbnails,
            ArtworkKind::Cover => &mut self.covers,
        }
    }

    pub fn complete(&mut self, kind: ArtworkKind, url: String, image: Option<Handle>) {
        let capacity = match kind {
            ArtworkKind::Thumbnail => THUMBNAIL_CACHE_SIZE,
            ArtworkKind::Cover => COVER_CACHE_SIZE,
        };
        let cache = self.cache_mut(kind);
        cache.loading.remove(&url);
        if cache.images.len() == capacity
            && let Some(old) = cache.order.pop_front()
        {
            cache.images.remove(&old);
        }
        cache.order.push_back(url.clone());
        let entry = image.map_or_else(
            || ImageEntry::RetryAfter(Instant::now() + FAILURE_RETRY),
            |handle| {
                let accent = sample_accent(&handle);
                ImageEntry::Ready { handle, accent }
            },
        );
        cache.images.insert(url, entry);
    }

    pub fn load<'a>(
        &mut self,
        covers: impl IntoIterator<Item = (&'a str, &'a [String])>,
        thumbnails: impl IntoIterator<Item = (&'a str, &'a [String])>,
    ) -> Task<Message> {
        let urls = covers
            .into_iter()
            .map(|(url, alternatives)| (ArtworkKind::Cover, url, alternatives))
            .chain(
                thumbnails
                    .into_iter()
                    .map(|(url, alternatives)| (ArtworkKind::Thumbnail, url, alternatives)),
            );
        let mut tasks = Vec::new();
        let now = Instant::now();
        for (kind, url, alternatives) in urls {
            if self.thumbnails.loading.len() + self.covers.loading.len() >= CONCURRENT {
                break;
            }
            if !self.cache_mut(kind).begin(url, now) {
                continue;
            }
            let url = url.to_owned();
            let alternatives = alternatives.to_vec();
            tasks.push(Task::perform(
                async move {
                    let handle = download_artwork(&url, &alternatives, kind).await;
                    (url, handle)
                },
                move |(url, image)| Message::ArtworkLoaded(kind, url, image),
            ));
        }
        Task::batch(tasks)
    }
}

async fn download_artwork(url: &str, alternatives: &[String], kind: ArtworkKind) -> Option<Handle> {
    tokio::time::timeout(Duration::from_secs(10), async {
        for address in std::iter::once(url).chain(alternatives.iter().take(2).map(String::as_str)) {
            if let Some(image) = download(address, kind).await {
                return Some(image);
            }
        }
        tokio::time::sleep(Duration::from_millis(350)).await;
        download(url, kind).await
    })
    .await
    .ok()
    .flatten()
}

async fn download(raw: &str, kind: ArtworkKind) -> Option<Handle> {
    let url = checked_artwork(raw)?;
    let mut child = Command::new("curl")
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--proto",
            "=https",
            "--connect-timeout",
            "3",
            "--max-time",
            "4",
            "--max-filesize",
            "2097152",
            "--",
        ])
        .arg(url.as_str())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let output = child.stdout.take()?;
    let mut bytes = Vec::new();
    output
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .ok()?;
    if bytes.len() > MAX_BYTES || !child.wait().await.ok()?.success() {
        return None;
    }
    tokio::task::spawn_blocking(move || prepare_image(bytes, kind))
        .await
        .ok()?
}

fn prepare_image(bytes: Vec<u8>, kind: ArtworkKind) -> Option<Handle> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(2000);
    limits.max_image_height = Some(2000);
    limits.max_alloc = Some(24 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let image = match kind {
        ArtworkKind::Thumbnail => {
            let side = image.width().min(image.height());
            let thumb_side = side.min(THUMBNAIL);
            image
                .crop_imm(
                    (image.width() - side) / 2,
                    (image.height() - side) / 2,
                    side,
                    side,
                )
                .thumbnail(thumb_side, thumb_side)
        }
        ArtworkKind::Cover if image.width().max(image.height()) > COVER_EDGE => {
            image.thumbnail(COVER_EDGE, COVER_EDGE)
        }
        ArtworkKind::Cover => image,
    }
    .into_rgba8();
    Some(Handle::from_rgba(
        image.width(),
        image.height(),
        image.into_raw(),
    ))
}

fn sample_accent(handle: &Handle) -> Option<Color> {
    let Handle::Rgba { pixels, .. } = handle else {
        return None;
    };
    let rgba = pixels.as_chunks::<4>().0;
    if rgba.is_empty() {
        return None;
    }
    let step = (rgba.len() / 256).max(1);
    let mut best_score = 0.0_f32;
    let mut best = None;
    let mut sum = [0.0_f32; 3];
    let mut count = 0.0_f32;

    for pixel in rgba.iter().step_by(step) {
        let alpha = f32::from(pixel[3]) / 255.;
        if alpha < 0.5 {
            continue;
        }
        let r = f32::from(pixel[0]) / 255.;
        let g = f32::from(pixel[1]) / 255.;
        let b = f32::from(pixel[2]) / 255.;
        sum[0] += r;
        sum[1] += g;
        sum[2] += b;
        count += 1.;

        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let chroma = max - min;
        let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if !(0.08..=0.88).contains(&lum) {
            continue;
        }
        let mid_weight = 1. - ((lum - 0.45).abs() * 1.4).min(0.8);
        let score = chroma * (0.45 + 0.55 * mid_weight);
        if score > best_score {
            best_score = score;
            best = Some((r, g, b));
        }
    }

    let (r, g, b) =
        best.or_else(|| (count > 0.).then_some((sum[0] / count, sum[1] / count, sum[2] / count)))?;
    // Keep atmospheric backdrop colors rich and balanced for dark surfaces.
    let lum = (0.2126 * r + 0.7152 * g + 0.0722 * b).max(0.01);
    let scale = (0.38 / lum).clamp(0.65, 1.85);
    Some(Color::from_rgb(
        (r * scale).clamp(0.08, 0.92),
        (g * scale).clamp(0.06, 0.85),
        (b * scale).clamp(0.08, 0.92),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporary_failure_can_be_retried_but_requests_are_deduplicated() {
        let url = "https://okcdn.ru/cover.jpg";
        let mut artwork = Artwork::default();
        let now = Instant::now();
        assert!(artwork.thumbnails.begin(url, now));
        artwork.complete(ArtworkKind::Thumbnail, url.into(), None);
        assert!(!artwork.thumbnails.begin(url, now));
        let after_cooldown = Instant::now() + FAILURE_RETRY;
        assert!(artwork.thumbnails.begin(url, after_cooldown));
        assert!(!artwork.thumbnails.begin(url, after_cooldown));
        assert!(artwork.thumbnails.order.is_empty());
    }

    #[test]
    fn wide_artist_artwork_keeps_its_edges_in_the_cover() {
        let mut image = image::RgbaImage::from_pixel(240, 60, image::Rgba([1, 2, 3, 255]));
        image::imageops::replace(
            &mut image,
            &image::RgbaImage::from_pixel(60, 60, image::Rgba([40, 50, 60, 255])),
            90,
            0,
        );
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let bytes = bytes.into_inner();
        let cover = prepare_image(bytes.clone(), ArtworkKind::Cover).unwrap();
        let Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = cover
        else {
            panic!("expected decoded cover");
        };
        assert_eq!((width, height), (240, 60));
        assert_eq!(pixels[..4], [1, 2, 3, 255]);
        assert_eq!(pixels[pixels.len() - 4..], [1, 2, 3, 255]);

        let handle = prepare_image(bytes, ArtworkKind::Thumbnail).unwrap();
        let Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = handle
        else {
            panic!("expected decoded artwork");
        };
        assert_eq!((width, height), (60, 60));
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [40, 50, 60, 255])
        );
    }

    #[test]
    fn completed_artwork_extracts_a_usable_accent_color() {
        let image = image::RgbaImage::from_pixel(32, 32, image::Rgba([210, 40, 75, 255]));
        let handle = Handle::from_rgba(image.width(), image.height(), image.into_raw());
        let mut artwork = Artwork::default();
        artwork.complete(
            ArtworkKind::Thumbnail,
            "https://okcdn.ru/accent.jpg".into(),
            Some(handle),
        );
        let accent = artwork.accent("https://okcdn.ru/accent.jpg").unwrap();
        assert!(accent.r > accent.g && accent.r > accent.b);
    }
}

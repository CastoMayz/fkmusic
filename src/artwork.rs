use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Cursor,
    process::Stdio,
    time::{Duration, Instant},
};

use iced::{Color, Task, widget::image::Handle};
use image::{ImageReader, Limits};
use tokio::{io::AsyncReadExt, process::Command};

use crate::model::checked_artwork;

const CONCURRENT: usize = 6;
const THUMBNAIL_CACHE_SIZE: usize = 256;
const COVER_CACHE_SIZE: usize = 6;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const THUMBNAIL: u32 = 160;
const COVER_EDGE: u32 = 960;
const FAILURE_RETRY: Duration = Duration::from_secs(12);

pub type Palette = [Color; 3];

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
        palette: Option<Palette>,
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

    fn palette(&self, url: &str) -> Option<Palette> {
        match self.images.get(url)? {
            ImageEntry::Ready { palette, .. } => *palette,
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

    pub fn palette(&self, url: &str) -> Option<Palette> {
        self.thumbnails
            .palette(url)
            .or_else(|| self.covers.palette(url))
    }

    pub fn cached_count(&self) -> usize {
        self.thumbnails
            .images
            .values()
            .filter(|entry| matches!(entry, ImageEntry::Ready { .. }))
            .count()
            + self
                .covers
                .images
                .values()
                .filter(|entry| matches!(entry, ImageEntry::Ready { .. }))
                .count()
    }

    pub fn clear(&mut self) {
        self.thumbnails.images.clear();
        self.thumbnails.order.clear();
        self.covers.images.clear();
        self.covers.order.clear();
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
                let palette = sample_palette(&handle);
                ImageEntry::Ready { handle, palette }
            },
        );
        cache.images.insert(url, entry);
    }

    pub fn load<'a>(
        &mut self,
        covers: impl IntoIterator<Item = (&'a str, &'a [String])>,
        thumbnails: impl IntoIterator<Item = (&'a str, &'a [String])>,
    ) -> Task<(ArtworkKind, String, Option<Handle>)> {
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
                move |(url, image)| (kind, url, image),
            ));
        }
        Task::batch(tasks)
    }
}

async fn download_artwork(url: &str, alternatives: &[String], kind: ArtworkKind) -> Option<Handle> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut best = None;
    let mut best_edge = 0;
    let limit = match kind {
        ArtworkKind::Thumbnail => 2,
        ArtworkKind::Cover => 3,
    };
    for address in std::iter::once(url).chain(alternatives.iter().take(limit).map(String::as_str)) {
        let Ok(image) = tokio::time::timeout_at(deadline, download(address, kind)).await else {
            break;
        };
        let Some(image @ Handle::Rgba { width, height, .. }) = image else {
            continue;
        };
        let edge = width.min(height);
        if matches!(kind, ArtworkKind::Thumbnail) || edge >= COVER_EDGE {
            return Some(image);
        }
        if edge > best_edge {
            best_edge = edge;
            best = Some(image);
        }
    }
    if best.is_some() {
        return best;
    }
    tokio::time::timeout_at(deadline, async {
        tokio::time::sleep(Duration::from_millis(350)).await;
        download(url, kind).await
    })
    .await
    .ok()
    .flatten()
}

async fn download(raw: &str, kind: ArtworkKind) -> Option<Handle> {
    let local: Option<&[u8]> = match raw {
        "demo:wonderland33" => Some(include_bytes!("../assets/demo/wonderland33.jpg")),
        "demo:memories" => Some(include_bytes!("../assets/demo/memories.jpg")),
        "demo:come-as-you-are" => Some(include_bytes!("../assets/demo/come-as-you-are.jpg")),
        _ => None,
    };
    if let Some(bytes) = local {
        return tokio::task::spawn_blocking(move || prepare_image(bytes.to_vec(), kind))
            .await
            .ok()?;
    }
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

fn sample_palette(handle: &Handle) -> Option<Palette> {
    let Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = handle
    else {
        return None;
    };
    let rgba = pixels.as_chunks::<4>().0;
    let (width, height) = (*width as usize, *height as usize);
    if width == 0 || height == 0 || width.checked_mul(height)? != rgba.len() {
        return None;
    }
    const GRID: usize = 16;
    let mut regions = [[0.; 4]; 3];
    for row in 0..GRID {
        let y = (2 * row + 1) * height / (2 * GRID);
        for column in 0..GRID {
            let x = (2 * column + 1) * width / (2 * GRID);
            let [r, g, b, alpha] = rgba[y * width + x].map(|value| f32::from(value) / 255.);
            let chroma = r.max(g).max(b) - r.min(g).min(b);
            let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            // Let colored areas contribute more than small white or black details.
            let weight = alpha * (0.25 + chroma) * (1. - (2. * luminance - 1.).abs() * 0.6);
            let region = if row >= GRID / 2 {
                2
            } else {
                usize::from(column >= GRID / 2)
            };
            for (sum, value) in regions[region].iter_mut().zip([r, g, b, 1.]) {
                *sum += weight * value;
            }
        }
    }

    let total = regions.iter().fold([0.; 4], |mut total, region| {
        for (sum, value) in total.iter_mut().zip(region) {
            *sum += value;
        }
        total
    });
    (total[3] > 0.).then(|| {
        regions.map(|region| {
            let [r, g, b, weight] = if region[3] > 0. { region } else { total };
            let luminance = (0.2126 * r + 0.7152 * g + 0.0722 * b) / weight;
            let scale = (0.42 / luminance.max(0.01)).clamp(0.55, 1.65) / weight;
            Color::from_rgb(
                (r * scale).min(1.),
                (g * scale).min(1.),
                (b * scale).min(1.),
            )
        })
    })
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
    fn completed_artwork_caches_colors_from_separate_cover_regions() {
        let image = image::RgbaImage::from_fn(32, 32, |x, y| {
            let rgb = if y >= 16 {
                [35, 70, 220, 255]
            } else if x < 16 {
                [210, 40, 75, 255]
            } else {
                [25, 190, 65, 255]
            };
            image::Rgba(rgb)
        });
        let handle = Handle::from_rgba(image.width(), image.height(), image.into_raw());
        let mut artwork = Artwork::default();
        artwork.complete(
            ArtworkKind::Thumbnail,
            "https://okcdn.ru/accent.jpg".into(),
            Some(handle),
        );
        let [red, green, blue] = artwork.palette("https://okcdn.ru/accent.jpg").unwrap();
        assert!(red.r > red.g && red.r > red.b);
        assert!(green.g > green.r && green.g > green.b);
        assert!(blue.b > blue.r && blue.b > blue.g);
    }
}

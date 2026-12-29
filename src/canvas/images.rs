//! Images on the canvas, such as photos, screenshots and logos. One is placed, selected, copied,
//! lined up and undone like a chart. What was in its file stays in a folder beside the library.

mod add;
mod arrive;
mod files;
mod panel;
mod store;
mod view;

pub(super) use arrive::Arrival;
#[cfg(test)]
pub(super) use arrive::FEW;
pub(super) use files::{Digest, Files, Unwritten, reason};
pub(super) use panel::{arrange, beside_description, controls, field_keys, step};
#[cfg(test)]
pub(super) use store::Gate;
pub(super) use store::Store;
pub(super) use view::view;

use super::Project;
use super::charts::{Chart, ChartKind, MAX_SIZE};
use crate::engine::{Pos, Rect};
use rune::Icon;
use serde::{Deserialize, Serialize};

/// The files that can become images, by how their names end.
pub(super) const KINDS: [&str; 9] = [
    "png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "tif", "tiff",
];

fn known(ending: &str) -> bool {
    KINDS.iter().any(|kind| ending.eq_ignore_ascii_case(kind))
}

pub(super) const MAX_BYTES: usize = 50 * 1024 * 1024;
const MAX_PIXELS: u64 = 100_000_000;
/// The least width and height in points, and what dragging a handle stops at.
pub(super) const LEAST: f32 = 1.0;
pub(super) const LEAST_DRAGGED: f32 = 8.0;

pub(super) static ICON: Icon = Icon::svg(
    "image",
    r#"<svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="14" height="12" rx="2.25"/><circle cx="6.1" cy="6.9" r="1.35"/><path d="M2.4 13.2l3.9-3.4 2.4 2 3.4-3.6 3.6 3.5"/></svg>"#,
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Image {
    pub(super) hash: Digest,
    /// Its width and height in pixels, the way up that it is seen.
    pub(super) size: [u32; 2],
    /// Of the file it came from. Empty for one from the clipboard.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(super) name: String,
    /// What VoiceOver reads.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(super) description: String,
    /// In percent.
    pub(super) opacity: u8,
    /// Its width and height change together.
    pub(super) constrained: bool,
}

impl Default for Image {
    fn default() -> Self {
        Self {
            hash: Digest::default(),
            size: [0; 2],
            name: String::new(),
            description: String::new(),
            opacity: 100,
            constrained: true,
        }
    }
}

impl Image {
    /// What the file was called, without what tells its kind.
    pub(super) fn stem(&self) -> Option<&str> {
        let stem = match self.name.rsplit_once('.') {
            Some((stem, end)) if known(end) => stem,
            _ => &self.name,
        };
        Some(stem.trim()).filter(|stem| !stem.is_empty())
    }

    pub(super) fn pixels(&self) -> String {
        let [w, h] = self.size;
        format!("{w} × {h} pixels")
    }

    /// The file it came from and its pixels, for someone who looks at it.
    pub(super) fn about(&self) -> String {
        match &*self.name {
            "" => self.pixels(),
            name => format!("{name}  ·  {}", self.pixels()),
        }
    }

    /// One that this build can draw, whatever was in the library.
    pub(super) fn sound(mut self) -> Self {
        self.opacity = self.opacity.min(100);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Format {
    Png,
    Jpeg,
    Gif,
    Webp,
    Heic,
    Tiff,
}

impl Format {
    /// What the first bytes say it is. Names of files can be wrong.
    pub(super) fn of(bytes: &[u8]) -> Option<Self> {
        let at = |i: usize, sign: &[u8]| bytes.get(i..i + sign.len()) == Some(sign);
        let heic: [&[u8]; 8] = [
            b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"mif1", b"msf1",
        ];
        Some(if at(0, b"\x89PNG\r\n\x1a\n") {
            Self::Png
        } else if at(0, b"\xff\xd8\xff") {
            Self::Jpeg
        } else if at(0, b"GIF8") {
            Self::Gif
        } else if at(0, b"RIFF") && at(8, b"WEBP") {
            Self::Webp
        } else if at(0, b"II*\0") || at(0, b"MM\0*") {
            Self::Tiff
        } else if at(4, b"ftyp") && heic.iter().any(|brand| at(8, brand)) {
            Self::Heic
        } else {
            return None;
        })
    }

    /// Whether Rune reads it. The Mac reads the others.
    fn native(self) -> bool {
        !matches!(self, Self::Heic | Self::Tiff)
    }

    pub(super) fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Heic => "image/heic",
            Self::Tiff => "image/tiff",
        }
    }
}

const TOO_LARGE: &str = "It is larger than 50 MB.";
const TOO_MANY: &str = "It has more than 100 megapixels.";
const TOO_LONG: &str = "It is more than 65,535 pixels wide or high.";
const UNKNOWN: &str = "It isn’t a PNG, JPEG, GIF, WebP, HEIC or TIFF image.";
const DAMAGED: &str = "It is damaged.";

/// How wide and high an image file is in pixels, or why it can't be one here.
pub(super) fn measure(bytes: &[u8]) -> Result<[u32; 2], &'static str> {
    if bytes.len() > MAX_BYTES {
        return Err(TOO_LARGE);
    }
    let format = Format::of(bytes).ok_or(UNKNOWN)?;
    let limits = rune::ImageLimits::new()
        .with_max_source_pixels(u64::MAX)
        .with_max_source_side(u32::MAX);
    let probed = rune::probe_raster(bytes, limits).ok();
    let probed = probed.filter(|_| format.native());
    let probed = probed.map(|info| info.upright_size.unwrap_or(info.encoded_size));
    #[cfg(target_os = "macos")]
    let probed = probed.or_else(|| {
        let size = tables_macos_auth::image::size(bytes)?;
        Some(size.map(|side| side as u32))
    });
    let [w, h] = probed.filter(|size| !size.contains(&0)).ok_or(DAMAGED)?;
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(TOO_MANY);
    }
    if w.max(h) > u16::MAX.into() {
        return Err(TOO_LONG);
    }
    Ok([w, h])
}

/// How large an image is drawn when each of its pixels is a point, or as near as that gets.
pub(super) fn original(size: [u32; 2]) -> [f32; 2] {
    let size = size.map(|side| (side as f32).max(LEAST));
    scaled(size, fitting(size, MAX_SIZE).min(1.0))
}

/// How much larger something of this size can be in this room.
fn fitting(size: [f32; 2], room: [f32; 2]) -> f32 {
    (room[0] / size[0]).min(room[1] / size[1])
}

/// How large an image is in this room. A new one is never enlarged, but a replacement can be.
fn fitted(size: [u32; 2], room: [f32; 2], goal: arrive::Goal) -> [f32; 2] {
    if matches!(goal, arrive::Goal::Replace(_)) {
        let size = size.map(|side| side as f32);
        return scaled(size, fitting(size, room));
    }
    let size = original(size);
    scaled(size, fitting(size, room).min(1.0))
}

/// Rounding never makes a side longer or shorter than it can be.
fn scaled(size: [f32; 2], scale: f32) -> [f32; 2] {
    size.map(|side| (side * scale).clamp(LEAST, MAX_SIZE[0]))
}

/// Where an image is and how large it gets when these of its edges are pulled this far and it
/// keeps its proportions. The corner or the side across from there stays where it is.
pub(super) fn pulled([x, y, w, h]: [f32; 4], edges: [i8; 2], by: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let pull = [0, 1].map(|axis| f32::from(edges[axis]) * by[axis]);
    let mut scale = match edges {
        [0, _] => (h + pull[1]) / h,
        [_, 0] => (w + pull[0]) / w,
        // A corner follows the pointer along the diagonal.
        _ => 1.0 + (pull[0] * w + pull[1] * h) / (w * w + h * h),
    };
    let (at, size) = ([x, y], [w, h]);
    for axis in 0..2 {
        // To the left and up there is only room as far as the edge of the canvas.
        let room = match edges[axis] < 0 {
            true => MAX_SIZE[axis].min(size[axis] + at[axis]),
            false => MAX_SIZE[axis],
        };
        scale = scale.min(room / size[axis]);
    }
    let least = w.min(h);
    let new = scaled(size, scale.max(least.min(LEAST_DRAGGED) / least));
    let at = [0, 1].map(|axis| {
        let left = size[axis] - new[axis];
        let share = [1.0, 0.5, 0.0][(edges[axis] + 1) as usize];
        (at[axis] + left * share).max(0.0)
    });
    (at, new)
}

impl Chart {
    pub(super) fn image(image: Image, size: [f32; 2], position: [f32; 2]) -> Self {
        let mut chart = Self::new(0, Rect::cell(Pos::new(0, 0)), position);
        chart.unlink();
        chart.kind = ChartKind::Image;
        chart.size = size;
        chart.image = Some(image);
        chart
    }

    /// What VoiceOver calls an image: its description, or else the name it is listed by.
    pub(super) fn spoken_image(&self) -> Option<&str> {
        let image = self.image.as_ref()?;
        let described = Some(image.description.trim()).filter(|words| !words.is_empty());
        described
            .or(self.title.as_deref())
            .or(image.stem())
            .or(Some("Image"))
    }
}

impl Project {
    /// The selected image.
    pub(super) fn image(&self) -> Option<usize> {
        self.chart.filter(|&i| self.charts[i].image.is_some())
    }

    pub(super) fn images(&self) -> impl Iterator<Item = &Image> {
        self.charts.iter().filter_map(|c| c.image.as_ref())
    }
}

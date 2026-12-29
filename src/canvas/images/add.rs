//! Brings images onto the canvas: from the Insert menu, the clipboard or the Finder.

use super::{
    Format, Image, KINDS, MAX_BYTES, TOO_LARGE, fitting, known, measure, original, scaled,
};
use crate::canvas::charts::Chart;
use crate::canvas::layers::Layer;
use crate::canvas::{Canvas, count};
use rune::clipboard::{ClipboardContent, ClipboardOffer};
use rune::{FileDialogOptions, Tx};
use std::fs;
use std::path::{Path, PathBuf};

/// How wide a new one is at most, in points.
const WIDTH: f32 = 480.0;
/// How much of what the window shows it takes at most.
const COVER: f32 = 0.8;
/// How far one is from another in the same place.
const STEP: f32 = 24.0;
const MOST: usize = 100;
/// The clipboard takes no more for other apps.
const MOST_COPIED: usize = 32 * 1024 * 1024;
const UNREADABLE: &str = "Check that it is still there and that you may open it.";

type Bytes = Result<Vec<u8>, &'static str>;

fn is_image(path: &Path) -> bool {
    let ending = path.extension().map(|ending| ending.to_string_lossy());
    ending.is_some_and(|ending| known(&ending))
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn read(path: &Path) -> Bytes {
    let file = fs::metadata(path).map_err(|_| UNREADABLE)?;
    if !file.is_file() {
        return Err(UNREADABLE);
    }
    if file.len() > MAX_BYTES as u64 {
        return Err(TOO_LARGE);
    }
    fs::read(path).map_err(|_| UNREADABLE)
}

fn dialog(title: &str) -> FileDialogOptions {
    FileDialogOptions {
        title: title.into(),
        filters: vec![("Images".into(), KINDS.map(Into::into).to_vec())],
        ..Default::default()
    }
}

/// What someone copied that is a picture and nothing else. A cell from another spreadsheet comes
/// with a picture of it, and a link with the address, but those are text.
fn pictures(content: &ClipboardContent) -> Option<Vec<(String, Bytes)>> {
    let files = content.files();
    if !files.is_empty() {
        let all = files.len() <= MOST && files.iter().all(|path| is_image(path));
        return all.then(|| files.iter().map(|path| (name(path), read(path))).collect());
    }
    let text = content
        .text()
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{fffc}');
    let image = content.image()?;
    let alone = text.is_empty() || content.url().is_some_and(|url| url.trim() == text);
    alone.then(|| vec![(String::new(), Ok(image.png().to_vec()))])
}

impl Canvas {
    /// Asks for files and puts their images in the middle of what the window shows.
    pub(in crate::canvas) fn choose_images(&mut self, tx: &mut Tx) {
        tx.open_files(
            dialog("Insert Image"),
            |s: &mut Self, picked, tx| match picked {
                Ok(Some(paths)) => s.add_image_files(&paths, None, tx),
                Ok(None) => {}
                Err(_) => s.refuse("Couldn’t open the file picker.", tx),
            },
        );
    }

    /// Images from the Finder stay images, and everything else becomes tables as before.
    pub(in crate::canvas) fn drop_files(
        &mut self,
        paths: &[PathBuf],
        at: Option<[f32; 2]>,
        tx: &mut Tx,
    ) {
        let (images, others): (Vec<_>, Vec<_>) =
            paths.iter().cloned().partition(|path| is_image(path));
        if !images.is_empty() {
            self.add_image_files(&images, at, tx);
        }
        if !others.is_empty() {
            self.receive_files(&others, at, tx);
            if !images.is_empty() {
                self.history.name = Some("Add Files".into());
            }
        }
    }

    /// Adds the image of each file, around this point of the window or in the middle of it.
    pub(in crate::canvas) fn add_image_files(
        &mut self,
        paths: &[PathBuf],
        at: Option<[f32; 2]>,
        tx: &mut Tx,
    ) {
        if paths.len() > MOST {
            return self.say(format!("Add up to {MOST} images at once."), tx);
        }
        let files = paths.iter().map(|path| (name(path), read(path)));
        let added = self.add_images(files.collect(), at, tx);
        if added > 0 {
            self.history.name = Some(match added {
                1 => "Add Image".into(),
                n => format!("Add {}", count(n, "Image")),
            });
        }
    }

    /// Pastes images from another app. Returns false when the clipboard has none, or text.
    pub(in crate::canvas) fn paste_images(
        &mut self,
        content: &ClipboardContent,
        tx: &mut Tx,
    ) -> bool {
        if !self.clipboard_active(tx) {
            return false;
        }
        let Some(files) = pictures(content) else {
            return false;
        };
        if self.add_images(files, None, tx) > 0 {
            self.history.name = Some("Paste".into());
        }
        true
    }

    /// The file of an image as other apps know it, if it isn't too large for the clipboard.
    pub(in crate::canvas) fn image_offer(&self, chart: &Chart) -> Option<ClipboardOffer> {
        let bytes = self.images.files.read(chart.image.as_ref()?.hash)?;
        let format = Format::of(&bytes).filter(|_| bytes.len() <= MOST_COPIED)?;
        Some(ClipboardOffer::new().mime(format.mime(), bytes.to_vec()))
    }

    fn add_images(
        &mut self,
        files: Vec<(String, Bytes)>,
        at: Option<[f32; 2]>,
        tx: &mut Tx,
    ) -> usize {
        self.end_rename(true);
        self.finish(true, tx);
        self.chart_data = None;
        self.notice = None;
        let mut found = Vec::new();
        let mut failed = Vec::new();
        for (name, bytes) in files {
            match bytes.and_then(|bytes| self.keep_image(bytes, &name)) {
                Ok(image) => found.push(image),
                Err(why) => failed.push((name, why)),
            }
        }
        // They are read side by side by now.
        found.retain(|image| {
            let sound = self.image_sound(image);
            if !sound {
                failed.push((image.name.clone(), super::DAMAGED));
            }
            sound
        });
        let layers = self.place_images(&found, at);
        if !layers.is_empty() {
            self.project_mut().select_objects(layers);
            tx.blur();
        }
        self.tell_failed(&failed, tx);
        self.changed();
        tx.instant();
        found.len()
    }

    fn tell_failed(&mut self, failed: &[(String, &str)], tx: &mut Tx) {
        let Some((name, why)) = failed.first() else {
            return;
        };
        let name = if name.is_empty() { "the image" } else { name };
        let more = match failed.len() {
            1 => String::new(),
            2 => " Another image couldn’t be added either.".into(),
            n => format!(" {} other images couldn’t be added either.", n - 1),
        };
        self.say(format!("Couldn’t add {name}. {why}{more}"), tx);
    }

    /// Keeps what is in the file and starts to read it.
    fn keep_image(&self, bytes: Vec<u8>, name: &str) -> Result<Image, &'static str> {
        let size = measure(&bytes)?;
        let image = Image {
            hash: self.images.keep(bytes.into()),
            size,
            name: name.into(),
            ..Default::default()
        };
        self.images.show(&image, self.image_need(&image));
        Ok(image)
    }

    fn image_sound(&self, image: &Image) -> bool {
        self.images.sound(image, self.image_need(image))
    }

    fn image_need(&self, image: &Image) -> f32 {
        let [w, h] = self.fitted(image.size);
        self.images.pixels(w.max(h) * self.project().zoom)
    }

    /// As large as it is, but within what the window shows and never wider than usual.
    fn fitted(&self, size: [u32; 2]) -> [f32; 2] {
        let [w, h] = self.world_viewport().map(|room| (room * COVER).max(STEP));
        let size = original(size);
        scaled(size, fitting(size, [w.min(WIDTH), h]).min(1.0))
    }

    fn place_images(&mut self, images: &[Image], at: Option<[f32; 2]>) -> Vec<Layer> {
        let [w, h] = self.viewport;
        let at = at.unwrap_or([w / 2.0, h / 2.0]);
        let p = self.project();
        let ([x, y], [px, py]) = (p.logical(at), p.pan.get());
        let mut middle = [x - px, y - py];
        let mut layers = Vec::new();
        for image in images {
            let size = self.fitted(image.size);
            let corner =
                |[x, y]: [f32; 2]| [x - size[0] / 2.0, y - size[1] / 2.0].map(|v| v.max(0.0));
            let p = self.project_mut();
            let taken = |at: [f32; 2]| {
                let mut places = p.charts.iter().map(|c| c.position.get());
                places.any(|[x, y]| (x - at[0]).abs() < 1.0 && (y - at[1]).abs() < 1.0)
            };
            while taken(corner(middle)) {
                middle = middle.map(|v| v + STEP);
            }
            let chart = Chart::image(image.clone(), size, corner(middle));
            layers.push(Layer::Chart(chart.id));
            p.push_chart(chart);
            middle = middle.map(|v| v + STEP);
        }
        layers
    }

    /// Asks for the file of another image to show in the place of this one.
    pub(in crate::canvas) fn replace_image(&mut self, tx: &mut Tx) {
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        self.finish(true, tx);
        let Some(i) = self.project().image() else {
            return;
        };
        let (project, chart) = (self.project().id, self.project().charts[i].id);
        tx.open_file(
            dialog("Replace Image"),
            move |s: &mut Self, picked, tx| match picked {
                Ok(Some(path)) => s.replace_image_with(project, chart, &path, tx),
                Ok(None) => {}
                Err(_) => s.refuse("Couldn’t open the file picker.", tx),
            },
        );
    }

    /// The new image keeps the place, title and look of the old one, and fits in its box.
    fn replace_image_with(
        &mut self,
        project: uuid::Uuid,
        chart: uuid::Uuid,
        path: &Path,
        tx: &mut Tx,
    ) {
        let name = name(path);
        let new = read(path).and_then(|bytes| self.keep_image(bytes, &name));
        let new = new.and_then(|image| match self.image_sound(&image) {
            true => Ok(image),
            false => Err(super::DAMAGED),
        });
        let new = match new {
            Ok(new) => new,
            Err(why) => return self.tell_failed(&[(name, why)], tx),
        };
        let p = self.projects.iter_mut().find(|p| p.id == project);
        let chart = p.and_then(|p| p.charts.iter_mut().find(|c| c.id == chart && !c.locked));
        let Some((chart, old)) = chart.and_then(|c| c.image.take().map(|old| (c, old))) else {
            return self.refuse("This image changed. Choose Replace again.", tx);
        };
        // As large as it gets in the box of the old one, even if that enlarges it.
        let size = new.size.map(|side| side as f32);
        let size = scaled(size, fitting(size, chart.size));
        let [x, y] = chart.position.get();
        let by = [0, 1].map(|axis| (chart.size[axis] - size[axis]) / 2.0);
        chart.position.set([x + by[0], y + by[1]]);
        chart.size = size;
        chart.image = Some(Image {
            hash: new.hash,
            size: new.size,
            name: new.name,
            ..old
        });
        self.history.name = Some("Replace Image".into());
        self.changed();
        tx.instant();
    }
}

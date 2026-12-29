//! Brings images onto the canvas: from the Insert menu, the clipboard or the Finder.

use super::arrive::{Goal, Plan, Source};
use super::{Format, Image, KINDS, fitted, known};
use crate::canvas::charts::Chart;
use crate::canvas::layers::Layer;
use crate::canvas::{Canvas, Project};
use rune::clipboard::{ClipboardContent, ClipboardOffer};
use rune::{FileDialogOptions, Tx};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// How wide a new one is at most, in points.
const WIDTH: f32 = 480.0;
/// How much of what the window shows it takes at most.
const COVER: f32 = 0.8;
/// How far one is from another in the same place.
const STEP: f32 = 24.0;
const MOST: usize = 100;
/// The clipboard takes no more for other apps.
const MOST_COPIED: usize = 32 * 1024 * 1024;

fn is_image(path: &Path) -> bool {
    let ending = path.extension().map(|ending| ending.to_string_lossy());
    ending.is_some_and(|ending| known(&ending))
}

fn file(path: &Path) -> (String, Source) {
    let name = path.file_name().unwrap_or_default();
    (
        name.to_string_lossy().into_owned(),
        Source::File(path.into()),
    )
}

fn dialog(title: &str) -> FileDialogOptions {
    FileDialogOptions {
        title: title.into(),
        filters: vec![("Images".into(), KINDS.map(Into::into).to_vec())],
        ..Default::default()
    }
}

/// What someone copied that is a picture and nothing else. Cells from another spreadsheet come with
/// a picture of them, but they are cells, even if they are blank.
fn pictures(content: &ClipboardContent) -> Option<Vec<(String, Source)>> {
    let files = content.files();
    if !files.is_empty() {
        let all = files.len() <= MOST && files.iter().all(|path| is_image(path));
        return all.then(|| files.iter().map(|path| file(path)).collect());
    }
    let table = |html: &str| html.to_ascii_lowercase().contains("<table");
    if content.text().contains(['\t', '\n', '\r']) || content.html().is_some_and(table) {
        return None;
    }
    let text = content
        .text()
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{fffc}');
    let image = content.image()?;
    let alone = text.is_empty() || content.url().is_some_and(|url| url.trim() == text);
    alone.then(|| vec![(String::new(), Source::Copied(image.png().into()))])
}

impl Canvas {
    /// Asks for files and puts their images in the middle of what the window shows.
    pub(in crate::canvas) fn choose_images(&mut self, tx: &mut Tx) {
        tx.open_files(
            dialog("Insert Image"),
            |s: &mut Self, picked, tx| match picked {
                Ok(Some(paths)) => s.add_image_files(&paths, s.around(None), false, tx),
                Ok(None) => {}
                Err(_) => s.refuse("Couldn’t open the file picker.", tx),
            },
        );
    }

    /// Images from the Finder stay images, and everything else becomes tables as before. All of it
    /// is one step.
    pub(in crate::canvas) fn drop_files(
        &mut self,
        paths: &[PathBuf],
        at: Option<[f32; 2]>,
        tx: &mut Tx,
    ) {
        let (images, others): (Vec<_>, Vec<_>) =
            paths.iter().cloned().partition(|path| is_image(path));
        if images.is_empty() {
            return self.receive_files(&others, at, tx);
        }
        let plan = self.around(at);
        let (mut beside, mut refused) = (false, None);
        if !others.is_empty() {
            self.end_rename(true);
            self.finish(true, tx);
            self.record();
            let before = self.history.last();
            self.receive_files(&others, at, tx);
            refused = self.notice;
            self.history.name = Some("Add Files".into());
            self.record();
            beside = self.history.last() != before;
        }
        self.add_image_files(&images, plan, beside, tx);
        self.notice = self.notice.or(refused);
    }

    fn add_image_files(&mut self, paths: &[PathBuf], plan: Plan, beside: bool, tx: &mut Tx) {
        if paths.len() > MOST {
            return self.say(format!("Add up to {MOST} images at once."), tx);
        }
        let files = paths.iter().map(|path| file(path));
        self.begin_images(files.collect(), plan, beside, tx);
    }

    /// New images around this point of the window, or in the middle of it.
    fn around(&self, at: Option<[f32; 2]>) -> Plan {
        let [w, h] = self.viewport;
        let p = self.project();
        let ([x, y], [px, py]) = (p.logical(at.unwrap_or([w / 2.0, h / 2.0])), p.pan.get());
        let [w, h] = self.world_viewport().map(|room| (room * COVER).max(STEP));
        Plan {
            project: p.id,
            room: [w.min(WIDTH), h],
            goal: Goal::Add([x - px, y - py]),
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
        let mut plan = self.around(None);
        if let Goal::Add(middle) = plan.goal {
            plan.goal = Goal::Paste(middle);
        }
        self.begin_images(files, plan, false, tx);
        true
    }

    /// The file of an image as other apps know it, if it isn't too large for the clipboard.
    pub(in crate::canvas) fn image_offer(&self, chart: &Chart) -> Option<ClipboardOffer> {
        let bytes = self.images.files.read(chart.image.as_ref()?.hash)?;
        let format = Format::of(&bytes).filter(|_| bytes.len() <= MOST_COPIED)?;
        Some(ClipboardOffer::new().mime(format.mime(), bytes.to_vec()))
    }

    pub(super) fn tell_failed(&mut self, failed: &[(String, Cow<'static, str>)], tx: &mut Tx) {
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

    /// Asks for the file of another image to show in the place of this one.
    pub(in crate::canvas) fn replace_image(&mut self, tx: &mut Tx) {
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        self.finish(true, tx);
        let Some(i) = self.project().image() else {
            return;
        };
        let chart = &self.project().charts[i];
        let plan = Plan {
            project: self.project().id,
            room: chart.size,
            goal: Goal::Replace(chart.id),
        };
        tx.open_file(
            dialog("Replace Image"),
            move |s: &mut Self, picked, tx| match picked {
                Ok(Some(path)) => s.begin_images(vec![file(&path)], plan, false, tx),
                Ok(None) => {}
                Err(_) => s.refuse("Couldn’t open the file picker.", tx),
            },
        );
    }
}

impl Project {
    /// Puts new images one after another around this point, where none hides another.
    pub(super) fn place_images(
        &mut self,
        images: Vec<Image>,
        plan: Plan,
        mut middle: [f32; 2],
    ) -> Vec<Layer> {
        let mut layers = Vec::new();
        for image in images {
            let size = fitted(image.size, plan.room, plan.goal);
            let corner =
                |[x, y]: [f32; 2]| [x - size[0] / 2.0, y - size[1] / 2.0].map(|v| v.max(0.0));
            let taken = |at: [f32; 2]| {
                let mut places = self.charts.iter().map(|c| c.position.get());
                places.any(|[x, y]| (x - at[0]).abs() < 1.0 && (y - at[1]).abs() < 1.0)
            };
            while taken(corner(middle)) {
                middle = middle.map(|v| v + STEP);
            }
            let chart = Chart::image(image, size, corner(middle));
            layers.push(Layer::Chart(chart.id));
            self.push_chart(chart);
            middle = middle.map(|v| v + STEP);
        }
        layers
    }

    /// The new image keeps the place, title and look of the old one, and fits in its box. Returns
    /// false if the old one is gone or locked by now.
    pub(super) fn swap_image(&mut self, chart: Uuid, new: Image, goal: Goal) -> bool {
        let mut charts = self.charts.iter_mut();
        let Some(chart) = charts.find(|c| c.id == chart && !c.locked) else {
            return false;
        };
        let Some(old) = chart.image.take() else {
            return false;
        };
        let size = fitted(new.size, chart.size, goal);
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
        true
    }
}

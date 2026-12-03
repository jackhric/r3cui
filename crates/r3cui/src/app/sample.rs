//! What the first-run tour shows of a remote that has nothing on it yet: a small library and a film playing, baked into
//! the binary (`ui/assets/onboarding/`), put on the tour's `Sample` global when the tour opens. The app's own library
//! and playback are never touched; the screens draw them through the app's own components.

use crate::art::vibrant;
use crate::view::format::{codec_badge, codec_logo, playback_times};
use crate::view::library::item;
use crate::marks::{self, Mark};
use crate::{AppWindow, Choice, Sample};
use kodi::methods::library::FileItem;
use slint::{ComponentHandle, ModelRc, VecModel};

const LIBRARY: &str = include_str!("../../ui/assets/onboarding/library.json");

macro_rules! posters {
    ($($file:literal),+) => { &[$(($file, include_bytes!(concat!("../../ui/assets/onboarding/", $file)))),+] };
}
const POSTERS: &[(&str, &[u8])] = posters!("m00.jpg", "m01.jpg", "m02.jpg", "m03.jpg", "m04.jpg", "m05.jpg", "m06.jpg", "m07.jpg", "m08.jpg", "m09.jpg", "m10.jpg", "m11.jpg");

/// The title the wall rests on.
const FOCUSED: &str = "Kill Bill: Vol. 2";

const MATRIX_POSTER: &[u8] = include_bytes!("../../ui/assets/onboarding/matrix-poster.jpg");
const MATRIX_BACKDROP: &[u8] = include_bytes!("../../ui/assets/onboarding/matrix-backdrop.jpg");
const MATRIX_TITLE: &str = "The Matrix";
const MATRIX_YEAR: &str = "1999";
const MATRIX_FORMAT: &str = "TrueHD 7.1";
const MATRIX_POSITION: f64 = 54.0 * 60.0 + 34.0;
const MATRIX_DURATION: f64 = 2.0 * 3600.0 + 16.0 * 60.0 + 20.0;
const VOLUME: i32 = 53;
/// The inputs the tour's small screen lists on a remote that has none yet.
const INPUTS: [(&str, &Mark); 4] = [("KODI", &marks::KODI), ("PLAYSTATION 5", &marks::PLAYSTATION), ("APPLE TV", &marks::TV), ("XBOX", &marks::XBOX)];

#[derive(serde::Deserialize)]
struct Shelf {
    movies: Vec<Film>,
}

/// A film as the sample file keeps it: what the library view needs, and the poster's file name.
#[derive(serde::Deserialize)]
struct Film {
    file: String,
    #[serde(flatten)]
    kodi: FileItem,
}

fn films() -> Vec<Film> {
    serde_json::from_str::<Shelf>(LIBRARY).expect("the sample library parses").movies
}

fn decode(bytes: &[u8]) -> image::DynamicImage {
    image::load_from_memory(bytes).expect("the sample image decodes")
}

fn rgb(img: &image::DynamicImage) -> slint::Image {
    let img = img.to_rgb8();
    slint::Image::from_rgb8(slint::SharedPixelBuffer::clone_from_slice(img.as_raw(), img.width(), img.height()))
}

pub(crate) fn load(app: &AppWindow) {
    let films = films();
    let items: Vec<_> = films
        .iter()
        .map(|f| {
            let bytes = POSTERS.iter().find(|(name, _)| *name == f.file).map_or(&[][..], |(_, b)| b);
            item(&kodi::driver::library_item(&f.kodi, false, String::new()), rgb(&decode(bytes)))
        })
        .collect();
    let sample = app.global::<Sample>();
    sample.set_focus(films.iter().position(|f| f.kodi.title == FOCUSED).unwrap_or(0) as i32);
    sample.set_items(ModelRc::new(VecModel::from(items)));

    let poster = decode(MATRIX_POSTER);
    sample.set_poster(rgb(&poster));
    sample.set_backdrop(slint::Image::from_rgba8(crate::art::backdrop_pixels(&decode(MATRIX_BACKDROP))));
    if let Some((r, g, b)) = vibrant::accent(&poster) {
        sample.set_accent(slint::Color::from_rgb_u8(r, g, b));
    }
    sample.set_title(MATRIX_TITLE.into());
    sample.set_sub(MATRIX_YEAR.into());
    sample.set_progress((MATRIX_POSITION / MATRIX_DURATION) as f32);
    let times = playback_times(MATRIX_POSITION, MATRIX_DURATION, crate::clock::now(), crate::clock::state().h24);
    sample.set_elapsed(times.elapsed.into());
    sample.set_time_left(times.left.into());
    sample.set_ends_at(times.ends_at.into());
    let (logo, label) = codec_badge(MATRIX_FORMAT);
    sample.set_format(codec_logo(app, logo));
    sample.set_format_label(label.into());
    sample.set_volume(VOLUME);
    let inputs: Vec<Choice> = INPUTS.iter().map(|(name, mark)| Choice { label: (*name).into(), icon: mark.path.into(), ..Default::default() }).collect();
    sample.set_inputs(ModelRc::new(VecModel::from(inputs)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_library_is_a_wall_around_its_focus() {
        let films = films();
        assert_eq!(films.len(), POSTERS.len());
        let at = films.iter().position(|f| f.kodi.title == FOCUSED).expect("the focused title is in the sample");
        assert!(at >= 3 && at + 4 < films.len(), "rows above and below the focused one");
        for f in &films {
            assert!(POSTERS.iter().any(|(name, _)| *name == f.file), "{} has no poster", f.kodi.title);
            decode(POSTERS.iter().find(|(name, _)| *name == f.file).unwrap().1);
            assert!(!f.kodi.plot.is_empty() && f.kodi.runtime > 0 && f.kodi.rating > 0.0, "{} is missing a detail", f.kodi.title);
        }
    }

    #[test]
    fn the_sample_has_no_address_in_it() {
        assert!(!LIBRARY.contains("http") && !LIBRARY.contains("://") && !LIBRARY.contains("fanart"));
    }

    #[test]
    fn the_focused_film_reads_as_on_the_site() {
        let kill_bill = films().into_iter().find(|f| f.kodi.title == FOCUSED).unwrap();
        let entry = kodi::driver::library_item(&kill_bill.kodi, false, String::new());
        assert_eq!((entry.meta.as_str(), entry.rating.as_str(), entry.tail.as_str()), ("2004 · 2h 16m", "7.9", "R"));
    }

    #[test]
    fn the_film_playing_is_dolby_truehd() {
        assert_eq!(codec_badge(MATRIX_FORMAT), ("dolby", "TrueHD 7.1".to_string()));
        decode(MATRIX_POSTER);
        decode(MATRIX_BACKDROP);
    }
}

//! Artwork: fetching it, and turning it into the poster, backdrop and grain the screen shows.

pub(crate) mod vibrant;

use std::time::Duration;

const FETCH_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_IMAGE_BYTES: u64 = 24 << 20;
const POSTER_SIZE: (u32, u32) = (384, 576);
const WALL_POSTER_SIZE: (u32, u32) = (136, 204);
const BACKDROP_SIZE: (u32, u32) = (120, 200);

/// An address without the login it may carry (`http://name:password@host/...`), and that login as the header that
/// sends it. The login never goes out in the address, and never into a log.
fn login(url: &str) -> (String, Option<String>) {
    use base64::Engine;
    let Some((scheme, rest)) = url.split_once("://") else { return (url.to_string(), None) };
    let host_ends = rest.find('/').unwrap_or(rest.len());
    let Some(at) = rest[..host_ends].rfind('@') else { return (url.to_string(), None) };
    let plain = |part: &str| String::from_utf8_lossy(&unescape(part)).into_owned();
    let (name, password) = rest[..at].split_once(':').unwrap_or((&rest[..at], ""));
    let basic = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", plain(name), plain(password)));
    (format!("{scheme}://{}", &rest[at + 1..]), Some(format!("Basic {basic}")))
}

/// `%xx` escapes undone.
fn unescape(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    out
}

/// How an image handed over whole is addressed, in place of somewhere to fetch it: `data:<type>;base64,<bytes>`.
const DATA_SCHEME: &str = "data:";
const DATA_ENCODING: &str = ";base64,";

/// The address as a log may show it: without its login, and without the image if it is one.
pub(crate) fn shown(url: &str) -> String {
    if url.starts_with(DATA_SCHEME) {
        return format!("{DATA_SCHEME}({} characters)", url.len());
    }
    login(url).0
}

fn embedded(url: &str) -> Option<anyhow::Result<Vec<u8>>> {
    use base64::Engine;
    let (_, encoded) = url.strip_prefix(DATA_SCHEME)?.split_once(DATA_ENCODING)?;
    Some(base64::engine::general_purpose::STANDARD.decode(encoded).map_err(Into::into))
}

/// Plain HTTP (Kodi serves its artwork from its own web server on the LAN), or the image itself in a `data:`
/// address.
pub(crate) fn fetch_image(url: &str) -> anyhow::Result<image::DynamicImage> {
    use std::io::Read;
    if let Some(bytes) = embedded(url) {
        return Ok(image::load_from_memory(&bytes?)?);
    }
    let (url, login) = login(url);
    let mut request = ureq::get(&url).timeout(FETCH_TIMEOUT);
    if let Some(login) = &login {
        request = request.set("Authorization", login);
    }
    let mut bytes = Vec::new();
    request.call()?.into_reader().take(MAX_IMAGE_BYTES).read_to_end(&mut bytes)?;
    Ok(image::load_from_memory(&bytes)?)
}

pub(crate) type Pixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;
pub(crate) fn pixels(img: image::RgbaImage) -> Pixels {
    Pixels::clone_from_slice(img.as_raw(), img.width(), img.height())
}
pub(crate) fn poster_pixels(img: &image::DynamicImage) -> Pixels {
    pixels(img.resize_to_fill(POSTER_SIZE.0, POSTER_SIZE.1, image::imageops::FilterType::Triangle).to_rgba8())
}
/// A poster at the size the library wall draws it; the wall holds many, so no alpha channel.
pub(crate) fn wall_poster_pixels(img: &image::DynamicImage) -> slint::SharedPixelBuffer<slint::Rgb8Pixel> {
    let (w, h) = WALL_POSTER_SIZE;
    let small = img.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgb8();
    slint::SharedPixelBuffer::clone_from_slice(small.as_raw(), w, h)
}
/// Monochrome film grain to lay over the backdrop: white and black specks, mostly transparent.
/// Drawn once, a speck to a pixel of the screen; a fixed seed keeps it the same from run to run.
pub(crate) fn grain() -> slint::Image {
    let (w, h) = crate::remote::model::get().screen();
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
    let mut x: u32 = 0x9E37_79B9;
    for p in buf.make_mut_slice() {
        // xorshift32
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        let v = (x & 0xFF) as u8;
        let a = ((x >> 8) & 0x1F) as u8;
        *p = slint::Rgba8Pixel { r: v, g: v, b: v, a };
    }
    slint::Image::from_rgba8(buf)
}
/// Small, blurred, darker and a little greyer, so it sits behind the controls. The window scales
/// it up smoothly, which softens it further.
pub(crate) fn backdrop_pixels(img: &image::DynamicImage) -> Pixels {
    let small = img.resize_to_fill(BACKDROP_SIZE.0, BACKDROP_SIZE.1, image::imageops::FilterType::Triangle).to_rgba8();
    let mut soft = image::imageops::blur(&small, 3.2);
    for p in soft.pixels_mut() {
        let [r, g, b, _] = p.0;
        let grey = 0.3 * r as f32 + 0.59 * g as f32 + 0.11 * b as f32;
        let mix = |c: u8| ((c as f32 * 0.5 + grey * 0.5) * 0.62) as u8;
        p.0 = [mix(r), mix(g), mix(b), 255];
    }
    pixels(soft)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_in_an_address_becomes_a_header_and_leaves_the_address() {
        let (url, header) = login("http://kodi:p%40ss%3aword@10.0.0.5:8080/image/image%3a%2f%2fa%40b");
        assert_eq!(url, "http://10.0.0.5:8080/image/image%3a%2f%2fa%40b", "an @ further on is the picture's own");
        // kodi:p@ss:word
        assert_eq!(header.as_deref(), Some("Basic a29kaTpwQHNzOndvcmQ="));
        assert_eq!(login("http://10.0.0.5:8080/image/x"), ("http://10.0.0.5:8080/image/x".to_string(), None));
        assert_eq!(shown("http://kodi:secret@host/x"), "http://host/x");
        assert_eq!(shown("data:image;base64,AAAA"), "data:(22 characters)");
    }

    #[test]
    fn an_image_handed_over_whole_is_read_without_fetching() {
        use base64::Engine;
        let jpeg = include_bytes!("../../../ui/assets/onboarding/matrix-poster.jpg");
        let address = format!("data:image;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg));
        let direct = image::load_from_memory(jpeg).unwrap();
        let read = fetch_image(&address).unwrap();
        assert_eq!((read.width(), read.height()), (direct.width(), direct.height()));
        assert!(fetch_image("data:image;base64,not base64!").is_err());
        assert!(fetch_image("data:image;base64,AAAA").is_err(), "bytes that are no image");
    }
}

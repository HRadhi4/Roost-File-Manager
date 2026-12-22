//! Picture viewer tools: crop and resize only, saved as a copy or over the original.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::{Query, State};
use axum::Json;
use image::{DynamicImage, ImageDecoder, ImageReader};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

/// Open a picture turned the right way up (phones store a "turn me" note instead of turning it).
/// At most two pictures are opened at once, each within a memory limit, so a huge or booby-trapped
/// picture (or many at once) can't use up a small Home Assistant box's memory.
static OPENING: std::sync::Mutex<u32> = std::sync::Mutex::new(0);
static FREED: std::sync::Condvar = std::sync::Condvar::new();

struct Slot;
impl Slot {
    fn take() -> Slot {
        let mut n = OPENING.lock().unwrap();
        while *n >= 2 {
            n = FREED.wait(n).unwrap();
        }
        *n += 1;
        Slot
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        *OPENING.lock().unwrap() -= 1;
        FREED.notify_one();
    }
}

pub fn open_oriented(p: &Path) -> anyhow::Result<DynamicImage> {
    let _slot = Slot::take();
    let mut reader = ImageReader::open(p)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(300 * 1024 * 1024);
    limits.max_image_width = Some(30_000);
    limits.max_image_height = Some(30_000);
    reader.limits(limits);
    let mut dec = reader.into_decoder()?;
    let orient = dec.orientation().ok();
    let mut img = DynamicImage::from_decoder(dec)?;
    if let Some(o) = orient {
        img.apply_orientation(o);
    }
    Ok(img)
}

pub async fn info(State(app): State<Arc<App>>, user: User, Query(q): Query<crate::fsops::PathQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let full = r.full.clone();
    let (w, h) = tokio::task::spawn_blocking(move || -> anyhow::Result<(u32, u32)> {
        let img = open_oriented(&full)?;
        Ok((img.width(), img.height()))
    })
    .await
    .map_err(|_| ApiError::internal("Reading stopped."))?
    .map_err(|_| ApiError::bad("This picture can't be read."))?;
    let size = std::fs::metadata(&r.full)?.len();
    let full = r.full.clone();
    let photo = tokio::task::spawn_blocking(move || photo_details(&full)).await.ok().flatten();
    Ok(Json(json!({"width": w, "height": h, "size": size, "can_edit": app.level(&user, &r.root.id) >= Level::Upload, "photo": photo})))
}

/// What the camera wrote into the photo: when it was taken, the camera, the settings and where.
/// Only read, never changed; a photo without these details simply has none.
pub fn photo_details(p: &Path) -> Option<Value> {
    use exif::{In, Tag, Value as EV};
    let file = std::fs::File::open(p).ok()?;
    // Some phones and editing apps write slightly broken details: keep whatever can be read.
    let ex = match exif::Reader::new().continue_on_error(true).read_from_container(&mut std::io::BufReader::new(file)) {
        Ok(e) => e,
        Err(exif::Error::PartialResult(p)) => p.into_inner().0,
        Err(_) => return None,
    };
    let text = |tag: Tag| ex.get_field(tag, In::PRIMARY).map(|f| f.display_value().to_string().trim_matches('"').trim().to_string()).filter(|s| !s.is_empty());
    let rational = |tag: Tag| match ex.get_field(tag, In::PRIMARY).map(|f| &f.value) {
        Some(EV::Rational(v)) if !v.is_empty() && v[0].denom != 0 => Some(v[0].num as f64 / v[0].denom as f64),
        _ => None,
    };
    // "2024:03:12 08:41:03" → "2024-03-12T08:41:03" (the camera's own clock, no time zone).
    let taken = text(Tag::DateTimeOriginal).or_else(|| text(Tag::DateTime)).and_then(|d| {
        let n: Vec<&str> = d.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).collect();
        (n.len() >= 6 && n[0] != "0000").then(|| format!("{}-{}-{}T{}:{}:{}", n[0], n[1], n[2], n[3], n[4], n[5]))
    });
    let make = text(Tag::Make).unwrap_or_default();
    let model = text(Tag::Model).unwrap_or_default();
    // "Google" + "Pixel 8" reads "Google Pixel 8"; "Canon" + "Canon EOS R6" stays "Canon EOS R6".
    let camera = if model.to_lowercase().starts_with(&make.to_lowercase()) { model } else { format!("{make} {model}").trim().to_string() };
    let fnum = rational(Tag::FNumber);
    let exposure = rational(Tag::ExposureTime);
    let iso = ex.get_field(Tag::PhotographicSensitivity, In::PRIMARY).and_then(|f| f.value.get_uint(0));
    let focal = rational(Tag::FocalLength);
    let coord = |tag: Tag, refr: Tag| -> Option<f64> {
        let EV::Rational(v) = &ex.get_field(tag, In::PRIMARY)?.value else { return None };
        if v.len() < 3 || v.iter().any(|r| r.denom == 0) { return None; }
        let deg = v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0;
        let r = text(refr).unwrap_or_default();
        Some(if r.starts_with('S') || r.starts_with('W') { -deg } else { deg })
    };
    let place = match (coord(Tag::GPSLatitude, Tag::GPSLatitudeRef), coord(Tag::GPSLongitude, Tag::GPSLongitudeRef)) {
        (Some(la), Some(lo)) if la.abs() <= 90.0 && lo.abs() <= 180.0 && (la != 0.0 || lo != 0.0) => Some(json!({"lat": (la * 1e6).round() / 1e6, "lon": (lo * 1e6).round() / 1e6})),
        _ => None,
    };
    let v = json!({
        "taken": taken, "camera": if camera.is_empty() { None } else { Some(camera) },
        "f": fnum.map(|f| (f * 10.0).round() / 10.0),
        "exposure": exposure.map(|e| if e >= 1.0 { format!("{}s", (e * 10.0).round() / 10.0) } else { format!("1/{}", (1.0 / e).round()) }),
        "iso": iso, "focal": focal.map(|f| f.round()), "place": place,
    });
    if v.as_object()?.values().all(|x| x.is_null()) { None } else { Some(v) }
}

#[derive(Deserialize)]
pub struct Crop {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

#[derive(Deserialize)]
pub struct EditQ {
    path: String,
    crop: Option<Crop>,
    width: Option<u32>,
    height: Option<u32>,
    /// "copy" or "replace"
    save: String,
    #[serde(default = "q90")]
    quality: u8,
}
fn q90() -> u8 { 90 }

pub async fn edit(State(app): State<Arc<App>>, user: User, Json(q): Json<EditQ>) -> ApiResult<Json<Value>> {
    let replace = q.save == "replace";
    let r = app.check(&user, &q.path, if replace { Level::Edit } else { Level::Upload })?;
    app.require_open(&user, &r)?;
    let name = r.name();
    let ext = util::ext(&name);
    let fmt = match ext.as_str() {
        "jpg" | "jpeg" => image::ImageFormat::Jpeg,
        "png" => image::ImageFormat::Png,
        "webp" => image::ImageFormat::WebP,
        "gif" => image::ImageFormat::Gif,
        "bmp" => image::ImageFormat::Bmp,
        "tif" | "tiff" => image::ImageFormat::Tiff,
        _ => return Err(ApiError::bad("This kind of picture can't be edited here.")),
    };
    let parent = r.full.parent().unwrap().to_path_buf();
    let out = if replace {
        r.full.clone()
    } else {
        let (stem, e) = name.rsplit_once('.').unwrap_or((&name, &ext));
        util::free_name(&parent, &format!("{stem} edited.{e}"))
    };
    if replace {
        // The original waits in the recycle bin, so "Replace" can still be undone.
        let tmp_copy = parent.join(format!(".rfm-orig-{}", util::random_id(6)));
        std::fs::copy(&r.full, &tmp_copy)?;
        let rr = app.resolve(&format!("{}/{}", r.parent_vpath().unwrap(), tmp_copy.file_name().unwrap().to_string_lossy()))?;
        crate::bin::trash(&app, &user, &rr)?;
    }
    let (src, dst, crop, w, h, quality) = (r.full.clone(), out.clone(), q.crop, q.width, q.height, q.quality.clamp(40, 100));
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let mut img = open_oriented(&src)?;
        if let Some(c) = crop {
            if c.w == 0 || c.h == 0 || c.x + c.w > img.width() || c.y + c.h > img.height() {
                anyhow::bail!(ApiError::bad("The crop is outside the picture."));
            }
            img = img.crop_imm(c.x, c.y, c.w, c.h);
        }
        if let (Some(w), Some(h)) = (w, h) {
            if w == 0 || h == 0 || w > 20000 || h > 20000 {
                anyhow::bail!(ApiError::bad("Choose a size between 1 and 20000."));
            }
            // About 60 million pixels at most (a big poster), so the new picture fits in memory.
            if (w as u64) * (h as u64) > 60_000_000 {
                anyhow::bail!(ApiError::bad("That size is too big. Choose a smaller width or height."));
            }
            if (w, h) != (img.width(), img.height()) {
                img = img.resize_exact(w, h, image::imageops::FilterType::Lanczos3);
            }
        }
        let tmp = dst.with_file_name(format!(".rfm-img-{}", util::random_id(6)));
        {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
            if fmt == image::ImageFormat::Jpeg {
                let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, quality);
                img.to_rgb8().write_with_encoder(enc)?;
            } else {
                img.write_to(&mut f, fmt)?;
            }
        }
        std::fs::rename(&tmp, &dst)?;
        Ok(())
    })
    .await
    .map_err(|_| ApiError::internal("Saving stopped."))??;
    let vp = format!("{}/{}", r.parent_vpath().unwrap(), out.file_name().unwrap().to_string_lossy());
    app.log(&user, if replace { "edit picture" } else { "save picture copy" }, &r.vpath(), &vp);
    Ok(Json(json!({"path": vp, "size": std::fs::metadata(&out)?.len()})))
}

#[cfg(test)]
mod photo_tests {
    #[test]
    fn reads_camera_details() {
        let p = std::path::Path::new("/tmp/rfm/media/gallery/pic1.jpg");
        if !p.exists() { return; }
        let v = super::photo_details(p).expect("details");
        assert_eq!(v["camera"], "Google Pixel 8");
        assert_eq!(v["taken"], "2025-03-12T08:41:03");
        assert_eq!(v["exposure"], "1/120");
        assert!((v["place"]["lat"].as_f64().unwrap() - 26.225).abs() < 0.001);
    }
}

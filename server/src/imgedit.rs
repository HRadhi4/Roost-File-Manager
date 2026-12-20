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
    Ok(Json(json!({"width": w, "height": h, "size": size, "can_edit": app.level(&user, &r.root.id) >= Level::Upload})))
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

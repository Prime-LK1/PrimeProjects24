//! Profile pictures. Anyone signed in sets their own (`PUT /api/me/avatar`, multipart field `file`);
//! the server turns it upright (phone EXIF), crops the centre square and stores a 256×256 JPEG.
//! Apps fetch `GET /api/users/{id}/avatar?v=<avatar_version>` (cached for a year: a new picture
//! gets a new version) and learn versions from the user list (`avatar_version`).

use crate::{
    auth::{CurrentUser, TokenUser},
    db,
    error::{AppError, AppResult},
    routes::users,
    state::AppState,
};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, State},
    http::header,
    response::Response,
    routing::{get, put},
    Json, Router,
};
use image::{ImageDecoder, ImageReader};
use prime_shared::{ServerEvent, UserDto};
use std::io::Cursor;
use std::path::PathBuf;

const MAX_UPLOAD: usize = 15 * 1024 * 1024;
const SIZE: u32 = 256;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/me/avatar",
            put(set_avatar).delete(remove_avatar).layer(DefaultBodyLimit::max(MAX_UPLOAD + 64 * 1024)),
        )
        .route("/api/users/{id}/avatar", get(get_avatar))
}

fn avatar_path(st: &AppState, user_id: &str) -> PathBuf {
    st.config.data_dir.join("avatars").join(format!("{user_id}.jpg"))
}

/// Decodes any common image, applies the camera orientation, crops the centre square, 256×256 JPEG.
fn to_avatar_jpeg(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|_| "That file isn't a picture we can read (use JPG, PNG or WebP)".to_string())?;
    let orientation = decoder.orientation().ok();
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(|e| format!("Couldn't read the picture: {e}"))?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let (w, h) = (img.width(), img.height());
    if w < 16 || h < 16 {
        return Err("The picture is too small".into());
    }
    let side = w.min(h);
    let square = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let small = square.resize_exact(SIZE, SIZE, image::imageops::FilterType::Lanczos3).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
        .encode_image(&small)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

async fn set_avatar(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    mut multipart: Multipart,
) -> AppResult<Json<UserDto>> {
    let mut data = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| AppError::TooLarge("Pictures must be smaller than 15 MB".into()))?
    {
        if field.name() == Some("file") {
            data = Some(field.bytes().await.map_err(|_| AppError::TooLarge("Pictures must be smaller than 15 MB".into()))?);
            break;
        }
    }
    let data = data.ok_or_else(|| AppError::bad("Choose a picture"))?;
    let jpeg = tokio::task::spawn_blocking(move || to_avatar_jpeg(&data))
        .await
        .map_err(anyhow::Error::from)?
        .map_err(AppError::bad)?;
    let path = avatar_path(&st, &me.id);
    tokio::fs::create_dir_all(path.parent().expect("has parent")).await.map_err(anyhow::Error::from)?;
    let tmp = path.with_extension("tmp");
    tokio::fs::write(&tmp, &jpeg).await.map_err(anyhow::Error::from)?;
    tokio::fs::rename(&tmp, &path).await.map_err(anyhow::Error::from)?;
    sqlx::query("UPDATE users SET avatar_version = ?, updated_at = ? WHERE id = ?")
        .bind(db::now_ms())
        .bind(db::now_ms())
        .bind(&me.id)
        .execute(&st.db)
        .await?;
    st.hub.send_to_all(&ServerEvent::UsersChanged);
    Ok(Json(users::find_user(&st.db, &me.id).await?.into_dto()))
}

async fn remove_avatar(State(st): State<AppState>, CurrentUser(me): CurrentUser) -> AppResult<Json<UserDto>> {
    let _ = tokio::fs::remove_file(avatar_path(&st, &me.id)).await;
    sqlx::query("UPDATE users SET avatar_version = NULL, updated_at = ? WHERE id = ?")
        .bind(db::now_ms())
        .bind(&me.id)
        .execute(&st.db)
        .await?;
    st.hub.send_to_all(&ServerEvent::UsersChanged);
    Ok(Json(users::find_user(&st.db, &me.id).await?.into_dto()))
}

/// Any signed-in user may see anyone's picture (header or `?token=`).
async fn get_avatar(State(st): State<AppState>, TokenUser(_me): TokenUser, Path(id): Path<String>) -> AppResult<Response> {
    if id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(AppError::NotFound("Picture"));
    }
    let bytes = tokio::fs::read(avatar_path(&st, &id)).await.map_err(|_| AppError::NotFound("Picture"))?;
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "image/jpeg")
        .header(header::CACHE_CONTROL, "private, max-age=31536000, immutable")
        .header("X-Content-Type-Options", "nosniff")
        .body(Body::from(bytes))
        .map_err(anyhow::Error::from)?)
}

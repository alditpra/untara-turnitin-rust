//! Data awal sesuai peran (staf, mahasiswa, atau onboarding).

use serde_json::{Value, json};

use super::{epoch_millis, staff_name};
use crate::files::StoredFile;
use crate::http::AppState;
use crate::models::{AuthUser, Profile, Staff, Ticket};
use crate::settings::Settings;
use crate::time;

pub async fn get_bootstrap(
    state: &AppState,
    user: &AuthUser,
    settings: &Settings,
) -> anyhow::Result<Value> {
    if let Some(staff) = Staff::load_active(&state.db, &user.email).await? {
        let mut open = Ticket::load_open(&state.db, settings.maks_cek_per_tiket).await?;
        open.sort_by_key(|ticket| epoch_millis(&ticket.timestamp));
        return Ok(json!({
            "role": "staff",
            "user": {
                "email": user.email,
                "name": staff_name(&staff),
                "picture": user.picture,
                "staffRole": staff.role,
            },
            "profile": null,
            "settings": settings,
            "tickets": open,
            "storageBytes": StoredFile::total_bytes(&state.db).await?,
        }));
    }

    let Some(profile) = Profile::load(&state.db, &user.email).await? else {
        return Ok(json!({
            "role": "onboarding",
            "user": user,
            "profile": null,
            "settings": settings,
            "tickets": [],
        }));
    };

    // Terakhir_Login diperbarui maksimal 1x per hari agar refresh tetap ringan.
    let now = time::now();
    if !time::is_same_jakarta_date(&profile.last_login_at, &time::jakarta_ymd(now)) {
        sqlx::query("UPDATE profiles SET last_login_at = ? WHERE email = ?")
            .bind(time::to_iso(now))
            .bind(&profile.email)
            .execute(&state.db)
            .await?;
    }

    // Terbaru lebih dulu; urutan stabil, jadi tiket yang sama waktunya tetap urut masuk.
    let mut mine = Ticket::load_for_email(&state.db, &user.email).await?;
    mine.sort_by_key(|ticket| std::cmp::Reverse(epoch_millis(&ticket.timestamp)));
    let name = if profile.full_name.is_empty() {
        &user.name
    } else {
        &profile.full_name
    };
    Ok(json!({
        "role": "student",
        "user": {
            "email": user.email,
            "name": name,
            "picture": user.picture,
        },
        "profile": profile.view(),
        "settings": settings,
        "tickets": mine,
    }))
}

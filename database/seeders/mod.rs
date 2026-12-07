use laravel::db::seeder;
use laravel::model::create;
use laravel_rust_permissions::{HasPermissions, Role};

use crate::models::User;

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    let user = create!(User::factory() {
        name: "Test User",
        email: "test@example.com",
        is_super_admin: true,
    })
    .await?;

    let administrator = create!(Role {
        name: "Administrator",
        is_system: true,
    })
    .await?;

    user.assign_role(&administrator).await?;

    Ok(())
}

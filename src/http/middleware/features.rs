use laravel::auth::Auth;
use laravel::container::Registrar;
use laravel::feature;
use laravel::foundation::ServiceProvider;
use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::models::User;

// A request reads several of the installation's switches; one query loads them all. Loading stores the
// default of each switch not saved yet, so a guest's visit, which changes nothing, reads them one by one...

#[middleware]
async fn load_features_signed_in(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    if auth.user().await?.is_some() {
        feature::all().await?;
    }

    Ok(next.run(request).await)
}

/// Loads the switches before the middleware of the providers added after it, which read some on every request: the
/// middleware of providers comes before the application's own.
#[derive(Debug)]
pub struct LoadFeaturesFirst;

impl ServiceProvider for LoadFeaturesFirst {
    fn register(&self, app: &mut Registrar) {
        app.middleware().web(|web| {
            web.append(load_features_signed_in);
        });
    }
}

pub mod avatar;
#[cfg(feature = "mcp")]
pub mod mcp_tokens;
pub mod password_link;
pub mod super_admin;

use laravel::auth::Passwords;
use laravel::inertia;
use laravel::lang;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::ValidRequest;
#[cfg(feature = "mcp")]
use laravel_rust_api_tokens::HasApiTokens;
use laravel_rust_authentication::security::Confirmation;
use laravel_rust_authentication::two_factor;
#[cfg(feature = "mcp")]
use laravel_rust_mcp_access::{Holder, ListedToken};
#[cfg(feature = "mcp")]
use laravel_rust_permissions::HasPermissions;
use laravel_rust_permissions::{Access, Catalog, HolderTables, Role, held_beyond, may_change};
use laravel_rust_support::{Text, text};
use laravel_rust_wayfinder::Page;
use serde::Serialize;
use ts_rs::TS;

use crate::actions::through::{Browser, Through};
use crate::actions::users::{self, ChangedUser, NewUser, Saved, UserFilter, UserSort, UserStatus};
use crate::http::listing::{Direction, Pages};
use crate::http::toast::Toast;
#[cfg(feature = "mcp")]
use crate::mcp::Area;
use crate::models::{AccountState, User, UserPolicy};
#[cfg(feature = "mcp")]
use crate::permissions::MANAGE_MCP;

/// What goes with an account, which depends on the build.
pub const DELETE_HINT: Text = if cfg!(feature = "oauth") {
    text!("The account, its tokens, connected agents and sign-ins are gone at once. The logs keep its name.")
} else if cfg!(feature = "mcp") {
    text!("The account, its tokens and sign-ins are gone at once. The logs keep its name.")
} else {
    text!("The account and its sign-ins are gone at once. The logs keep its name.")
};

/// The users the administrator may see, one page of them.
#[derive(Page)]
#[page("users/Index")]
struct Index {
    users: Vec<ListedUser>,
    pages: Pages,
    query: NarrowedUsers,
    statuses: &'static [UserStatus],
    roles: Vec<RoleChoice>,
    create: String,
}

#[derive(Serialize, TS)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "facts about the account that the list shows side by side"
)]
struct ListedUser {
    name: String,
    email: String,
    is_active: bool,
    verified: bool,
    two_factor: bool,
    /// Only a super admin sees other super admins, so for everyone else it never comes.
    // `default` reads nothing: with it ts-rs writes the field optional, as the JSON leaves it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    is_super_admin: bool,
    roles: Vec<String>,
    avatar: Option<String>,
    href: String,
}

/// How the list is narrowed and sorted, as the URL says.
#[derive(Serialize, TS)]
struct NarrowedUsers {
    search: Option<String>,
    status: Option<UserStatus>,
    role: Option<i64>,
    sort: UserSort,
    direction: Direction,
}

/// A role the list may be narrowed to.
#[derive(Serialize, TS)]
struct RoleChoice {
    id: i64,
    name: String,
}

/// The form for a new user, or one that exists.
#[derive(Page)]
#[page("users/Form")]
struct Form {
    user: Option<EditedUser>,
    access: Access,
    super_admin: Option<SuperAdmin>,
    /// What giving access, a first password's link and the super admin right ask for first.
    confirmation: Confirmation,
    /// The tokens of an account that exists, in a build with MCP.
    #[cfg(feature = "mcp")]
    #[page(omit_if_none)]
    mcp_tokens: Option<UserMcpTokens>,
    action: String,
    back: String,
}

/// The tokens an account issued itself, as its form lists them for an administrator.
#[cfg(feature = "mcp")]
#[derive(Serialize, TS)]
struct UserMcpTokens {
    tokens: Vec<ListedToken>,
    /// The log of what they did, for whoever manages MCP.
    log: Option<String>,
}

/// A user as the form edits one.
#[derive(Serialize, TS)]
struct EditedUser {
    name: String,
    email: String,
    is_active: bool,
    verified: bool,
    avatar: Option<Avatar>,
    /// Where to send a switched on account a new link to choose its first password, while it waits for one.
    password_link: Option<String>,
    two_factor: UserTwoFactor,
    /// It holds something the administrator looking at it lacks, who so may only look.
    locked: bool,
    /// What that is, by the names people read.
    lacking: Vec<String>,
    /// Where to delete it, for whoever may change it and isn't looking at their own: theirs they delete in their
    /// profile.
    destroy: Option<String>,
    /// What goes with the account when it is deleted, which depends on the features of the build.
    delete_hint: String,
}

/// Two-factor sign-in of a user someone else looks at.
#[laravel_rust_wayfinder::typescript]
#[derive(Serialize)]
struct UserTwoFactor {
    since: Option<Timestamp>,
    /// Where to reset it, while it's on and isn't your own.
    reset: Option<String>,
}

// Only a super admin gets the switch, on their own page locked.
#[derive(Serialize, TS)]
struct SuperAdmin {
    granted: bool,
    own: bool,
    action: String,
}

#[derive(Serialize, TS)]
struct Avatar {
    url: String,
    remove: String,
}

pub async fn index(
    Authenticated(me): Authenticated<User>,
    Query(filter): Query<UserFilter>,
) -> laravel::Result<inertia::Page> {
    let (pages, found) = Pages::of(users::page(&me, &filter).await?)?;
    let (sort, direction) = filter.sorting();
    let ids: Vec<i64> = found.iter().map(|user| user.id).collect();
    // Every role, which the filter offers anyway: each user's roles are picked from them, in their order by name.
    let all_roles = Role::query().order_by(Role::name).get().await?;
    let mut held = Role::ids_of_holders(HolderTables::USERS, &ids).await?;
    let two_factor = two_factor::second_factor_since(&ids).await?;

    let mut users = Vec::new();
    for user in found {
        let held = held.remove(&user.id).unwrap_or_default();
        users.push(ListedUser {
            roles: all_roles
                .iter()
                .filter(|role| held.contains(&role.id))
                .map(|role| role.name.clone())
                .collect(),
            href: route!(edit, &user)?,
            avatar: user.avatar.as_deref().map(crate::avatar::url).transpose()?,
            verified: user.email_verified_at.is_some(),
            two_factor: two_factor.contains_key(&user.id),
            name: user.name,
            email: user.email,
            is_active: user.is_active,
            is_super_admin: user.is_super_admin,
        });
    }

    Ok(Index {
        users,
        pages,
        query: NarrowedUsers {
            search: filter.search,
            status: filter.status,
            role: filter.role,
            sort,
            direction,
        },
        statuses: &UserStatus::ALL,
        roles: all_roles
            .into_iter()
            .map(|role| RoleChoice {
                id: role.id,
                name: role.name,
            })
            .collect(),
        create: route!(create)?,
    }
    .render())
}

pub async fn create(
    Authenticated(me): Authenticated<User>,
    session: Session,
    catalog: Inject<Catalog>,
) -> laravel::Result<inertia::Page> {
    form(&me, &session, None, &catalog, route!(store)?, None).await
}

pub async fn store(
    session: Browser,
    passwords: Passwords<User>,
    input: ValidRequest<NewUser>,
) -> laravel::Result<Redirect> {
    let (input, request) = input.into_parts();
    let through = Through::browser(&session);
    let user = users::create(&*session, through, input).await?;
    users::send_password_link(through, &passwords, &user, &request).await?;

    Toast::success(text!("User created. A link to choose a password went to the address.")).flash()?;

    Ok(redirect!(index))
}

pub async fn edit(
    Authenticated(me): Authenticated<User>,
    session: Session,
    user: User,
    catalog: Inject<Catalog>,
) -> laravel::Result<inertia::Page> {
    me.authorize(UserPolicy::view, &user).await?;
    let action = route!(update, &user)?;
    let super_admin = if me.is_super_admin {
        Some(SuperAdmin {
            granted: user.is_super_admin,
            own: user.id == me.id,
            action: route!(super_admin::store, &user)?,
        })
    } else {
        None
    };

    form(&me, &session, Some(user), &catalog, action, super_admin).await
}

pub async fn update(
    session: Browser,
    mut user: User,
    passwords: Passwords<User>,
    input: ValidRequest<ChangedUser>,
) -> laravel::Result<Redirect> {
    let (input, request) = input.into_parts();
    let through = Through::browser(&session);
    let Saved {
        handed_over,
        moved_from,
    } = users::update(&*session, through, &mut user, input, &request).await?;
    if let Some(from) = moved_from {
        users::announce_move(through, &user, &from).await?;
    }
    if handed_over {
        users::send_password_link(through, &passwords, &user, &request).await?;
    }

    Toast::success(if handed_over {
        text!("Activated. A link to choose a password went to the address.")
    } else {
        text!("User saved.")
    })
    .flash()?;

    Ok(redirect!(index))
}

pub async fn destroy(session: Browser, user: User) -> laravel::Result<Redirect> {
    session.authorize(UserPolicy::update, &user).await?;

    users::delete(&*session, Through::browser(&session), user).await?;

    Toast::success(text!("Account deleted.")).flash()?;

    Ok(redirect!(index))
}

async fn form(
    me: &User,
    session: &Session,
    user: Option<User>,
    catalog: &Catalog,
    action: String,
    super_admin: Option<SuperAdmin>,
) -> laravel::Result<inertia::Page> {
    let access = Access::of(user.as_ref(), catalog).await?;
    #[cfg(feature = "mcp")]
    let mcp_tokens = match &user {
        Some(user) => Some(UserMcpTokens::of(me, user).await?),
        None => None,
    };
    let user = match user {
        Some(user) => Some(EditedUser::of(me, user).await?),
        None => None,
    };

    Ok(Form {
        user,
        access,
        super_admin,
        confirmation: Confirmation::of(me, session).await?,
        #[cfg(feature = "mcp")]
        mcp_tokens,
        action,
        back: route!(index)?,
    }
    .render())
}

impl EditedUser {
    /// `user` as `me` sees them on the form: what `me` may do with the account, and what it holds that `me` lacks.
    async fn of(me: &User, user: User) -> laravel::Result<Self> {
        let changeable = may_change(me, &user).await?;
        let someone_else = user.id != me.id;
        let lacking = held_beyond(me, &user)
            .await?
            .into_iter()
            .map(|permission| lang::get!(permission.label().english()))
            .collect();
        let avatar = match &user.avatar {
            Some(name) => Some(Avatar {
                url: crate::avatar::url(name)?,
                remove: route!(avatar::destroy, &user)?,
            }),
            None => None,
        };
        let waits_for_password = user.account_state() == AccountState::AwaitingPassword;
        let since = two_factor::second_factor_since(&[user.id]).await?.remove(&user.id);

        Ok(Self {
            destroy: (changeable && someone_else)
                .then(|| route!(destroy, &user))
                .transpose()?,
            delete_hint: lang::get!(DELETE_HINT.english()),
            locked: !changeable,
            lacking,
            avatar,
            password_link: waits_for_password
                .then(|| route!(password_link::store, &user))
                .transpose()?,
            two_factor: UserTwoFactor {
                reset: (since.is_some() && someone_else)
                    .then(|| laravel::url::route(two_factor::reset::destroy::<User>, user.id))
                    .transpose()?,
                since,
            },
            verified: user.email_verified_at.is_some(),
            name: user.name,
            email: user.email,
            is_active: user.is_active,
        })
    }
}

#[cfg(feature = "mcp")]
impl UserMcpTokens {
    async fn of(me: &User, user: &User) -> laravel::Result<Self> {
        Ok(Self {
            tokens: listed_tokens(user).await?,
            log: mcp_log(me, user).await?,
        })
    }
}

/// The MCP log narrowed to what `holder` did, for those who may read it.
#[cfg(feature = "mcp")]
pub(crate) async fn mcp_log(me: &User, holder: &impl HasApiTokens) -> laravel::Result<Option<String>> {
    if !me.has_permission(&MANAGE_MCP).await? {
        return Ok(None);
    }

    Ok(Some(route!(
        laravel_rust_mcp_access::oversight::actions::index,
        holder = Holder::of(holder)?.to_string()
    )?))
}

/// The tokens `user` issued themselves, as their profile lists them: an agent's hourly token is not one of them.
#[cfg(feature = "mcp")]
async fn listed_tokens(user: &User) -> laravel::Result<Vec<ListedToken>> {
    ListedToken::all::<Area>(user.listed_tokens().await?, |token| {
        route!(mcp_tokens::destroy, user, token)
    })
    .await
}

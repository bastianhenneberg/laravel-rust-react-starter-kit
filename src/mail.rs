use laravel::lang;
use laravel::mail::{Mailable, Message};
use laravel::view::{data, view};
use laravel_rust_support::Text;

/// How long the link in a mail works. Password reset tokens last 60 minutes in the framework, and the other
/// links match them, so every mail says the same.
pub const LINK_MINUTES: u64 = 60;

/// Proves that this installation's mailer delivers, sent to the super admin who asked.
#[derive(Debug)]
pub struct TestMail;

impl Mailable for TestMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject(lang::get!("Test email: email delivery works"))
            .view(view("mail.test-mail", data! {})))
    }
}

/// A link to choose a password, for an account an administrator switched on, valid for `minutes`.
pub struct SetPassword {
    pub url: String,
    pub minutes: u64,
    /// Whether anyone may ask for a reset link themselves, so the email names only ways that work.
    pub forgot_password: bool,
}

// The link carries its token: whoever reads a log must not choose the password.
impl std::fmt::Debug for SetPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetPassword")
            .field("minutes", &self.minutes)
            .field("forgot_password", &self.forgot_password)
            .finish_non_exhaustive()
    }
}

impl Mailable for SetPassword {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(lang::get!("Your account is active")).view(view(
            "mail.set-password",
            data! { url => self.url, minutes => self.minutes, forgot_password => self.forgot_password },
        )))
    }
}

/// A link to confirm a new address for an account, sent to that address, valid for `minutes`.
pub struct ConfirmNewEmail {
    pub url: String,
    pub minutes: u64,
}

// The link carries its token, as the password link does.
impl std::fmt::Debug for ConfirmNewEmail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmNewEmail")
            .field("minutes", &self.minutes)
            .finish_non_exhaustive()
    }
}

impl Mailable for ConfirmNewEmail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject(lang::get!("Confirm your new address"))
            .view(view(
                "mail.confirm-new-email",
                data! { url => self.url, minutes => self.minutes },
            )))
    }
}

/// Tells the current address that someone asked to move the account to `masked`, and what to do if it wasn't them.
#[derive(Debug)]
pub struct EmailChangeRequested {
    pub masked: String,
    pub profile: String,
    pub reset: Option<String>,
}

impl Mailable for EmailChangeRequested {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject(lang::get!("Your address is about to change"))
            .view(view(
                "mail.email-change-requested",
                data! { masked => self.masked, profile => self.profile, reset => self.reset },
            )))
    }
}

/// Tells an account's old address that its sign-in moved to `masked` at `at`, by `by` where someone else moved it: if
/// nobody expected it, someone else may now reset the password there.
#[derive(Debug)]
pub struct AddressMoved {
    pub masked: String,
    pub by: Option<String>,
    pub at: String,
}

impl Mailable for AddressMoved {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject(lang::get!("Your account now signs in with another address"))
            .view(view(
                "mail.address-moved",
                data! { masked => self.masked, by => self.by, at => self.at },
            )))
    }
}

/// Sent instead of a confirmation link when the new address already belongs to another account.
#[derive(Debug)]
pub struct EmailTaken {
    pub login: String,
}

impl Mailable for EmailTaken {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject(lang::get!("This address already has an account"))
            .view(view("mail.email-taken", data! { login => self.login })))
    }
}

/// Tells a super admin that `by` opened a sign-in setting, such as managers no longer needing a second factor, so a
/// change nobody wanted doesn't go unseen.
///
/// `what` is the English of what was opened, which the mail translates.
#[derive(Debug)]
pub struct SignInSettingOpened {
    pub what: Text,
    pub by: String,
    pub settings: String,
}

impl Mailable for SignInSettingOpened {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject(lang::get!("A sign-in setting was loosened"))
            .view(view(
                "mail.setting-opened",
                data! { what => self.what, by => self.by, settings => self.settings },
            )))
    }
}

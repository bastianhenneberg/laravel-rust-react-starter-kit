//! What carries a secret, such as a link with its one-time token, may be written to a log as `{:?}` without it.

use app::mail::{ConfirmNewEmail, SetPassword};

#[test]
fn the_links_in_emails_stay_out_of_their_debug_output() {
    let token = ["ein", "geheimer", "token"].join("-");
    let url = format!("https://example.com/first-password#{token}");

    let shown = [
        format!(
            "{:?}",
            SetPassword {
                url: url.clone(),
                minutes: 60,
                forgot_password: true
            }
        ),
        format!("{:?}", ConfirmNewEmail { url, minutes: 60 }),
    ];

    for debug in shown {
        assert!(!debug.contains(&token), "{debug}");
        assert!(debug.contains("minutes: 60"), "{debug}");
    }
}

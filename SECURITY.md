# Security policy

## Supported versions

The starter kit has no releases: security fixes land on `main`. An application created from the template is your
own code from then on, so a fix doesn't reach it by itself. Take it over from the commit that fixes it, or from the
GitHub security advisory, which names what to change.

| Version | Security fixes |
| ------- | -------------- |
| `main`  | yes            |

The kit's packages come from crates.io and get fixes as new patch versions of their latest minor release; each
package has its own SECURITY.md. `cargo update` brings a fixed patch version into your application.

## Reporting a vulnerability

Please don't report a vulnerability in a public issue, pull request or discussion. Report it privately through
GitHub instead: open the **Security** tab of this repository and choose **Report a vulnerability**
([GitHub's guide](https://docs.github.com/en/code-security/security-advisories/guidance-on-reporting-and-writing-information-about-vulnerabilities/privately-reporting-a-security-vulnerability)).
Only the maintainers see your report. If the flaw lies in one of the packages, report it there or here; we pass it on.

A good report contains:

- the commit of the starter kit, or the version of the package, that you looked at,
- what an attacker can do and what they need for it (configuration, features, permissions),
- the steps or a minimal example that reproduce it,
- a fix or a way to mitigate it, if you have one.

## What happens next

We aim to acknowledge your report within seven days and to keep you informed until it is resolved. This is an
intention, not a guarantee.

Once a fix is on `main`, we publish a GitHub security advisory, crediting you if you wish. A flaw in a package also
goes to the [RustSec Advisory Database](https://rustsec.org), so that `cargo audit` and `cargo deny` warn everyone who
uses an affected version.

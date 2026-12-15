//! The packages' pages in `resources/js`, as `laravel <package>:ui` wrote them for the versions in use.

#[test]
fn the_pages_of_the_packages_are_current() {
    laravel_rust_permissions::assert_ui_current("resources/js");
    #[cfg(feature = "mcp")]
    laravel_rust_mcp_access::assert_ui_current("resources/js");
    #[cfg(feature = "monitor")]
    laravel_rust_monitor::assert_ui_current("resources/js");
    laravel_rust_authentication::assert_ui_current("resources/js");
    laravel_rust_audit::assert_ui_current("resources/js");
    #[cfg(feature = "oauth")]
    laravel_rust_oauth::assert_ui_current("resources/js");
    #[cfg(feature = "tenancy")]
    laravel_rust_multi_tenant::assert_ui_current("resources/js");
}

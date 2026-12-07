use laravel::db::AnyTransaction;

// laravel-rust-mcp-access stores its switch and its areas under names of its own. What was switched under the old
// names wins over a default a request may already have stored under the new ones...
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for statement in [
        "DELETE FROM features WHERE name = 'mcp-access' AND scope IN (SELECT scope FROM features WHERE name = 'mcp')",
        "UPDATE features SET name = 'mcp-access' WHERE name = 'mcp'",
        "DELETE FROM features WHERE name = 'mcp-access_areas' AND scope IN (SELECT scope FROM features WHERE name = 'mcp_areas')",
        "UPDATE features SET name = 'mcp-access_areas' WHERE name = 'mcp_areas'",
    ] {
        tx.query(statement).statement().await?;
    }

    Ok(())
}

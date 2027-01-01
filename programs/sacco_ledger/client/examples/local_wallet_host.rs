//! Local network readiness check. No public network, member grants or transfers.
#[cfg(target_os = "linux")]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    use sacco_ledger_local_client::private_bridge::local_host::Host;
    let root = std::env::args_os()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("fresh pilot directory required"))?;
    let host = Host::start(std::path::Path::new(&root)).await?;
    let height = host.verify().await?;
    println!("Local wallet connected at block {height}. Private socket ready. No member grants.");
    Ok(())
}
#[cfg(not(target_os = "linux"))]
fn main() {
    panic!("Linux pilot only");
}

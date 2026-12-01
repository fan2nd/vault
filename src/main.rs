mod api;
mod category_removal;
mod classify;
mod files;
mod mcp;
mod mcp_catalog;
mod mcp_items;
mod mcp_organize;
mod mcp_tools;
mod model;
mod organize;
mod query;
mod store;
use anyhow::{Context, Result};
use std::path::PathBuf;
fn default_data() -> PathBuf {
    if let Some(root) = std::env::var_os("STOCK_DATA") {
        return root.into();
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.join("data")))
        .unwrap_or_else(|| PathBuf::from("data"))
}
#[tokio::main]
async fn main() -> Result<()> {
    let mut data = default_data();
    let mut host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let mut port = std::env::var("PORT").unwrap_or_else(|_| "8765".into());
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data" => data = args.next().context("--data 缺少目录")?.into(),
            "--host" => host = args.next().context("--host 缺少地址")?,
            "--port" => port = args.next().context("--port 缺少端口")?,
            "--help" | "-h" => {
                println!("vault {}\n用法: vault [--data 目录] [--host 127.0.0.1] [--port 8765]\n单个服务同时提供网页与 API；不自动打开浏览器。",env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => anyhow::bail!("未知参数 {arg}"),
        }
    }
    let ip: std::net::IpAddr = host.parse()?;
    let port: u16 = port.parse()?;
    let listener = tokio::net::TcpListener::bind((ip, port))
        .await
        .context("无法监听服务地址，请检查端口及系统权限")?;
    let app = api::App::open(data.clone())?;
    println!(
        "vault http://{}\n数据目录: {}",
        listener.local_addr()?,
        data.display()
    );
    axum::serve(listener, api::router(app))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
#[cfg(test)]
mod tests;

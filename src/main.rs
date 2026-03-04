mod config;
mod models;
mod interceptors;
mod backend;
mod utils;

use config::Config;

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"))
        )
        .init();

    let config = Config::from_env()?;
    
    tracing::info!(
        "Configuration chargée - Proxy: {} | Albert API: {}", 
        config.proxy_address(),
        config.albert_completions_url()
    );

    println!("LLM Proxy - Configuration OK");
    println!("Proxy écoutera sur: {}", config.proxy_address());
    println!("Backend Albert: {}", config.albert_api_url);

    Ok(())
}

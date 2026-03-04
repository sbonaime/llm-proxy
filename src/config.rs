use anyhow::{Context, Result};
use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub proxy_host: String,
    pub proxy_port: u16,
    pub albert_api_url: String,
    pub albert_api_key: String,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        dotenvy::dotenv().ok();

        Ok(Config {
            proxy_host: env::var("PROXY_HOST")
                .unwrap_or_else(|_| "127.0.0.1".to_string()),
            proxy_port: env::var("PROXY_PORT")
                .unwrap_or_else(|_| "8080".to_string())
                .parse()
                .context("PROXY_PORT doit être un nombre valide")?,
            albert_api_url: env::var("ALBERT_API_URL")
                .unwrap_or_else(|_| "https://albert.api.etalab.gouv.fr/v1".to_string()),
            albert_api_key: env::var("ALBERT_API_KEY")
                .context("ALBERT_API_KEY doit être défini dans les variables d'environnement")?,
        })
    }

    pub fn proxy_address(&self) -> String {
        format!("{}:{}", self.proxy_host, self.proxy_port)
    }

    pub fn albert_completions_url(&self) -> String {
        format!("{}/chat/completions", self.albert_api_url)
    }
}

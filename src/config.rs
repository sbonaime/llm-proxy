use anyhow::{Context, Result};
use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub proxy_host: String,
    pub proxy_port: u16,
    pub albert_api_url: String,
    pub albert_api_key: String,
    /// Active la gestion des erreurs 429 (retry, backoff adaptatif, cooldown).
    /// Défaut : false (comportement historique : une seule tentative, erreur
    /// remontée directement au client). Mettre `RETRY_ENABLED=true` pour
    /// activer la résilience.
    pub retry_enabled: bool,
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
                .context("ALBERT_API_KEY doit être défini dans le fichier .env ou dans les variables d'environnement")?,
            retry_enabled: parse_bool_env("RETRY_ENABLED", false),
        })
    }

    pub fn albert_completions_url(&self) -> String {
        format!("{}/chat/completions", self.albert_api_url)
    }
}

/// Parse une variable d'environnement booléenne avec des conventions tolérantes.
///
/// Accepte (insensible à la casse) `true`/`false`, `1`/`0`, `yes`/`no`, `on`/`off`.
/// Toute autre valeur ou variable absente → `default`.
fn parse_bool_env(name: &str, default: bool) -> bool {
    match env::var(name) {
        Ok(s) => match s.trim().to_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => true,
            "false" | "0" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_bool_env_defaut_si_absente() {
        env::remove_var("TEST_BOOL_ABSENT");
        assert!(parse_bool_env("TEST_BOOL_ABSENT", true));
        assert!(!parse_bool_env("TEST_BOOL_ABSENT", false));
    }

    #[test]
    fn parse_bool_env_accepte_synonymes_true() {
        for v in ["true", "TRUE", "True", "1", "yes", "on"] {
            env::set_var("TEST_BOOL_TRUE", v);
            assert!(parse_bool_env("TEST_BOOL_TRUE", false), "valeur '{}'", v);
        }
        env::remove_var("TEST_BOOL_TRUE");
    }

    #[test]
    fn parse_bool_env_accepte_synonymes_false() {
        for v in ["false", "FALSE", "0", "no", "off"] {
            env::set_var("TEST_BOOL_FALSE", v);
            assert!(!parse_bool_env("TEST_BOOL_FALSE", true), "valeur '{}'", v);
        }
        env::remove_var("TEST_BOOL_FALSE");
    }

    #[test]
    fn parse_bool_env_invalide_revient_au_defaut() {
        env::set_var("TEST_BOOL_INVALID", "peut-etre");
        assert!(parse_bool_env("TEST_BOOL_INVALID", true));
        assert!(!parse_bool_env("TEST_BOOL_INVALID", false));
        env::remove_var("TEST_BOOL_INVALID");
    }
}

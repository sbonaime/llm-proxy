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
    /// URL du proxy sortant (réseau filtré). Exemple :
    /// "http://proxy.mon-etab.fr:3128". Absent → connexion directe
    /// vers l'API Albert. Lu depuis `UPSTREAM_PROXY`.
    pub upstream_proxy: Option<String>,
    /// Identifiant pour l'authentification du proxy sortant, si celui-ci en
    /// exige une. Lu depuis `UPSTREAM_PROXY_USER`. Absent → pas d'authentification.
    pub upstream_proxy_user: Option<String>,
    /// Mot de passe associé à `upstream_proxy_user`. Lu depuis
    /// `UPSTREAM_PROXY_PASSWORD`. Ignoré si aucun identifiant n'est défini.
    pub upstream_proxy_password: Option<String>,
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
            upstream_proxy: read_optional_env("UPSTREAM_PROXY"),
            upstream_proxy_user: read_optional_env("UPSTREAM_PROXY_USER"),
            upstream_proxy_password: read_optional_env("UPSTREAM_PROXY_PASSWORD"),
        })
    }

    pub fn albert_completions_url(&self) -> String {
        format!("{}/chat/completions", self.albert_api_url)
    }
}

/// Lit une variable d'environnement optionnelle.
///
/// Retourne `None` si la variable est absente ou si sa valeur est vide (ou
/// composée uniquement d'espaces). Les espaces de début et de fin sont
/// retirés. Cela évite qu'une ligne vide dans le fichier `.env`
/// (`UPSTREAM_PROXY=`) soit interprétée comme un proxy à utiliser.
fn read_optional_env(name: &str) -> Option<String> {
    match env::var(name) {
        Ok(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Err(_) => None,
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
    fn read_optional_env_absente_donne_none() {
        env::remove_var("TEST_OPT_ABSENT");
        assert_eq!(read_optional_env("TEST_OPT_ABSENT"), None);
    }

    #[test]
    fn read_optional_env_vide_donne_none() {
        env::set_var("TEST_OPT_VIDE", "   ");
        assert_eq!(read_optional_env("TEST_OPT_VIDE"), None);
        env::remove_var("TEST_OPT_VIDE");
    }

    #[test]
    fn read_optional_env_valeur_est_nettoyee() {
        env::set_var("TEST_OPT_VALEUR", "  http://proxy.etab.fr:3128  ");
        assert_eq!(
            read_optional_env("TEST_OPT_VALEUR"),
            Some("http://proxy.etab.fr:3128".to_string())
        );
        env::remove_var("TEST_OPT_VALEUR");
    }

    #[test]
    fn parse_bool_env_invalide_revient_au_defaut() {
        env::set_var("TEST_BOOL_INVALID", "peut-etre");
        assert!(parse_bool_env("TEST_BOOL_INVALID", true));
        assert!(!parse_bool_env("TEST_BOOL_INVALID", false));
        env::remove_var("TEST_BOOL_INVALID");
    }
}

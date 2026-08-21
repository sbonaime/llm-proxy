//! # Configuration du proxy
//!
//! Rassemble en une structure [`Config`] les réglages lus dans
//! l'environnement, `.env` compris : l'adresse d'écoute, l'accès à Albert, les
//! modèles de repli, la résilience 429 et le passthrough Anthropic.
//!
//! Une seule variable n'a pas de valeur par défaut, `ALBERT_API_KEY` : sans
//! elle le proxy ne peut pas s'authentifier, donc son absence fait échouer le
//! démarrage plutôt que la première requête. Les trois fonctions optionnelles
//! sont désactivées par défaut, pour préserver le comportement historique.
//!
//! Deux réglages échappent volontairement à ce module, `RUST_LOG` et les
//! variables `OTLP_*` : le subscriber `tracing` doit exister avant le
//! chargement de la configuration, pour que les erreurs de config soient
//! elles-mêmes journalisées (voir `crate::telemetry`).

use crate::paliers::PaliersRepli;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub proxy_host: String,
    pub proxy_port: u16,
    pub albert_api_url: String,
    pub albert_api_key: String,
    /// Active la gestion des erreurs 429 (retry, backoff adaptatif, cooldown).
    /// Défaut : true. Mettre `RETRY_ENABLED=false` pour revenir au
    /// comportement historique, une seule tentative et l'erreur remontée
    /// directement au client.
    pub retry_enabled: bool,

    /// Active le passthrough vers l'API Anthropic réelle sur `/v1/messages`.
    /// Quand il est actif, une requête dont le modèle commence par
    /// `passthrough_prefix` est relayée telle quelle vers Anthropic au lieu
    /// d'être traduite vers Albert. Défaut : false.
    pub passthrough_enabled: bool,
    /// Racine de l'API Anthropic (sans `/v1/messages`). Défaut : l'API publique.
    pub anthropic_api_url: String,
    /// Clé de l'API Anthropic (en-tête `x-api-key`). Requise si le passthrough
    /// est actif ; sinon le passthrough reste désactivé.
    pub anthropic_api_key: Option<String>,
    /// Préfixe de nom de modèle qui déclenche le passthrough. Défaut : `claude`.
    pub passthrough_prefix: String,
    /// Valeur par défaut de l'en-tête `anthropic-version` si le client n'en
    /// fournit pas. Défaut : `2023-06-01`.
    pub anthropic_version: String,
    /// Modèles Albert de repli utilisés quand un modèle Claude est demandé
    /// alors que le passthrough est désactivé, et politique de raisonnement
    /// associée à chacun. Évite de bloquer la session (Claude Code propose
    /// toujours Fable/Opus/Sonnet/Haiku dans son sélecteur) et permet de
    /// n'accorder un modèle lourd qu'aux paliers qui en ont besoin.
    ///
    /// Les variables correspondantes (`ALBERT_FALLBACK_*`, `REASONING_*`) sont
    /// lues par [`PaliersRepli::from_env`], qui les documente.
    pub paliers: PaliersRepli,

    /// Délai maximal, en secondes, d'un appel HTTP à Albert.
    ///
    /// Il borne une seule tentative, pas la boucle de retry : un appel qui
    /// essuie des 429 peut donc dépasser ce délai au total.
    ///
    /// Le défaut de 300 secondes tient à deux mesures. D'une part le temps de
    /// lecture du contexte par Albert croît beaucoup plus vite que sa taille :
    /// relevé le 2026-07-30, un prompt inédit de 12 400 jetons coûte 6
    /// secondes, un de 28 100 jetons en coûte 71, et le même renvoyé aussitôt
    /// 0,4 seconde grâce au cache de préfixe. L'ancienne valeur de 120
    /// secondes coupait donc les conversations devenues longues, avec une
    /// erreur de timeout qu'aucun message n'expliquait côté client. D'autre
    /// part Claude Code abandonne chaque tentative aux alentours de 300
    /// secondes et réémet sa requête : au-delà, le proxy attendrait une
    /// réponse dont plus personne ne veut, tout en laissant partir une seconde
    /// requête qui reconsomme le quota.
    pub albert_timeout_secs: u64,

    /// Sert la page d'état sur `/` et son JSON sur `/status`. Défaut : false,
    /// comme les autres fonctions optionnelles. Ces routes sont réservées à
    /// l'interface locale et tenues à l'écart du CORS permissif du proxy.
    pub status_enabled: bool,

    /// Relaie la réponse d'Albert au fil de l'eau quand le client demande un
    /// flux, au lieu de l'attendre entière pour la découper ensuite.
    ///
    /// Défaut : true, c'est le comportement voulu. L'interrupteur existe pour
    /// revenir à l'ancien chemin sans recompiler, si le relais se révélait
    /// fautif sur un modèle ou un client particulier.
    pub stream_enabled: bool,

    /// Préfixe `anthropic-albert/` sur les identifiants de `/v1/models` et
    /// `/api/v1/models`. Défaut : true, sans quoi Claude Code n'en voit aucun.
    pub anthropic_modeles_prefixe: bool,

    /// Plafond de jetons d'entrée par minute, par modèle
    /// (`TPM_LIMITES=openweight-medium:246000`). Fait attendre la requête au
    /// lieu de la laisser essuyer un 429 TPM. Table vide ou modèle absent :
    /// aucun contrôle.
    pub tpm_limites: HashMap<String, u64>,

    /// `TPM_LIMITES=auto` : le plafond est relevé sur le compte au lieu d'être
    /// écrit à la main. Voir `AlbertBackend::resoudre_plafonds`.
    pub tpm_auto: bool,

    /// Nom donné à cette instance, qui titre la page d'état et son onglet.
    ///
    /// Sert à distinguer deux proxys ouverts côte à côte dans le navigateur :
    /// vus depuis leur propre machine, ils écoutent tous les deux sur la
    /// boucle locale et portent sinon le même titre. Le nom titre la page
    /// plutôt que de s'y ajouter, un onglet tronquant par la droite : c'est
    /// `pi4` qu'il faut lire en premier, pas `llm-proxy - pi4`.
    pub proxy_nom: String,
}

// Les variables OTLP_ENABLED et OTLP_ENDPOINT ne passent pas par `Config` :
// comme RUST_LOG, elles sont lues directement par le module `telemetry`,
// car le subscriber doit être initialisé avant le chargement de la
// configuration (pour que la bannière de version et les erreurs de config
// soient déjà journalisées).

impl Config {
    /// Charge la configuration depuis les variables d'environnement.
    ///
    /// Le chargement du fichier `.env` est de la responsabilité de l'exécutable
    /// (`main`), fait avant l'initialisation de la télémétrie. Ce module n'y
    /// touche pas : il reste ainsi utilisable tel quel dans un contexte sans
    /// `main` (tests d'intégration, outil en ligne de commande).
    pub fn from_env() -> Result<Self> {
        Ok(Config {
            proxy_host: env::var("PROXY_HOST")
                .unwrap_or_else(|_| "127.0.0.1".to_string()),
            proxy_port: env::var("PROXY_PORT")
                .unwrap_or_else(|_| "8080".to_string())
                .parse()
                .context("PROXY_PORT doit être un nombre valide")?,
            albert_api_url: env_ou_defaut("ALBERT_API_URL", "https://albert.api.etalab.gouv.fr/v1"),
            albert_api_key: env::var("ALBERT_API_KEY")
                .context("ALBERT_API_KEY doit être défini dans le fichier .env ou dans les variables d'environnement")?,
            retry_enabled: parse_bool_env("RETRY_ENABLED", true),
            passthrough_enabled: parse_bool_env("PASSTHROUGH_ENABLED", false),
            anthropic_api_url: env_ou_defaut("ANTHROPIC_API_URL", "https://api.anthropic.com"),
            // Une clé vide vaut clé absente : le passthrough restera désactivé.
            anthropic_api_key: env::var("ANTHROPIC_API_KEY")
                .ok()
                .filter(|cle| !cle.trim().is_empty()),
            passthrough_prefix: env_ou_defaut("PASSTHROUGH_MODEL_PREFIX", "claude"),
            anthropic_version: env_ou_defaut("ANTHROPIC_VERSION", "2023-06-01"),
            paliers: PaliersRepli::from_env(),
            albert_timeout_secs: parse_duree_secondes_env("ALBERT_TIMEOUT_SECS", 300),
            status_enabled: parse_bool_env("STATUS_ENABLED", false),
            stream_enabled: parse_bool_env("STREAM_ENABLED", true),
            anthropic_modeles_prefixe: parse_bool_env("ANTHROPIC_MODELES_PREFIXE", true),
            tpm_limites: parse_tpm_limites("TPM_LIMITES"),
            tpm_auto: env_ou_defaut("TPM_LIMITES", "").trim().eq_ignore_ascii_case("auto"),
            proxy_nom: env_ou_defaut("PROXY_NOM", "llm-proxy").trim().to_string(),
        })
    }

    pub fn albert_completions_url(&self) -> String {
        crate::utils::joindre_url(&self.albert_api_url, "chat/completions")
    }
}

/// Lit une variable d'environnement en tombant sur `defaut` si elle est absente
/// OU vide (après trim).
///
/// Sans ce garde-fou, une variable définie mais vide (par ex.
/// `PASSTHROUGH_MODEL_PREFIX=`) écraserait la valeur par défaut par une chaîne
/// vide, ce qui casserait le routage (`starts_with("")` est toujours vrai).
pub(crate) fn env_ou_defaut(name: &str, defaut: &str) -> String {
    match env::var(name) {
        Ok(valeur) if !valeur.trim().is_empty() => valeur,
        _ => defaut.to_string(),
    }
}

/// Parse une variable d'environnement booléenne avec des conventions tolérantes.
///
/// Accepte (insensible à la casse) `true`/`false`, `1`/`0`, `yes`/`no`, `on`/`off`.
/// Toute autre valeur ou variable absente → `default`.
pub(crate) fn parse_bool_env(name: &str, default: bool) -> bool {
    match env::var(name) {
        Ok(s) => match s.trim().to_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => true,
            "false" | "0" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

/// Parse une table `modele:jetons` séparée par des virgules.
///
/// Une entrée mal formée est signalée et ignorée : le contrôle est optionnel,
/// une virgule de trop ne doit pas empêcher le proxy de démarrer.
pub(crate) fn parse_tpm_limites(name: &str) -> HashMap<String, u64> {
    let mut table = HashMap::new();
    let Ok(brut) = env::var(name) else {
        return table;
    };

    // `auto` n'est pas une entrée de table : il demande le relevé sur le compte.
    if brut.trim().eq_ignore_ascii_case("auto") {
        return table;
    }

    for entree in brut.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        let Some((modele, jetons)) = entree.split_once(':') else {
            tracing::warn!(
                "⚠  {} : entrée '{}' ignorée (format attendu : modele:jetons)",
                name,
                entree
            );
            continue;
        };

        match jetons.trim().parse::<u64>() {
            Ok(limite) if limite > 0 => {
                table.insert(modele.trim().to_string(), limite);
            }
            _ => tracing::warn!(
                "⚠  {} : entrée '{}' ignorée (attendu : un nombre de jetons supérieur à zéro)",
                name,
                entree
            ),
        }
    }

    table
}

/// Parse une durée en secondes depuis une variable d'environnement.
///
/// Revient à `defaut` si la variable est absente, illisible, ou vaut zéro. Le
/// cas de zéro mérite d'être écarté : `Duration::from_secs(0)` ne désactive pas
/// le délai chez `reqwest`, il le rend immédiat, si bien qu'une faute de frappe
/// ferait échouer toutes les requêtes. Une valeur invalide est signalée, pour
/// qu'un réglage silencieusement ignoré ne se transforme pas en mystère.
pub(crate) fn parse_duree_secondes_env(name: &str, defaut: u64) -> u64 {
    let Ok(brut) = env::var(name) else {
        return defaut;
    };

    match brut.trim().parse::<u64>() {
        Ok(secondes) if secondes > 0 => secondes,
        _ => {
            tracing::warn!(
                "⚠  {}='{}' ignoré (attendu : un nombre de secondes supérieur à zéro),                  valeur par défaut de {} s conservée",
                name,
                brut,
                defaut
            );
            defaut
        }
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
    fn duree_absente_revient_au_defaut() {
        env::remove_var("TEST_DUREE_ABSENTE");
        assert_eq!(parse_duree_secondes_env("TEST_DUREE_ABSENTE", 300), 300);
    }

    #[test]
    fn duree_valide_est_lue() {
        env::set_var("TEST_DUREE_VALIDE", "600");
        assert_eq!(parse_duree_secondes_env("TEST_DUREE_VALIDE", 300), 600);
        env::remove_var("TEST_DUREE_VALIDE");
    }

    #[test]
    fn duree_entouree_d_espaces_est_lue() {
        env::set_var("TEST_DUREE_ESPACES", "  90  ");
        assert_eq!(parse_duree_secondes_env("TEST_DUREE_ESPACES", 300), 90);
        env::remove_var("TEST_DUREE_ESPACES");
    }

    #[test]
    fn duree_invalide_revient_au_defaut() {
        for valeur in ["", "abc", "-5", "12.5"] {
            env::set_var("TEST_DUREE_INVALIDE", valeur);
            assert_eq!(
                parse_duree_secondes_env("TEST_DUREE_INVALIDE", 300),
                300,
                "valeur '{}'",
                valeur
            );
        }
        env::remove_var("TEST_DUREE_INVALIDE");
    }

    /// Zéro ne désactive pas le délai chez `reqwest`, il le rend immédiat : on
    /// refuse la valeur plutôt que de faire échouer toutes les requêtes.
    #[test]
    fn duree_zero_revient_au_defaut() {
        env::set_var("TEST_DUREE_ZERO", "0");
        assert_eq!(parse_duree_secondes_env("TEST_DUREE_ZERO", 300), 300);
        env::remove_var("TEST_DUREE_ZERO");
    }

    #[test]
    fn parse_bool_env_invalide_revient_au_defaut() {
        env::set_var("TEST_BOOL_INVALID", "peut-etre");
        assert!(parse_bool_env("TEST_BOOL_INVALID", true));
        assert!(!parse_bool_env("TEST_BOOL_INVALID", false));
        env::remove_var("TEST_BOOL_INVALID");
    }
}

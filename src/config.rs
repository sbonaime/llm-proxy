//! # Configuration du proxy
//!
//! Rassemble dans [`Config`] les réglages lus dans l'environnement, `.env`
//! compris.
//!
//! `ALBERT_API_KEY` est la seule sans valeur par défaut : son absence fait
//! échouer le démarrage plutôt que la première requête. Les fonctions
//! optionnelles sont coupées par défaut.
//!
//! `RUST_LOG` et les variables `OTLP_*` échappent à ce module : le subscriber
//! doit exister avant le chargement de la configuration, pour en journaliser
//! les erreurs (voir `crate::telemetry`).

use crate::paliers::PaliersRepli;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Fichier `.env` chargé au démarrage. Hors de [`Config`] : le chargement a
/// lieu dans `main`, avant qu'elle existe.
static FICHIER_CONFIG: OnceLock<PathBuf> = OnceLock::new();

/// Retient le fichier `.env` chargé. Appelé une fois, par `main`.
pub fn memoriser_fichier_config(chemin: PathBuf) {
    let _ = FICHIER_CONFIG.set(chemin);
}

/// Chemin du `.env` chargé, absent si tout vient de l'environnement.
pub fn fichier_config() -> Option<&'static Path> {
    FICHIER_CONFIG.get().map(PathBuf::as_path)
}

/// Chemin du `.env` pour affichage, `~` à la place du home de l'utilisateur.
/// Sous Windows, `USERPROFILE` d'abord : Git Bash et MSYS2 définissent `HOME`
/// en chemin POSIX, qui ne correspond jamais au chemin rendu par dotenvy.
pub fn fichier_config_affiche() -> Option<String> {
    let home = if cfg!(windows) {
        env::var("USERPROFILE").or_else(|_| env::var("HOME"))
    } else {
        env::var("HOME")
    };
    fichier_config().map(|c| abreger_home(c, home.ok().as_deref()))
}

/// Remplace le préfixe `home` par `~`. Chemin inchangé s'il est ailleurs.
/// Un home vide ou réduit à la racine est ignoré : il abrégerait tout chemin.
fn abreger_home(chemin: &Path, home: Option<&str>) -> String {
    let complet = chemin.display().to_string();

    let Some(home) = home else {
        return complet;
    };
    if home.is_empty() || home == "/" {
        return complet;
    }

    match chemin.strip_prefix(home) {
        Ok(reste) => format!("~/{}", reste.display()),
        Err(_) => complet,
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub proxy_host: String,
    pub proxy_port: u16,
    /// Jeton partagé exigé sur les routes de l'API (`PROXY_API_KEY`).
    ///
    /// Absent, aucun contrôle.
    pub proxy_api_key: Option<String>,
    pub albert_api_url: String,
    pub albert_api_key: String,
    /// Active la gestion des erreurs 429 (retry, backoff adaptatif, cooldown).
    /// Défaut : true. Mettre `RETRY_ENABLED=false` pour revenir au
    /// comportement historique, une seule tentative et l'erreur remontée
    /// directement au client.
    pub retry_enabled: bool,

    /// Intervalle, en secondes, entre deux reprises quand Albert renvoie un
    /// 502 ou un 503, une fois le backoff 6/12/24/48 épuisé. Défaut : 60.
    ///
    /// Cette reprise-là n'a pas de plafond de tentatives : elle repique
    /// jusqu'au retour d'Albert ou jusqu'à ce que le client raccroche.
    /// `RETRY_ENABLED=false` la coupe avec le reste.
    pub retry_panne_intervalle_secs: u64,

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
    /// alors que le passthrough est désactivé et politique de raisonnement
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
    /// Les 300 secondes par défaut tiennent à deux mesures. Le temps de lecture
    /// du contexte croît bien plus vite que sa taille : relevé le 2026-07-30,
    /// 6 secondes pour 12 400 jetons inédits, 71 pour 28 100. Et Claude Code
    /// abandonne vers 300 secondes puis réémet sa requête : attendre au-delà
    /// laisserait partir deux requêtes pour une réponse dont personne ne veut.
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

    /// `TPM_LIMITES=auto` : le proxy relève le plafond de jetons par minute sur
    /// le compte et fait attendre la requête plutôt que de la laisser essuyer
    /// un 429 TPM. Toute autre valeur, aucun contrôle. Voir
    /// `AlbertBackend::resoudre_plafonds`.
    pub tpm_auto: bool,

    /// `TPM_LIMITES=<nombre>` : plafond posé à la main, quand le relevé du
    /// compte se trompe. Un refus d'Albert citant une autre valeur l'emporte.
    pub tpm_fixe: Option<u64>,

    /// `ALBERT_RPM="modele:valeur,..."` : plafonds de requêtes par minute posés
    /// à la main, par modèle. Ils ne s'apprennent sinon que d'un refus, donc
    /// chaque redémarrage coûtait une rafale de 429.
    ///
    /// Le nom est le nom court du modèle, celui de la page d'état : le refus
    /// ne nomme pas le modèle, le proxy range le plafond sous le nom qu'il a
    /// résolu pour la requête.
    /// Un refus l'emporte tant qu'il est frais ; à sa péremption on retombe
    /// ici plutôt que dans le vide.
    pub albert_rpm: HashMap<String, u32>,

    /// Retient la fin d'une réponse le temps que la fenêtre de quota ait la
    /// place pour la requête suivante de la même conversation.
    ///
    /// Défaut : true. L'attente a lieu de toute façon ; là elle est prise sur
    /// une connexion ouverte et entretenue, plutôt que subie muette avant
    /// l'envoi suivant. Voir `crate::sluicer::spreader`.
    pub spreader_enabled: bool,

    /// `SPREADER_MESSAGE` : annoncer la retenue au client, par une ligne de
    /// texte dans la réponse.
    ///
    /// Défaut : false. La ligne entre dans la transcription du client, donc
    /// dans le contexte qu'il renverra au tour suivant. Réservé aux essais.
    pub spreader_message: bool,

    /// `SPREADER_LISSAGE` : occupation de la fenêtre, en pourcentage, au-delà
    /// de laquelle le spreader étale la cadence. Défaut 25, 0 le coupe.
    pub spreader_lissage: u8,

    /// Nom donné à cette instance, qui titre la page d'état et son onglet.
    ///
    /// Sert à distinguer deux proxys ouverts côte à côte dans le navigateur :
    /// vus depuis leur propre machine, ils écoutent tous les deux sur la
    /// boucle locale et portent sinon le même titre. Le nom titre la page
    /// plutôt que de s'y ajouter, un onglet tronquant par la droite : c'est
    /// `albert-proxy` qu'il faut lire en premier, pas
    /// `llm-proxy - albert-proxy`.
    pub proxy_nom: String,
}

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
            // Vide vaut absente : sinon `PROXY_API_KEY=` poserait un jeton vide.
            proxy_api_key: env::var("PROXY_API_KEY")
                .ok()
                .map(|jeton| jeton.trim().to_string())
                .filter(|jeton| !jeton.is_empty()),
            albert_api_url: env_ou_defaut("ALBERT_API_URL", "https://albert.api.etalab.gouv.fr/v1"),
            albert_api_key: env::var("ALBERT_API_KEY")
                .context("ALBERT_API_KEY doit être défini dans le fichier .env ou dans les variables d'environnement")?,
            retry_enabled: parse_bool_env("RETRY_ENABLED", true),
            retry_panne_intervalle_secs: parse_duree_secondes_env(
                "RETRY_PANNE_INTERVALLE_SECS",
                60,
            ),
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
            tpm_auto: env_ou_defaut("TPM_LIMITES", "").trim().eq_ignore_ascii_case("auto"),
            tpm_fixe: env_ou_defaut("TPM_LIMITES", "").trim().parse().ok(),
            albert_rpm: parse_rpm_env("ALBERT_RPM"),
            spreader_enabled: parse_bool_env("SPREADER_ENABLED", true),
            spreader_message: parse_bool_env("SPREADER_MESSAGE", false),
            spreader_lissage: parse_pourcentage_env("SPREADER_LISSAGE", 25),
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

/// Parse une durée en secondes depuis une variable d'environnement.
///
/// Revient à `defaut` si la variable est absente, illisible ou vaut zéro. Le
/// cas de zéro mérite d'être écarté : `Duration::from_secs(0)` ne désactive pas
/// le délai chez `reqwest`, il le rend immédiat, si bien qu'une faute de frappe
/// ferait échouer toutes les requêtes. Une valeur invalide est signalée, pour
/// qu'un réglage silencieusement ignoré ne se transforme pas en mystère.
/// Lit un pourcentage entier, de 0 à 100. Hors bornes ou illisible, le défaut
/// est conservé et la valeur signalée.
pub(crate) fn parse_pourcentage_env(name: &str, defaut: u8) -> u8 {
    let Ok(brut) = env::var(name) else {
        return defaut;
    };

    match brut.trim().parse::<u8>() {
        Ok(pourcent) if pourcent <= 100 => pourcent,
        _ => {
            tracing::warn!(
                "⚠  {}='{}' ignoré (attendu : un entier de 0 à 100), valeur par défaut de {} conservée",
                name,
                brut,
                defaut
            );
            defaut
        }
    }
}

/// Lit `modele:valeur,...`. Une entrée mal formée est signalée et sautée : un
/// plafond recopié de travers ne doit pas empêcher le démarrage.
///
/// `rsplit_once` et non `split_once` : un nom de modèle peut porter des
/// deux-points, la valeur est ce qui suit le dernier.
pub(crate) fn parse_rpm_env(name: &str) -> HashMap<String, u32> {
    let Ok(brut) = env::var(name) else {
        return HashMap::new();
    };

    brut.split(',')
        .map(str::trim)
        .filter(|entree| !entree.is_empty())
        .filter_map(|entree| {
            match entree.rsplit_once(':') {
                Some((modele, valeur)) => {
                    let modele = modele.trim();
                    // Zéro exclu : il ne bloquerait pas le modèle, il ferait
                    // attendre chaque requête sans fin.
                    match (modele.is_empty(), valeur.trim().parse::<u32>()) {
                        (false, Ok(plafond)) if plafond > 0 => {
                            Some((modele.to_string(), plafond))
                        }
                        _ => {
                            tracing::warn!(
                                "⚠  {}: entrée '{}' ignorée (attendu : modele:nombre, nombre supérieur à zéro)",
                                name,
                                entree
                            );
                            None
                        }
                    }
                }
                None => {
                    tracing::warn!(
                        "⚠  {}: entrée '{}' ignorée (attendu : modele:nombre)",
                        name,
                        entree
                    );
                    None
                }
            }
        })
        .collect()
}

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
    fn abreger_home_remplace_le_prefixe() {
        let chemin = Path::new("/home/moi/.local/share/llm-proxy/.env");
        assert_eq!(
            abreger_home(chemin, Some("/home/moi")),
            "~/.local/share/llm-proxy/.env"
        );
        assert_eq!(
            abreger_home(chemin, Some("/home/autre")),
            "/home/moi/.local/share/llm-proxy/.env"
        );
        assert_eq!(
            abreger_home(chemin, None),
            "/home/moi/.local/share/llm-proxy/.env"
        );
        // Un home réduit à la racine abrégerait n'importe quel chemin.
        assert_eq!(
            abreger_home(chemin, Some("/")),
            "/home/moi/.local/share/llm-proxy/.env"
        );
    }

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

    /// Un seuil hors bornes ou illisible ne doit pas armer un lissage arbitraire.
    #[test]
    fn parse_pourcentage_env_borne_et_revient_au_defaut() {
        assert_eq!(parse_pourcentage_env("TEST_PCT_ABSENT", 25), 25);

        env::set_var("TEST_PCT", " 50 ");
        assert_eq!(parse_pourcentage_env("TEST_PCT", 0), 50);
        for invalide in ["101", "-1", "beaucoup", ""] {
            env::set_var("TEST_PCT", invalide);
            assert_eq!(
                parse_pourcentage_env("TEST_PCT", 0),
                0,
                "valeur '{}'",
                invalide
            );
        }
        env::remove_var("TEST_PCT");
    }
}

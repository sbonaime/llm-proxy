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

mod cle;
mod lecture;
pub use cle::{encoder_dans_env, lire_cle_albert};
pub(crate) use lecture::{
    env_ou_defaut, parse_alias_env, parse_bool_env, parse_duree_secondes_env, parse_jetons_env,
    parse_pourcentage_env, parse_rpm_env,
};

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
    /// `/api/v1/models`. Défaut : false ; sans lui, Claude Code n'en voit aucun.
    pub anthropic_modeles_prefixe: bool,

    /// `ALIAS_MODELES="modele:alias,..."` : autres noms acceptés en entrée,
    /// pour un client qui refuse certains noms de modèle (Claude Desktop).
    pub alias_modeles: HashMap<String, String>,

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

    /// `TPM_REMISE_CACHE` : part des jetons en cache qu'Albert retire de son
    /// compte TPM, en pourcentage. Défaut 80, 0 compte le cache en entier.
    pub tpm_remise_cache: u8,

    /// Nom donné à cette instance, qui titre la page d'état et son onglet.
    ///
    /// Sert à distinguer deux proxys ouverts côte à côte dans le navigateur :
    /// vus depuis leur propre machine, ils écoutent tous les deux sur la
    /// boucle locale et portent sinon le même titre. Le nom titre la page
    /// plutôt que de s'y ajouter, un onglet tronquant par la droite : c'est
    /// `albert-proxy` qu'il faut lire en premier, pas
    /// `llm-proxy - albert-proxy`.
    pub proxy_nom: String,

    /// `MAX_TOKENS_PLAFOND` : borne le `max_tokens` transmis à Albert, qui le
    /// compte dans la fenêtre du modèle. Défaut 16384.
    pub max_tokens_plafond: u32,

    /// `ETAT_PERSISTANT` : conserver les cumuls de la page d'état d'un
    /// démarrage à l'autre, dans `etat.json`. Défaut false : les compteurs
    /// repartent de zéro à chaque démarrage.
    pub etat_persistant: bool,

    /// `RETRAIT_TOOL_CALLS_VIDES` : retirer un `tool_calls: []`. Défaut false.
    pub retrait_tool_calls_vides: bool,

    /// `TOOL_CALL_ID_REWRITE` : réécrire en neuf caractères les identifiants
    /// d'appel d'outil. Défaut false.
    pub tool_call_id_rewrite: bool,

    /// `TOOL_USER_BRIDGE` : insérer un tour assistant entre `tool` et `user`.
    /// Défaut false.
    pub tool_user_bridge: bool,

    /// `CORRECTION_APPELS_OUTIL_TEXTE` : convertir un appel d'outil écrit
    /// dans le texte. Défaut true.
    pub correction_appels_texte: bool,

    /// `REFUS_DANS_FENETRE` : compter dans la fenêtre une requête refusée par
    /// un 429, comme Albert avant sa 0.9.1. Défaut false.
    pub refus_dans_fenetre: bool,
}

impl Config {
    /// Charge la configuration depuis les variables d'environnement.
    ///
    /// Le chargement du fichier `.env` est de la responsabilité de l'exécutable
    /// (`main`), fait avant l'initialisation de la télémétrie. Ce module n'y
    /// touche pas : il reste ainsi utilisable tel quel dans un contexte sans
    /// `main` (tests d'intégration, outil en ligne de commande).
    pub fn from_env() -> Result<Self> {
        // La variable a disparu avec le relevé permanent. Le rappel saute à la
        // version suivante.
        if env::var("TPM_LIMITES").is_ok() {
            tracing::warn!("⚠  TPM_LIMITES ignoré : le relevé du compte est permanent");
        }

        Ok(Config {
            proxy_host: env::var("PROXY_HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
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
            albert_api_key: lire_cle_albert()?,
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
            anthropic_modeles_prefixe: parse_bool_env("ANTHROPIC_MODELES_PREFIXE", false),
            alias_modeles: parse_alias_env("ALIAS_MODELES"),
            albert_rpm: parse_rpm_env("ALBERT_RPM"),
            spreader_enabled: parse_bool_env("SPREADER_ENABLED", true),
            spreader_message: parse_bool_env("SPREADER_MESSAGE", false),
            spreader_lissage: parse_pourcentage_env("SPREADER_LISSAGE", 25),
            tpm_remise_cache: parse_pourcentage_env("TPM_REMISE_CACHE", 80),
            proxy_nom: env_ou_defaut("PROXY_NOM", "llm-proxy").trim().to_string(),
            max_tokens_plafond: parse_jetons_env("MAX_TOKENS_PLAFOND", 16384),
            etat_persistant: parse_bool_env("ETAT_PERSISTANT", false),
            retrait_tool_calls_vides: parse_bool_env("RETRAIT_TOOL_CALLS_VIDES", false),
            tool_call_id_rewrite: parse_bool_env("TOOL_CALL_ID_REWRITE", false),
            tool_user_bridge: parse_bool_env("TOOL_USER_BRIDGE", false),
            correction_appels_texte: parse_bool_env("CORRECTION_APPELS_OUTIL_TEXTE", true),
            refus_dans_fenetre: parse_bool_env("REFUS_DANS_FENETRE", false),
        })
    }

    pub fn albert_completions_url(&self) -> String {
        crate::utils::joindre_url(&self.albert_api_url, "chat/completions")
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

    /// La variable a disparu mais traîne dans les `.env` existants : elle doit
    /// être ignorée sans faire échouer le démarrage.
    #[test]
    fn tpm_limites_est_ignore_sans_faire_echouer() {
        // La clé de l'opérateur est rendue en sortant : `--include-ignored`
        // lance un vrai appel à Albert qui en a besoin.
        let cle_initiale = env::var("ALBERT_API_KEY").ok();
        env::set_var("ALBERT_API_KEY", "cle_de_test");
        env::set_var("TPM_LIMITES", "auto");

        let config = Config::from_env().expect("la configuration se charge");
        assert_eq!(config.albert_api_key, "cle_de_test");

        env::set_var("TPM_LIMITES", "246000");
        assert!(Config::from_env().is_ok());

        env::remove_var("TPM_LIMITES");
        match cle_initiale {
            Some(cle) => env::set_var("ALBERT_API_KEY", cle),
            None => env::remove_var("ALBERT_API_KEY"),
        }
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

    /// Un plafond de sortie nul couperait toutes les réponses : il revient au
    /// défaut, comme une valeur illisible.
    #[test]
    fn parse_jetons_env_revient_au_defaut() {
        assert_eq!(parse_jetons_env("TEST_JETONS_ABSENT", 16384), 16384);

        env::set_var("TEST_JETONS", " 4096 ");
        assert_eq!(parse_jetons_env("TEST_JETONS", 16384), 4096);
        for invalide in ["0", "-1", "beaucoup", ""] {
            env::set_var("TEST_JETONS", invalide);
            assert_eq!(
                parse_jetons_env("TEST_JETONS", 16384),
                16384,
                "valeur '{}'",
                invalide
            );
        }
        env::remove_var("TEST_JETONS");
    }
}

//! # Paliers de repli des modèles Claude
//!
//! Claude Code ne propose dans son sélecteur que des modèles Claude (Fable,
//! Opus, Sonnet, Haiku). Sans passthrough, le proxy doit donc décider vers quel
//! modèle Albert renvoyer chacun d'eux. Ce module tient cette table de
//! correspondance, ainsi que la politique de raisonnement associée à chaque
//! palier.
//!
//! Un modèle de repli unique pour tous les paliers gaspille du quota. Claude
//! Code n'envoie pas que sa boucle principale sur `/v1/messages` : il émet
//! aussi des requêtes Haiku pour ses tâches de fond (titre de conversation,
//! résumé, compactage de l'historique). Les traiter avec le même modèle lourd
//! que la boucle principale consomme des jetons pour rien, au moment précis où
//! la fenêtre TPM d'Albert est la plus tendue.
//!
//! La politique de raisonnement est attachée au palier et non au proxy entier,
//! parce que tous les modèles Albert ne l'acceptent pas : relevé le 30 juillet
//! 2026, `openweight-code-2` et `openweight-large` acceptent l'option, tandis
//! que `openweight-medium` et `openweight-small` la refusent par un 400
//! `chat_template is not supported for Mistral tokenizers`. Router Haiku vers
//! un modèle Mistral tout en forçant le raisonnement globalement ferait donc
//! échouer toutes les requêtes de fond.

use crate::config::env_ou_defaut;
use std::env;

/// Politique de raisonnement appliquée aux requêtes d'un palier.
///
/// Trois faits distincts se cachent derrière "le raisonnement est actif" : qui
/// décide (le proxy ou le client), ce qui est demandé (activé ou coupé), et à
/// quelle intensité. Albert n'expose aujourd'hui qu'un interrupteur booléen,
/// `chat_template_kwargs.thinking`, sans réglage d'intensité : cette
/// énumération ne modélise donc que les deux premiers faits. Le budget de
/// jetons éventuellement envoyé par Claude Code n'est lu que pour son signe
/// (voir `crate::translate`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raisonnement {
    /// Ne rien envoyer : Albert applique le comportement par défaut du modèle.
    /// Seul choix sûr pour les modèles à tokenizer Mistral, qui refusent
    /// `chat_template_kwargs` par un 400. C'est la valeur par défaut, celle qui
    /// laisse la requête partir exactement comme avant.
    Defaut,
    /// Suivre le champ `thinking` de la requête Claude Code.
    Client,
    /// Forcer le raisonnement, quelle que soit la demande du client.
    Actif,
    /// Couper le raisonnement, quelle que soit la demande du client.
    Coupe,
}

impl Raisonnement {
    /// Lit une politique dans une variable d'environnement.
    ///
    /// Une variable absente, vide, ou valant `herite` reprend `herite` : c'est
    /// ainsi qu'un palier suit la politique racine sans avoir à la recopier.
    /// Une valeur inconnue est signalée puis ignorée, pour qu'un réglage mal
    /// orthographié ne s'applique pas en silence.
    fn depuis_env(nom: &str, herite: Raisonnement) -> Raisonnement {
        let brut = match env::var(nom) {
            Ok(valeur) => valeur,
            Err(_) => return herite,
        };
        let valeur = brut.trim().to_lowercase();

        if valeur.is_empty() || valeur == "herite" || valeur == "inherit" {
            return herite;
        }

        match valeur.as_str() {
            "defaut" | "default" => Raisonnement::Defaut,
            "client" => Raisonnement::Client,
            "actif" | "on" | "true" => Raisonnement::Actif,
            "coupe" | "off" | "false" => Raisonnement::Coupe,
            _ => {
                tracing::warn!(
                    "⚠  {}='{}' ignoré (attendu : defaut, client, actif, coupe ou herite)",
                    nom,
                    brut
                );
                herite
            }
        }
    }
}

impl std::fmt::Display for Raisonnement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let nom = match self {
            Raisonnement::Defaut => "defaut",
            Raisonnement::Client => "client",
            Raisonnement::Actif => "actif",
            Raisonnement::Coupe => "coupe",
        };
        write!(f, "{}", nom)
    }
}

/// Un palier de repli : le modèle Albert visé et sa politique de raisonnement.
#[derive(Debug, Clone)]
pub struct Palier {
    pub modele: String,
    pub raisonnement: Raisonnement,
}

/// Table des paliers, un par famille de modèles Claude, plus le palier par
/// défaut appliqué à tout le reste.
///
/// Chaque palier est résolu une fois pour toutes au démarrage : un palier non
/// configuré recopie le palier par défaut, ce qui évite d'avoir à retomber sur
/// lui à chaque requête.
#[derive(Debug, Clone)]
pub struct PaliersRepli {
    defaut: Palier,
    fable: Palier,
    opus: Palier,
    sonnet: Palier,
    haiku: Palier,
}

impl PaliersRepli {
    /// Construit la table depuis l'environnement.
    ///
    /// Appelée par `Config::from_env`, qui reste le point d'entrée unique de
    /// lecture de l'environnement.
    pub fn from_env() -> Self {
        let defaut = Palier {
            modele: env_ou_defaut("ALBERT_FALLBACK_MODEL", "openweight-medium"),
            raisonnement: Raisonnement::depuis_env("REASONING_POLICY", Raisonnement::Defaut),
        };

        PaliersRepli {
            fable: palier_depuis_env("FABLE", &defaut),
            opus: palier_depuis_env("OPUS", &defaut),
            sonnet: palier_depuis_env("SONNET", &defaut),
            haiku: palier_depuis_env("HAIKU", &defaut),
            defaut,
        }
    }

    /// Palier correspondant au modèle demandé.
    ///
    /// La détection se fait par présence du nom de palier dans le nom du modèle,
    /// et non par égalité : Claude Code envoie des identifiants complets et
    /// datés (`claude-haiku-4-5-20251001`) qui changent à chaque version. Un
    /// modèle qui ne nomme aucun palier connu reçoit le palier par défaut.
    pub fn palier_pour(&self, modele: &str) -> &Palier {
        let minuscules = modele.to_lowercase();

        if minuscules.contains("haiku") {
            return &self.haiku;
        }
        if minuscules.contains("sonnet") {
            return &self.sonnet;
        }
        if minuscules.contains("opus") {
            return &self.opus;
        }
        if minuscules.contains("fable") {
            return &self.fable;
        }
        &self.defaut
    }

    /// Palier par défaut, appliqué aux modèles Albert demandés nommément.
    ///
    /// Un client qui vise directement `openweight-code-2` garde son modèle : on
    /// ne lui emprunte que la politique de raisonnement racine.
    pub fn defaut(&self) -> &Palier {
        &self.defaut
    }
}

/// Lit le palier `nom_palier` dans l'environnement, en héritant de `defaut`
/// pour chaque réglage absent.
fn palier_depuis_env(nom_palier: &str, defaut: &Palier) -> Palier {
    Palier {
        modele: env_ou_defaut(&format!("ALBERT_FALLBACK_{}", nom_palier), &defaut.modele),
        raisonnement: Raisonnement::depuis_env(
            &format!("REASONING_{}", nom_palier),
            defaut.raisonnement,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Construit une table de paliers sans passer par l'environnement, pour que
    /// les tests restent indépendants les uns des autres.
    fn paliers_de_test() -> PaliersRepli {
        let palier = |modele: &str, raisonnement: Raisonnement| Palier {
            modele: modele.to_string(),
            raisonnement,
        };

        PaliersRepli {
            defaut: palier("openweight-large", Raisonnement::Defaut),
            fable: palier("openweight-small", Raisonnement::Coupe),
            opus: palier("openweight-code-2", Raisonnement::Actif),
            sonnet: palier("openweight-code", Raisonnement::Client),
            haiku: palier("openweight-small", Raisonnement::Coupe),
        }
    }

    #[test]
    fn palier_reconnu_dans_un_identifiant_date() {
        let paliers = paliers_de_test();
        assert_eq!(
            paliers.palier_pour("claude-haiku-4-5-20251001").modele,
            "openweight-small"
        );
        assert_eq!(
            paliers.palier_pour("claude-sonnet-5").modele,
            "openweight-code"
        );
        assert_eq!(
            paliers.palier_pour("claude-opus-5[1m]").modele,
            "openweight-code-2"
        );
    }

    #[test]
    fn palier_insensible_a_la_casse() {
        let paliers = paliers_de_test();
        assert_eq!(
            paliers.palier_pour("Claude-Haiku-4-5").modele,
            "openweight-small"
        );
    }

    #[test]
    fn modele_sans_palier_connu_prend_le_defaut() {
        let paliers = paliers_de_test();
        assert_eq!(
            paliers.palier_pour("claude-3-5-turbo").modele,
            "openweight-large"
        );
        assert_eq!(
            paliers.palier_pour("claude-3-5-turbo").raisonnement,
            Raisonnement::Defaut
        );
    }

    #[test]
    fn le_palier_porte_sa_politique_de_raisonnement() {
        let paliers = paliers_de_test();
        assert_eq!(
            paliers.palier_pour("claude-opus-5").raisonnement,
            Raisonnement::Actif
        );
        assert_eq!(
            paliers.palier_pour("claude-haiku-4-5").raisonnement,
            Raisonnement::Coupe
        );
    }

    #[test]
    fn raisonnement_absent_herite() {
        env::remove_var("TEST_RAISONNEMENT_ABSENT");
        assert_eq!(
            Raisonnement::depuis_env("TEST_RAISONNEMENT_ABSENT", Raisonnement::Actif),
            Raisonnement::Actif
        );
    }

    #[test]
    fn raisonnement_valeurs_reconnues() {
        let cas = [
            ("defaut", Raisonnement::Defaut),
            ("client", Raisonnement::Client),
            ("actif", Raisonnement::Actif),
            ("ON", Raisonnement::Actif),
            ("coupe", Raisonnement::Coupe),
            ("  off  ", Raisonnement::Coupe),
        ];
        for (valeur, attendu) in cas {
            env::set_var("TEST_RAISONNEMENT_VALEURS", valeur);
            assert_eq!(
                Raisonnement::depuis_env("TEST_RAISONNEMENT_VALEURS", Raisonnement::Client),
                attendu,
                "valeur '{}'",
                valeur
            );
        }
        env::remove_var("TEST_RAISONNEMENT_VALEURS");
    }

    #[test]
    fn raisonnement_herite_explicite_et_valeur_inconnue() {
        for valeur in ["herite", "inherit", "", "peut-etre"] {
            env::set_var("TEST_RAISONNEMENT_HERITE", valeur);
            assert_eq!(
                Raisonnement::depuis_env("TEST_RAISONNEMENT_HERITE", Raisonnement::Coupe),
                Raisonnement::Coupe,
                "valeur '{}'",
                valeur
            );
        }
        env::remove_var("TEST_RAISONNEMENT_HERITE");
    }
}

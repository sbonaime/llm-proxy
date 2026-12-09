//! # Paliers de repli des modèles Claude
//!
//! Claude Code ne propose que des modèles Claude dans son sélecteur. Sans
//! passthrough, le proxy décide vers quel modèle Albert renvoyer chacun, et
//! avec quelle politique de raisonnement.
//!
//! Un repli unique gaspille le quota : les tâches de fond de Claude Code
//! (titre, résumé, compactage) partent en Haiku et les traiter avec le modèle
//! de la boucle principale consomme des jetons pour rien.
//!
//! Le raisonnement est réglé par palier parce que tous les modèles ne
//! l'acceptent pas : `openweight-small` le refuse par un 400 `chat_template is
//! not supported for Mistral tokenizers` (relevé le 1er décembre 2026).

use crate::config::env_ou_defaut;
use std::env;

/// Modèle de repli par défaut, quand `ALBERT_FALLBACK_MODEL` est absent.
///
/// `openweight-medium` n'appelait pas les outils au banc du 9 octobre 2026.
const MODELE_REPLI: &str = "openweight-large";

/// Politique de raisonnement appliquée aux requêtes d'un palier.
///
/// Trois faits distincts se cachent derrière "le raisonnement est actif" : qui
/// décide (le proxy ou le client), ce qui est demandé (activé ou coupé) et à
/// quelle intensité. Albert n'expose aujourd'hui qu'un interrupteur booléen,
/// `thinking` ou `enable_thinking` dans `chat_template_kwargs` selon le
/// modèle, sans réglage d'intensité : cette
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
    /// Une variable absente, vide ou valant `herite` reprend `herite` : c'est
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
            modele: env_ou_defaut("ALBERT_FALLBACK_MODEL", MODELE_REPLI),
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
    /// Un client qui vise directement `openweight-code` garde son modèle : on
    /// ne lui emprunte que la politique de raisonnement racine.
    pub fn defaut(&self) -> &Palier {
        &self.defaut
    }

    /// Les modèles visés, sans doublon.
    pub fn modeles(&self) -> Vec<&str> {
        let mut vus: Vec<&str> = Vec::new();
        for palier in [
            &self.defaut,
            &self.fable,
            &self.opus,
            &self.sonnet,
            &self.haiku,
        ] {
            if !vus.contains(&palier.modele.as_str()) {
                vus.push(&palier.modele);
            }
        }
        vus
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
mod tests;

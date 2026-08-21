//! # Table des fenêtres de contexte des modèles
//!
//! Albert annonce dans `/v1/models` la fenêtre de chaque modèle
//! (`max_context_length`). Le proxy la conserve ici, indexée par identifiant et
//! par alias, pour journaliser le pourcentage de contexte consommé après chaque
//! réponse.
//!
//! La table se remplit une fois au démarrage. Un échec n'est pas fatal, le log
//! d'usage omet alors le pourcentage, et une reprise est tentée plus tard depuis
//! le chemin d'une requête de conversation. Ce module ne fait aucun appel
//! réseau : il décide seulement quand une tentative est permise, et recueille
//! le résultat de celles que le backend mène.

use crate::models::openai::ModelEntry;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Un modèle d'Albert et l'ensemble des noms sous lesquels on peut le viser.
#[derive(Debug, Clone)]
pub(crate) struct ModeleDeclare {
    /// Nom le plus court, celui qu'un utilisateur écrit.
    pub nom: String,
    /// Les autres noms du même modèle, identifiant complet compris.
    pub autres_noms: Vec<String>,
    pub fenetre: u32,
    /// Nature déclarée par Albert (`text-generation`, `text-embeddings-inference`,
    /// `automatic-speech-recognition`...). La page d'état atténue les modèles
    /// qui ne conversent pas : ils sont connus, mais le proxy ne les sert pas.
    pub conversation: bool,
}

/// Délai minimal entre deux tentatives de chargement.
///
/// Sans ce délai, un Albert durablement injoignable ferait interroger
/// `/v1/models` à chaque requête de conversation, sans aucune chance de succès
/// supplémentaire.
#[cfg(not(test))]
pub(super) const DELAI_ENTRE_TENTATIVES: Duration = Duration::from_secs(60);

/// En test, la même cadence, ramenée à une durée observable.
///
/// Les tests de reprise interrogent un vrai serveur de mock : l'horloge virtuelle
/// de tokio ne convient pas ici, car elle avance pendant l'attente réseau et
/// déclenche le délai de garde de `list_models`. Raccourcir la cadence est le
/// seul écart entre la boucle testée et celle qui tourne en production.
#[cfg(test)]
pub(super) const DELAI_ENTRE_TENTATIVES: Duration = Duration::from_millis(50);

/// Préfixe des alias courts et stables qu'Albert documente (`openweight-code`,
/// `openweight-small`...). C'est sous ces noms que les clients sont configurés,
/// ce sont donc eux que la page d'état doit nommer.
const PREFIXE_ALIAS_STABLE: &str = "openweight-";

/// Contenu de la table, sous le verrou.
#[derive(Default)]
struct Etat {
    /// Table `alias|id de modèle -> fenêtre de contexte`.
    table: HashMap<String, u32>,
    /// Les modèles tels qu'Albert les déclare, un par entrée, avec tous leurs
    /// noms. La table ci-dessus est plate pour être interrogeable par n'importe
    /// lequel de ces noms ; cette liste-ci garde le regroupement, sans quoi la
    /// page d'état montrerait trois lignes pour un seul modèle.
    modeles: Vec<ModeleDeclare>,
    /// Passe à `true` dès qu'un chargement a abouti.
    ///
    /// Sert à distinguer deux situations que la seule table ne permet pas de
    /// départager : un modèle absent parce qu'Albert ne lui déclare pas de
    /// fenêtre (cas des modèles audio), et un modèle absent parce que la table
    /// n'a jamais pu être remplie. Seul le second cas justifie une nouvelle
    /// tentative.
    chargee: bool,
    /// Instant de la dernière tentative, pour espacer les reprises.
    derniere_tentative: Option<Instant>,
}

impl Etat {
    /// Décide si une tentative de chargement est autorisée, et note l'instant de
    /// celle qui est accordée.
    fn reclamer(&mut self, delai: Duration) -> bool {
        if self.chargee {
            return false;
        }
        let autorisee = match self.derniere_tentative {
            None => true,
            Some(instant) => instant.elapsed() >= delai,
        };
        if autorisee {
            self.derniere_tentative = Some(Instant::now());
        }
        autorisee
    }
}

/// Table partagée entre les clones du backend.
///
/// Le verrou n'est jamais tenu à travers un `await` : chaque méthode le prend et
/// le relâche, l'appel réseau restant à la charge de l'appelant. Un `Mutex` de
/// la bibliothèque standard suffit donc, et un verrou empoisonné est traité
/// comme une absence d'information plutôt que comme une panne.
#[derive(Clone, Default)]
pub(super) struct TableFenetres {
    etat: Arc<Mutex<Etat>>,
}

impl TableFenetres {
    /// Autorise ou refuse une tentative de chargement.
    ///
    /// Refuse dans deux cas : la table est déjà chargée, donc un modèle absent
    /// l'est réellement ; ou la tentative précédente est trop récente, ce qui
    /// évite de marteler Albert quand il ne répond pas.
    pub(super) fn reclamer_chargement(&self) -> bool {
        let Ok(mut etat) = self.etat.lock() else {
            return false;
        };
        etat.reclamer(DELAI_ENTRE_TENTATIVES)
    }

    /// Remplace le contenu de la table par les fenêtres annoncées par Albert.
    ///
    /// Chaque modèle est inscrit sous son identifiant et sous chacun de ses
    /// alias, puisque le client peut demander n'importe lequel des deux.
    pub(super) fn remplir(&self, modeles: Vec<ModelEntry>) {
        let Ok(mut etat) = self.etat.lock() else {
            return;
        };

        // Une liste vide n'est pas une réponse : c'est ce que renvoie une
        // passerelle qui répond 200 pendant qu'Albert redémarre. La verrouiller
        // comme un chargement abouti figerait la table vide pour de bon, sans
        // plus aucune reprise.
        if modeles.is_empty() {
            tracing::warn!("Albert déclare zéro modèle, table de contexte inchangée.");
            return;
        }

        etat.table.clear();
        etat.modeles.clear();
        for modele in modeles {
            if let Some(fenetre) = modele.max_context_length {
                for alias in &modele.aliases {
                    etat.table.insert(alias.clone(), fenetre);
                }
                etat.table.insert(modele.id.clone(), fenetre);

                let mut noms: Vec<String> = modele.aliases.clone();
                noms.push(modele.id.clone());
                let rang = choisir_nom(&noms);
                let nom = noms.remove(rang);
                etat.modeles.push(ModeleDeclare {
                    nom,
                    autres_noms: noms,
                    fenetre,
                    conversation: crate::http::models::est_modele_conversationnel(
                        &modele.model_type,
                    ),
                });
            }
        }
        etat.modeles
            .sort_by(|a, b| b.fenetre.cmp(&a.fenetre).then(a.nom.cmp(&b.nom)));
        etat.chargee = true;

        tracing::info!(
            "📊 Fenêtres de contexte chargées ({} entrée(s))",
            etat.table.len()
        );
    }

    /// Vrai dès qu'un chargement a abouti.
    ///
    /// Distinct de `reclamer_chargement`, qui refuse aussi une tentative encore
    /// trop récente : seul cet accesseur dit si la table tient l'information.
    pub(super) fn chargee(&self) -> bool {
        match self.etat.lock() {
            Ok(etat) => etat.chargee,
            Err(_) => false,
        }
    }

    /// Renvoie la fenêtre connue pour un modèle, identifiant ou alias.
    pub(super) fn fenetre_de(&self, modele: &str) -> Option<u32> {
        let etat = self.etat.lock().ok()?;
        etat.table.get(modele).copied()
    }

    /// Renvoie le nom stable d'un modèle, quel que soit le nom demandé.
    ///
    /// Un client peut viser `qwen3-coder-30b-A3b-instruct` pendant qu'un autre
    /// vise `openweight-code` : c'est le même modèle, et sans cette résolution
    /// les compteurs en font deux lignes.
    pub(super) fn nom_canonique(&self, modele: &str) -> Option<String> {
        let etat = self.etat.lock().ok()?;
        etat.modeles
            .iter()
            .find(|declare| {
                declare.nom == modele || declare.autres_noms.iter().any(|nom| nom == modele)
            })
            .map(|declare| declare.nom.clone())
    }

    /// Les modèles déclarés par Albert, un par entrée, de la plus grande
    /// fenêtre à la plus petite.
    ///
    pub(crate) fn instantane(&self) -> Vec<ModeleDeclare> {
        match self.etat.lock() {
            Ok(etat) => etat.modeles.clone(),
            Err(_) => Vec::new(),
        }
    }
}

/// Choisit, parmi les noms d'un modèle, celui sous lequel le nommer.
///
/// L'alias `openweight-*` prime : c'est le nom court et stable qu'Albert
/// documente et sous lequel les clients sont configurés. Les modèles qui n'en
/// ont pas, comme `qwen3-vl-embedding-8b`, retombent sur leur nom le plus
/// court, l'identifiant complet du dépôt d'origine étant le moins parlant.
///
/// Sans cette règle, la liste mêlait trois conventions de nommage : un alias
/// Albert ici, un identifiant normalisé là, selon lequel se trouvait être le
/// plus court.
fn choisir_nom(noms: &[String]) -> usize {
    let stable = noms
        .iter()
        .position(|n| n.starts_with(PREFIXE_ALIAS_STABLE));
    if let Some(rang) = stable {
        return rang;
    }

    noms.iter()
        .enumerate()
        .min_by_key(|(_, n)| (n.len(), (*n).clone()))
        .map(|(rang, _)| rang)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;

//! # Table des fenêtres de contexte des modèles
//!
//! Albert annonce dans `/v1/models` la fenêtre de chaque modèle
//! (`max_context_length`). Le proxy la conserve ici, indexée par identifiant et
//! par alias, pour journaliser le pourcentage de contexte consommé après chaque
//! réponse.
//!
//! La table se remplit une fois au démarrage. Un échec n'est pas fatal, le log
//! d'usage omet alors le pourcentage et une reprise est tentée plus tard depuis
//! le chemin d'une requête de conversation. Ce module ne fait aucun appel
//! réseau : il décide seulement quand une tentative est permise et recueille
//! le résultat de celles que le backend mène.

mod journal;
mod planchers;
mod refus;
#[cfg(test)]
use journal::ecarts;
use journal::{journaliser_rechargement, reaffectes};
pub(super) use refus::{entree_citee, fenetre_citee, max_tokens_cite};

use crate::models::openai::ModelEntry;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Un modèle d'Albert et l'ensemble des noms sous lesquels on peut le viser.
#[derive(Debug, Clone)]
pub(crate) struct ModeleDeclare {
    /// Nom le plus court, celui qu'un utilisateur écrit.
    pub nom: String,
    /// Les autres noms du même modèle, identifiant complet compris.
    pub autres_noms: Vec<String>,
    /// Fenêtre retenue : celle qu'Albert déclare ou celle qu'un refus a
    /// corrigée. Absente quand Albert n'en annonce pas, comme pour l'audio.
    pub fenetre: Option<u32>,
    /// Fenêtre annoncée par Albert, jamais corrigée : la page d'état signale
    /// en rouge l'écart avec celle qui est servie.
    pub declaree: Option<u32>,
    /// Nature déclarée par Albert (`text-generation`, `text-embeddings-inference`,
    /// `automatic-speech-recognition`...), rendue telle quelle par la liste de
    /// secours de `/v1/models`.
    pub model_type: String,
    /// Vrai pour les natures qui conversent. La page d'état atténue les
    /// autres : ils sont connus, mais le proxy ne les sert pas.
    pub conversation: bool,
    /// Vrai pour les modèles qui acceptent une image en entrée. La page d'état
    /// le signale, la capacité ne se devinant pas au nom du modèle.
    pub vision: bool,
    /// Vision tirée de la table du proxy et non déclarée par Albert : la page
    /// d'état la dessine en contour, pour penser à retirer la table.
    pub vision_table: bool,
    /// Vrai pour les modèles dont la doc Albert annonce Reasoning (table du proxy).
    pub raisonnement: bool,
    /// Vrai pour les modèles dont la doc Albert annonce Function calling.
    pub tool_call: bool,
}


/// Délai minimal entre deux tentatives : sans lui, un Albert injoignable
/// ferait interroger `/v1/models` à chaque requête, pour rien.
#[cfg(not(test))]
pub(super) const DELAI_ENTRE_TENTATIVES: Duration = Duration::from_secs(60);

/// En test, la même cadence en plus court : les tests de reprise interrogent
/// un vrai serveur de mock, où l'horloge virtuelle de tokio ne convient pas.
#[cfg(test)]
pub(super) const DELAI_ENTRE_TENTATIVES: Duration = Duration::from_millis(50);

/// Durée de validité d'un chargement : reprend ce qu'aucun refus ne signale,
/// une fenêtre élargie ou un modèle ajouté. Les planchers observés survivent.
const PEREMPTION: Duration = Duration::from_secs(3600);

/// Cadence de la relecture de fond, sans trafic.
#[cfg(not(test))]
pub(super) const RELECTURE_DE_FOND: Duration = PEREMPTION;

/// En test, plus court : même raison que pour `DELAI_ENTRE_TENTATIVES`.
#[cfg(test)]
pub(super) const RELECTURE_DE_FOND: Duration = Duration::from_millis(50);

/// Préfixe des alias courts et stables qu'Albert documente (`openweight-code`,
/// `openweight-small`...). C'est sous ces noms que les clients sont configurés,
/// ce sont donc eux que la page d'état doit nommer.
const PREFIXE_ALIAS_STABLE: &str = "openweight-";

/// Ce qu'un refus de contexte apprend, lu dans son message.
///
/// Les champs optionnels manquent selon le moteur qui a répondu.
#[derive(Debug, Clone, Copy)]
pub(super) struct Refus {
    /// Fenêtre que le modèle oppose.
    pub citee: u32,
    /// Sortie que la requête demandait.
    pub max_tokens: Option<u32>,
    /// Entrée que la requête portait, quand le moteur la donne exactement.
    pub entree: Option<u32>,
}

/// Contenu de la table, sous le verrou.
#[derive(Default)]
struct Etat {
    /// Table `alias|id de modèle -> fenêtre de contexte`.
    table: HashMap<String, u32>,
    /// Les modèles avec tous leurs noms. La table ci-dessus est plate pour
    /// être interrogeable ; celle-ci garde le regroupement, sans quoi la page
    /// montrerait trois lignes pour un modèle.
    modeles: Vec<ModeleDeclare>,
    /// Instant du dernier chargement abouti.
    ///
    /// Distingue "Albert ne déclare pas de fenêtre pour ce modèle" de "la table
    /// n'a jamais été remplie" ; daté, pour que la table périme.
    charge_le: Option<Instant>,
    /// Modèles corrigés depuis le dernier chargement. Un rechargement les
    /// perd : le journal le dit, au lieu de laisser la fenêtre remonter.
    corriges: HashSet<String>,
    /// Plus grand `prompt_tokens` accepté par Albert, par nom canonique.
    ///
    /// Survit au rechargement : Albert a réellement traité cette taille.
    planchers: HashMap<String, u32>,
    /// Instant de la dernière tentative, pour espacer les reprises.
    derniere_tentative: Option<Instant>,
}

impl Etat {
    /// Décide si une tentative de chargement est autorisée et note l'instant de
    /// celle qui est accordée.
    fn reclamer(&mut self, delai: Duration) -> bool {
        let recente = self
            .charge_le
            .is_some_and(|instant| instant.elapsed() < PEREMPTION);
        if recente {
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

    /// Inscrit un modèle déclaré par Albert, sous tous ses noms. Un modèle sans
    /// fenêtre annoncée, comme l'audio, est listé sans entrée dans `table`.
    fn inscrire(&mut self, modele: ModelEntry) {
        let fenetre = modele.max_context_length;
        let mut noms: Vec<String> = modele.aliases.clone();
        noms.push(modele.id.clone());
        if let Some(fenetre) = fenetre {
            for nom in &noms {
                self.table.insert(nom.clone(), fenetre);
            }
        }

        let vision = crate::http::models::est_modele_vision(&modele.model_type, &noms);
        let raisonnement = crate::http::models::est_modele_raisonnement(&noms);  // ← AJOUTER (ligne 156)
        let tool_call = crate::http::models::est_modele_outils(&noms);
        let rang = choisir_nom(&noms);
        let nom = noms.remove(rang);
        self.modeles.push(ModeleDeclare {
            nom,
            autres_noms: noms,
            fenetre,
            declaree: fenetre,
            conversation: crate::http::models::est_modele_conversationnel(&modele.model_type),
            vision,
            vision_table: vision && modele.model_type != "image-text-to-text",
            model_type: modele.model_type,
            raisonnement,
            tool_call,
        });
    }

    /// Rang du modèle qui répond à ce nom, alias compris.
    fn rang(&self, modele: &str) -> Option<usize> {
        self.modeles.iter().position(|declare| {
            declare.nom == modele || declare.autres_noms.iter().any(|nom| nom == modele)
        })
    }

    /// Nom canonique d'un modèle ou le nom demandé si la table l'ignore.
    fn canonique(&self, modele: &str) -> String {
        match self.rang(modele) {
            Some(rang) => self.modeles[rang].nom.clone(),
            None => modele.to_string(),
        }
    }
}

/// Table partagée entre les clones du backend.
///
/// Le verrou n'est jamais tenu à travers un `await` : un `Mutex` standard
/// suffit et un verrou empoisonné vaut absence d'information.
#[derive(Clone, Default)]
pub(super) struct TableFenetres {
    etat: Arc<Mutex<Etat>>,
}

impl TableFenetres {
    /// Autorise une tentative de chargement : refusée si la table est récente
    /// ou si la dernière tentative est trop proche.
    pub(super) fn reclamer_chargement(&self) -> bool {
        let Ok(mut etat) = self.etat.lock() else {
            return false;
        };
        etat.reclamer(DELAI_ENTRE_TENTATIVES)
    }

    /// Remplace la table par les fenêtres annoncées, chaque modèle inscrit
    /// sous son identifiant et sous chacun de ses alias.
    ///
    /// Rend les noms à oublier quand un alias change de modèle amont.
    pub(super) fn remplir(&self, modeles: Vec<ModelEntry>) -> Vec<String> {
        let Ok(mut etat) = self.etat.lock() else {
            return Vec::new();
        };

        // Une liste vide n'est pas une réponse : une passerelle la renvoie en
        // 200 pendant qu'Albert redémarre. La prendre pour un chargement
        // abouti figerait la table vide, sans plus aucune reprise.
        if modeles.is_empty() {
            tracing::warn!("Albert déclare zéro modèle, table de contexte inchangée.");
            return Vec::new();
        }

        etat.table.clear();
        let precedents = std::mem::take(&mut etat.modeles);
        let corriges = std::mem::take(&mut etat.corriges);
        for modele in modeles {
            etat.inscrire(modele);
        }
        etat.modeles
            .sort_by(|a, b| b.fenetre.cmp(&a.fenetre).then(a.nom.cmp(&b.nom)));
        etat.charge_le = Some(Instant::now());

        // Avant `recaler_planchers`, qui ramènerait sur l'alias un plancher
        // encore rangé sous l'identifiant du modèle précédent.
        let mut oublis = Vec::new();
        for change in reaffectes(&precedents, &etat.modeles) {
            tracing::warn!(
                "📊 {} ne désigne plus le même modèle : {} -> {}. \
                 Plancher et efforts appris oubliés.",
                change.alias,
                change.anciens.join(", "),
                change.nouveaux.join(", ")
            );
            oublis.push(change.alias);
            oublis.extend(change.anciens);
        }
        for nom in &oublis {
            etat.planchers.remove(nom);
        }
        etat.recaler_planchers();

        journaliser_rechargement(&precedents, &corriges, &etat.modeles);

        oublis
    }

    /// Périme la table, pour les tests.
    #[cfg(test)]
    pub(super) fn perimer(&self) {
        let mut etat = self.etat.lock().expect("verrou de la table");
        etat.charge_le = Instant::now().checked_sub(PEREMPTION + Duration::from_secs(1));
    }

    /// Vrai dès qu'un chargement a abouti, contrairement à
    /// `reclamer_chargement` qui juge aussi la cadence.
    pub(super) fn chargee(&self) -> bool {
        match self.etat.lock() {
            Ok(etat) => etat.charge_le.is_some(),
            Err(_) => false,
        }
    }

    /// Renvoie la fenêtre connue pour un modèle, identifiant ou alias.
    pub(super) fn fenetre_de(&self, modele: &str) -> Option<u32> {
        let etat = self.etat.lock().ok()?;
        etat.table.get(modele).copied()
    }

    /// Le nom stable d'un modèle, quel que soit l'alias demandé : sans lui,
    /// deux clients visant le même modèle font deux lignes.
    pub(super) fn nom_canonique(&self, modele: &str) -> Option<String> {
        let etat = self.etat.lock().ok()?;
        etat.rang(modele).map(|rang| etat.modeles[rang].nom.clone())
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

/// Choisit le nom sous lequel afficher un modèle.
///
/// L'alias `openweight-*` prime, c'est celui qu'Albert documente ; sinon le
/// nom le plus court, l'identifiant du dépôt d'origine étant le moins parlant.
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

/// Le nom d'un modèle pour tout le proxy : la liste servie aux clients le
/// choisit comme la table, la page d'état et le journal.
pub(crate) fn nom_affiche(modele: &ModelEntry) -> String {
    let mut noms: Vec<String> = modele.aliases.clone();
    noms.push(modele.id.clone());
    let rang = choisir_nom(&noms);
    noms.swap_remove(rang)
}

/// Tous les modèles dans l'ordre de leur création, nom canonique puis alias.
///
/// L'ordre rattache les quotas à leur modèle (`sluicer::plafonds::aligner`),
/// les alias servent au compteur du jour. Garde les modèles sans fenêtre, qui
/// occupent leur rang sans être servis.
pub(super) fn noms_par_creation(modeles: &[ModelEntry]) -> crate::sluicer::NomsModeles {
    let mut ordonnes: Vec<&ModelEntry> = modeles.iter().collect();
    ordonnes.sort_by_key(|modele| modele.created);
    ordonnes
        .into_iter()
        .map(|modele| {
            let mut noms: Vec<String> = modele.aliases.clone();
            noms.push(modele.id.clone());
            let rang = choisir_nom(&noms);
            let canonique = noms.remove(rang);
            (canonique, noms)
        })
        .collect()
}

#[cfg(test)]
mod tests;

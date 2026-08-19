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
mod tests {
    use super::*;

    /// Délai arbitraire, assez long pour qu'aucune tentative consécutive ne
    /// passe pendant l'exécution du test.
    const DELAI_TEST: Duration = Duration::from_secs(60);

    /// Construit un état dont la dernière tentative remonte à `anciennete`.
    fn etat_avec_tentative(anciennete: Duration) -> Etat {
        Etat {
            derniere_tentative: Instant::now().checked_sub(anciennete),
            ..Default::default()
        }
    }

    #[test]
    fn la_premiere_tentative_est_autorisee() {
        let mut etat = Etat::default();
        assert!(etat.reclamer(DELAI_TEST));
        // La tentative accordée doit être notée, sinon le délai ne s'appliquerait
        // jamais et Albert serait interrogé à chaque requête.
        assert!(etat.derniere_tentative.is_some());
    }

    #[test]
    fn une_reprise_trop_rapprochee_est_refusee() {
        let mut etat = Etat::default();
        assert!(etat.reclamer(DELAI_TEST));
        assert!(!etat.reclamer(DELAI_TEST));
    }

    #[test]
    fn une_reprise_est_autorisee_apres_le_delai() {
        let mut etat = etat_avec_tentative(DELAI_TEST + Duration::from_secs(1));
        assert!(etat.reclamer(DELAI_TEST));
    }

    /// Le cas vu sur la page d'état : deux noms d'un même modèle faisaient
    /// deux lignes dans les compteurs.
    #[test]
    fn tous_les_noms_d_un_modele_ramenent_a_son_alias() {
        let fenetres = TableFenetres::default();
        fenetres.remplir(vec![crate::models::openai::ModelEntry {
            id: "qwen3-coder-30b-A3b-instruct".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec![
                "openweight-code".to_string(),
                "Qwen/Qwen3-Coder-30B-A3B-Instruct".to_string(),
            ],
            max_context_length: Some(393216),
        }]);

        for demande in [
            "qwen3-coder-30b-A3b-instruct",
            "Qwen/Qwen3-Coder-30B-A3B-Instruct",
            "openweight-code",
        ] {
            assert_eq!(
                fenetres.nom_canonique(demande).as_deref(),
                Some("openweight-code"),
                "nom demandé : {demande}"
            );
        }

        // Un modèle inconnu de la table n'est pas renommé d'office.
        assert_eq!(fenetres.nom_canonique("modele-inconnu"), None);
    }

    #[test]
    fn l_alias_openweight_prime_sur_les_autres_noms() {
        let noms = vec![
            "qwen3-coder-30b-A3b-instruct".to_string(),
            "openweight-code".to_string(),
            "Qwen/Qwen3-Coder-30B-A3B-Instruct".to_string(),
        ];
        assert_eq!(noms[choisir_nom(&noms)], "openweight-code");
    }

    /// Sans alias `openweight-*`, le nom le plus court reste le plus lisible :
    /// l'identifiant complet porte le dépôt d'origine, qui ne parle à personne.
    #[test]
    fn a_defaut_le_nom_le_plus_court_est_retenu() {
        let noms = vec![
            "Qwen/Qwen3-VL-Embedding-8B".to_string(),
            "qwen3-vl-embedding-8b".to_string(),
        ];
        assert_eq!(noms[choisir_nom(&noms)], "qwen3-vl-embedding-8b");
    }

    /// Cas des modèles sans fenêtre déclarée (audio) : leur absence de la table
    /// est définitive, la recharger n'y changerait rien.
    #[test]
    fn aucune_reprise_une_fois_la_table_chargee() {
        let mut etat = etat_avec_tentative(DELAI_TEST + Duration::from_secs(1));
        etat.chargee = true;
        assert!(!etat.reclamer(DELAI_TEST));
    }

    /// C'est `chargee` qui arrête la reprise périodique de fond : elle doit
    /// rester fausse tant qu'aucun chargement n'a abouti, y compris après une
    /// tentative infructueuse.
    #[test]
    fn chargee_ne_devient_vraie_qu_apres_un_remplissage() {
        let table = TableFenetres::default();
        assert!(!table.chargee());
        assert!(table.reclamer_chargement());
        assert!(!table.chargee());

        // Un Albert qui redémarre derrière une passerelle peut répondre 200
        // avec zéro modèle : ce n'est pas un chargement abouti.
        table.remplir(Vec::new());
        assert!(!table.chargee());

        table.remplir(vec![ModelEntry {
            id: "texte".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec![],
            max_context_length: Some(1024),
        }]);
        assert!(table.chargee());
    }

    /// Une réponse vide ne doit pas non plus effacer une table déjà remplie :
    /// mieux vaut le dernier bon instantané qu'aucune information.
    #[test]
    fn une_liste_vide_ne_vide_pas_la_table() {
        let table = TableFenetres::default();
        table.remplir(vec![ModelEntry {
            id: "texte".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec![],
            max_context_length: Some(1024),
        }]);

        table.remplir(Vec::new());
        assert_eq!(table.fenetre_de("texte"), Some(1024));
    }

    #[test]
    fn les_alias_et_l_identifiant_donnent_la_meme_fenetre() {
        let table = TableFenetres::default();
        table.remplir(vec![ModelEntry {
            id: "qwen3-coder-30b-A3b-instruct".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec!["openweight-code".to_string()],
            max_context_length: Some(393_216),
        }]);

        assert_eq!(
            table.fenetre_de("qwen3-coder-30b-A3b-instruct"),
            Some(393_216)
        );
        assert_eq!(table.fenetre_de("openweight-code"), Some(393_216));
        assert_eq!(table.fenetre_de("inconnu"), None);
    }

    /// Un modèle sans fenêtre annoncée ne doit pas entrer dans la table, mais il
    /// ne doit pas empêcher les autres d'y entrer.
    #[test]
    fn un_modele_sans_fenetre_est_ignore() {
        let table = TableFenetres::default();
        table.remplir(vec![
            ModelEntry {
                id: "audio".to_string(),
                model_type: "automatic-speech-recognition".to_string(),
                aliases: vec![],
                max_context_length: None,
            },
            ModelEntry {
                id: "texte".to_string(),
                model_type: "text-generation".to_string(),
                aliases: vec![],
                max_context_length: Some(1024),
            },
        ]);

        assert_eq!(table.fenetre_de("audio"), None);
        assert_eq!(table.fenetre_de("texte"), Some(1024));
    }

    /// La table est partagée entre les clones du backend : un remplissage fait
    /// par l'un doit être visible par l'autre.
    #[test]
    fn la_table_est_partagee_entre_les_clones() {
        let table = TableFenetres::default();
        let clone = table.clone();
        clone.remplir(vec![ModelEntry {
            id: "m".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec![],
            max_context_length: Some(42),
        }]);

        assert_eq!(table.fenetre_de("m"), Some(42));
    }
}

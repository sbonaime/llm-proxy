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
    /// corrigée.
    pub fenetre: u32,
    /// Fenêtre telle qu'Albert l'annonce dans `/v1/models`, jamais corrigée.
    ///
    /// Garde la trace de l'écart : la page d'état signale en rouge un modèle
    /// dont la fenêtre servie n'est pas celle annoncée.
    pub declaree: u32,
    /// Nature déclarée par Albert (`text-generation`, `text-embeddings-inference`,
    /// `automatic-speech-recognition`...). La page d'état atténue les modèles
    /// qui ne conversent pas : ils sont connus, mais le proxy ne les sert pas.
    pub conversation: bool,
    /// Vrai pour les modèles qui acceptent une image en entrée. La page d'état
    /// le signale, la capacité ne se devinant pas au nom du modèle.
    pub vision: bool,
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

/// Durée de validité d'un chargement abouti.
///
/// Reprend ce qu'aucun refus ne signale, une fenêtre élargie ou un modèle
/// ajouté. Efface les rabattements, réappris au prochain refus. Les planchers
/// observés, eux, survivent.
const PEREMPTION: Duration = Duration::from_secs(3600);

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
    /// Les modèles tels qu'Albert les déclare, un par entrée, avec tous leurs
    /// noms. La table ci-dessus est plate pour être interrogeable par n'importe
    /// lequel de ces noms ; cette liste-ci garde le regroupement, sans quoi la
    /// page d'état montrerait trois lignes pour un seul modèle.
    modeles: Vec<ModeleDeclare>,
    /// Instant du dernier chargement abouti, `None` tant qu'aucun n'a abouti.
    ///
    /// Sert à distinguer deux situations que la seule table ne permet pas de
    /// départager : un modèle absent parce qu'Albert ne lui déclare pas de
    /// fenêtre (cas des modèles audio) et un modèle absent parce que la table
    /// n'a jamais pu être remplie. Seul le second cas justifie une nouvelle
    /// tentative.
    ///
    /// Datée, et non un simple booléen, pour que la table périme : voir
    /// [`PEREMPTION`].
    charge_le: Option<Instant>,
    /// Modèles dont la fenêtre a été corrigée depuis le dernier chargement.
    ///
    /// Un rechargement les perd : la liste sert à le dire dans le journal, au
    /// lieu de laisser la fenêtre remonter en silence.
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
        let fraiche = self
            .charge_le
            .is_some_and(|instant| instant.elapsed() < PEREMPTION);
        if fraiche {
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

    /// Écrit une fenêtre sous tous les noms du modèle et rend son nom canonique.
    ///
    /// L'écrire sous le seul nom demandé laisserait le pourcentage dépendre de
    /// l'alias que le client a écrit.
    fn ecrire_fenetre(&mut self, modele: &str, fenetre: u32) -> String {
        let (canonique, noms) = match self.rang(modele).map(|rang| &mut self.modeles[rang]) {
            Some(declare) => {
                declare.fenetre = fenetre;
                let mut noms = declare.autres_noms.clone();
                noms.push(declare.nom.clone());
                (declare.nom.clone(), noms)
            }
            // Modèle absent de la table : la valeur vaut mieux que rien, même
            // sans les alias pour l'accompagner.
            None => (modele.to_string(), vec![modele.to_string()]),
        };
        for nom in noms {
            self.table.insert(nom, fenetre);
        }

        // La page d'état va de la plus grande fenêtre à la plus petite : une
        // écriture peut déplacer la ligne.
        self.modeles
            .sort_by(|a, b| b.fenetre.cmp(&a.fenetre).then(a.nom.cmp(&b.nom)));
        canonique
    }
}

/// Table partagée entre les clones du backend.
///
/// Le verrou n'est jamais tenu à travers un `await` : chaque méthode le prend et
/// le relâche, l'appel réseau restant à la charge de l'appelant. Un `Mutex` de
/// la bibliothèque standard suffit donc et un verrou empoisonné est traité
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
        let precedents = std::mem::take(&mut etat.modeles);
        let corriges = std::mem::take(&mut etat.corriges);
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
                    declaree: fenetre,
                    conversation: crate::http::models::est_modele_conversationnel(
                        &modele.model_type,
                    ),
                    vision: crate::http::models::est_modele_vision(&modele.model_type),
                });
            }
        }
        etat.modeles
            .sort_by(|a, b| b.fenetre.cmp(&a.fenetre).then(a.nom.cmp(&b.nom)));
        etat.charge_le = Some(Instant::now());

        // Un plancher appris table vide porte le nom que le client avait écrit.
        // Le recaler, sinon `corriger` ne le retrouve pas.
        let orphelins = std::mem::take(&mut etat.planchers);
        for (nom, plancher) in orphelins {
            let canonique = etat.canonique(&nom);
            let retenu = etat
                .planchers
                .get(&canonique)
                .copied()
                .unwrap_or(0)
                .max(plancher);
            etat.planchers.insert(canonique, retenu);
        }

        journaliser_rechargement(&precedents, &corriges, &etat.modeles);
    }

    /// Vrai dès qu'un chargement a abouti.
    ///
    /// Distinct de `reclamer_chargement`, qui refuse aussi une tentative encore
    /// trop récente : seul cet accesseur dit si la table tient l'information.
    pub(super) fn chargee(&self) -> bool {
        match self.etat.lock() {
            Ok(etat) => etat.charge_le.is_some(),
            Err(_) => false,
        }
    }

    /// Note un compte de jetons qu'Albert vient d'accepter.
    ///
    /// Relève la fenêtre si elle est plus étroite : sinon l'occupation
    /// dépasserait 100 % et un rabattement trop bas ne se rouvrirait jamais.
    ///
    /// Rend `true` si la fenêtre a été relevée.
    pub(super) fn observer(&self, modele: &str, prompt_tokens: u32) -> bool {
        let Ok(mut etat) = self.etat.lock() else {
            return false;
        };

        let canonique = etat.canonique(modele);
        let plancher = etat.planchers.get(&canonique).copied().unwrap_or(0);
        if prompt_tokens > plancher {
            etat.planchers.insert(canonique, prompt_tokens);
        }

        match etat.table.get(modele).copied() {
            Some(fenetre) if fenetre < prompt_tokens => {
                etat.ecrire_fenetre(modele, prompt_tokens);
                true
            }
            _ => false,
        }
    }

    /// Fixe la fenêtre d'un modèle après un refus de contexte.
    ///
    /// Le plancher observé prime sur la valeur citée : `openweight-code` citait
    /// 262 144 et servait 126 098. Exception : un refus que l'entrée plus la
    /// sortie demandée expliquent ne change rien, un modèle honnête refuserait
    /// aussi. `deepseek-v4-flash` (cité 131 072, servi 109 000) n'est donc plus
    /// appris.
    ///
    /// Rend la valeur retenue si la table a changé, `None` sinon.
    pub(super) fn corriger(&self, modele: &str, refus: Refus) -> Option<u32> {
        let Ok(mut etat) = self.etat.lock() else {
            return None;
        };

        let citee = refus.citee;
        let canonique = etat.canonique(modele);
        let plancher = etat.planchers.get(&canonique).copied();
        let fenetre = match (plancher, refus.max_tokens) {
            // Refus explicable par la sortie demandée : rien à apprendre.
            // Au-dessus de la valeur citée, c'est la citation qui est fausse.
            // Sans entrée citée, le plancher en tient lieu et sous-estime.
            (Some(plancher), Some(sortie))
                if plancher <= citee
                    && refus.entree.unwrap_or(plancher).saturating_add(sortie) > citee =>
            {
                return None;
            }
            // Le minimum des deux : un alias réaffecté à un modèle plus petit
            // garderait sinon l'ancien plancher.
            (Some(plancher), Some(_)) => plancher.min(citee),
            // Sans max_tokens lisible, le refus ne se juge pas.
            _ => citee,
        };

        if etat.table.get(modele) == Some(&fenetre) {
            return None;
        }

        let canonique = etat.ecrire_fenetre(modele, fenetre);
        etat.corriges.insert(canonique);
        Some(fenetre)
    }

    /// Renvoie la fenêtre connue pour un modèle, identifiant ou alias.
    pub(super) fn fenetre_de(&self, modele: &str) -> Option<u32> {
        let etat = self.etat.lock().ok()?;
        etat.table.get(modele).copied()
    }

    /// Renvoie le nom stable d'un modèle, quel que soit le nom demandé.
    ///
    /// Un client peut viser `qwen3-coder-30b-A3b-instruct` pendant qu'un autre
    /// vise `openweight-code` : c'est le même modèle et sans cette résolution
    /// les compteurs en font deux lignes.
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

/// Dit dans le journal ce qu'un chargement change par rapport au précédent.
///
/// Un rechargement qui ne dit rien laisserait une fenêtre bouger en silence,
/// alors que c'est justement ce que la péremption sert à rattraper.
fn journaliser_rechargement(
    avant: &[ModeleDeclare],
    corriges: &HashSet<String>,
    apres: &[ModeleDeclare],
) {
    if avant.is_empty() {
        tracing::info!(
            "📊 Fenêtres de contexte chargées ({} modèle(s))",
            apres.len()
        );
        return;
    }

    for (alerte, ligne) in ecarts(avant, corriges, apres) {
        if alerte {
            tracing::warn!("{}", ligne);
        } else {
            tracing::info!("{}", ligne);
        }
    }

    tracing::info!(
        "📊 Fenêtres de contexte revalidées ({} modèle(s))",
        apres.len()
    );
}

/// Les changements entre deux chargements, un par ligne, `true` en tête pour
/// ceux qui méritent une alerte.
fn ecarts(
    avant: &[ModeleDeclare],
    corriges: &HashSet<String>,
    apres: &[ModeleDeclare],
) -> Vec<(bool, String)> {
    let mut lignes = Vec::new();

    for modele in apres {
        match avant.iter().find(|ancien| ancien.nom == modele.nom) {
            None => lignes.push((
                false,
                format!(
                    "📊 Modèle apparu : {} ({} tokens)",
                    modele.nom, modele.fenetre
                ),
            )),
            Some(ancien) if ancien.fenetre == modele.fenetre => {}
            // Une correction perdue fait remonter la fenêtre à une valeur
            // qu'Albert a déjà refusée : c'est le seul écart qui alerte.
            Some(ancien) if corriges.contains(&modele.nom) => lignes.push((
                true,
                format!(
                    "📊 Correction de {} oubliée au rechargement : {} -> {} tokens, \
                     réapprise au prochain refus d'Albert.",
                    modele.nom, ancien.fenetre, modele.fenetre
                ),
            )),
            Some(ancien) => lignes.push((
                false,
                format!(
                    "📊 Fenêtre de {} : {} -> {} tokens",
                    modele.nom, ancien.fenetre, modele.fenetre
                ),
            )),
        }
    }

    for ancien in avant {
        if !apres.iter().any(|modele| modele.nom == ancien.nom) {
            lignes.push((false, format!("📊 Modèle disparu : {}", ancien.nom)));
        }
    }

    lignes
}

/// Amorce du refus d'Albert qui précède la vraie fenêtre du modèle.
///
/// Le libellé varie d'un modèle à l'autre, relevé le 2026-08-22 en sondant les
/// cinq modèles de conversation : "maximum context length is 16384 tokens" et
/// "context length is only 128000 tokens". Un troisième existe, sur
/// `openweight-large`, qui ne cite aucune fenêtre : "max_tokens must be at
/// least 1, got -3830". Il n'est pas rattrapable ici, la valeur ne s'y
/// déduirait que par soustraction.
const AMORCE_FENETRE_REFUSEE: &str = "context length is ";

/// Extrait la fenêtre réellement servie, citée par Albert dans un refus.
///
/// Albert peut déclarer dans `/v1/models` une fenêtre plus large que celle que
/// le modèle sert : constaté le 2026-08-22 sur `deepseek-v4-flash`, déclaré à
/// 524288 et refusant au-delà de 131072. Le refus est alors la seule source
/// exacte. Sans cette lecture, le pourcentage de contexte reste calculé sur la
/// valeur déclarée, l'alerte à 85 % ne part jamais et le client bute sur le
/// refus sans avertissement.
///
/// Ne sert plus qu'à reconnaître un refus de contexte. Sans lui, un 429 ou un
/// 500 rabattrait la fenêtre.
/// Amorce et suite qui encadrent le `max_tokens` de la requête refusée.
///
/// Présentes dans les deux libellés qui citent une fenêtre.
const AMORCE_SORTIE_DEMANDEE: &str = "requested ";
const SUITE_SORTIE_DEMANDEE: &str = " output tokens";

/// Amorce et suite qui encadrent la taille d'entrée réellement envoyée.
const AMORCE_ENTREE_ENVOYEE: &str = "You passed ";
const SUITE_ENTREE_ENVOYEE: &str = " input tokens";

/// Extrait la taille d'entrée que la requête refusée portait.
///
/// Ne lit que le libellé Mistral, "You passed 139117 input tokens". Ne jamais y
/// ajouter le libellé vLLM, "at least N input tokens" : ce N est une borne
/// calculée, pas une mesure et tout refus paraîtrait alors explicable.
pub(super) fn entree_citee(erreur: &str) -> Option<u32> {
    let reste = erreur.split_once(AMORCE_ENTREE_ENVOYEE)?.1;
    let nombre = reste.split_once(SUITE_ENTREE_ENVOYEE)?.0;
    nombre.trim().parse().ok()
}

/// Extrait le `max_tokens` que la requête refusée demandait.
///
/// Sert à reconnaître un refus qu'un modèle honnête aurait opposé aussi.
pub(super) fn max_tokens_cite(erreur: &str) -> Option<u32> {
    let reste = erreur.split_once(AMORCE_SORTIE_DEMANDEE)?.1;
    let nombre = reste.split_once(SUITE_SORTIE_DEMANDEE)?.0;
    nombre.trim().parse().ok()
}

pub(super) fn fenetre_citee(erreur: &str) -> Option<u32> {
    let reste = erreur.split_once(AMORCE_FENETRE_REFUSEE)?.1;
    // "is 16384" ou "is only 128000" : un qualificatif peut s'intercaler. La
    // ponctuation arrête le saut, donc un libellé sans nombre ne rend rien.
    let chiffres: String = reste
        .trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == ' ')
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    chiffres.parse().ok().filter(|&fenetre| fenetre > 0)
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

/// Tous les modèles dans l'ordre de leur création, nom canonique puis alias.
///
/// L'ordre rattache les quotas du compte à leur modèle, voir
/// `sluicer::plafonds::aligner` ; les alias servent au compteur du jour, qui
/// reçoit d'Albert des identifiants complets. Garde les modèles sans fenêtre,
/// whisper ou les embeddings : ils occupent leur rang sans être servis. Tri
/// stable, pour deux modèles créés dans la même seconde.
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

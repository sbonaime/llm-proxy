//! # Compteurs d'activité du proxy
//!
//! Agrège ce que les journaux disent déjà appel par appel, pour que la page
//! d'état le montre d'un coup d'oeil. Six familles :
//!
//! - la consommation par modèle ([`modeles`]) ;
//! - les corrections appliquées, par type, qui disent si un correcteur sert
//!   encore ;
//! - les refus 429, par type de limite, un TPM et un TPD n'appelant pas la
//!   même conduite ;
//! - les erreurs renvoyées au client, par statut ;
//! - les requêtes, par endpoint ;
//! - ce que la traduction renonce à transmettre.
//!
//! Les cumuls survivent au redémarrage quand `etat.json` est tenu
//! (voir `crate::persistance`) ; les fenêtres d'une minute repartent de zéro.
//!
//! Verrou comme dans `ThrottleState` : `std::sync::Mutex`, jamais tenu à
//! travers un `await`, empoisonnement traité comme une absence de mesure.

pub mod compteurs;
pub mod disponibilite;
mod instantane;
pub mod modeles;

pub use instantane::Instantane;

use compteurs::Compteurs;
use disponibilite::{heure_courante, maintenant_unix, Disponibilite};
use modeles::{AppelAlbert, Issue, Pastille, StatsModele};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Pastilles gardées par modèle dans le ruban de la page d'état.
const RUBAN_MAX: usize = 50;

/// Longueur maximale retenue d'un `User-Agent`, en caractères.
pub const LONGUEUR_CLIENT_MAX: usize = 60;

/// Nombre maximal de clients distincts suivis. Le `User-Agent` vient de
/// l'appelant : ce plafond évite que la table enfle sans fin.
const CLIENTS_MAX: usize = 32;

/// Étiquette des appels dont le client n'est pas identifiable.
pub const CLIENT_INCONNU: &str = "inconnu";

/// Étiquette collective au-delà de [`CLIENTS_MAX`] clients distincts.
const CLIENT_AUTRES: &str = "autres";

/// Normalise un `User-Agent` en étiquette de client.
///
/// Ne garde que le premier jeton, produit et version (`Charm-Crush/0.88.0`,
/// `claude-cli/1.2.3`) : la suite décrit la plateforme et disperse les lignes.
pub fn client_depuis_user_agent(user_agent: Option<&str>) -> String {
    let Some(brut) = user_agent else {
        return CLIENT_INCONNU.to_string();
    };
    let premier = brut.split_whitespace().next().unwrap_or("");
    if premier.is_empty() {
        return CLIENT_INCONNU.to_string();
    }
    premier.chars().take(LONGUEUR_CLIENT_MAX).collect()
}

/// Clé sous laquelle ranger un client, plafond compris.
///
/// Au-delà de [`CLIENTS_MAX`], les nouveaux venus sont regroupés sous
/// [`CLIENT_AUTRES`] plutôt qu'ignorés. Appels et corrections passent par ici
/// tous les deux, pour être rangés sous la même clé.
fn cle_client(clients: &HashMap<String, StatsModele>, client: &str) -> String {
    if clients.len() >= CLIENTS_MAX && !clients.contains_key(client) {
        CLIENT_AUTRES.to_string()
    } else {
        client.to_string()
    }
}

/// Compteurs partagés par toutes les requêtes.
#[derive(Clone)]
pub struct Metriques {
    demarrage: Instant,
    etat: Arc<Mutex<Etat>>,
    /// Posé une fois au démarrage si les cumuls sont conservés.
    historique: Arc<OnceLock<Historique>>,
}

/// D'où partent les cumuls quand ils survivent au redémarrage.
struct Historique {
    /// Date de création de `etat.json`, en RFC 3339.
    compte_depuis: String,
    /// Temps de fonctionnement cumulé par les processus précédents.
    anterieur: Duration,
}

/// Les cumuls, tels que `etat.json` les conserve.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Etat {
    modeles: HashMap<String, StatsModele>,
    /// Mêmes appels, rangés par client plutôt que par modèle.
    clients: HashMap<String, StatsModele>,
    corrections: Compteurs,
    refus_429: Compteurs,
    erreurs_client: Compteurs,
    endpoints: Compteurs,
    /// Erreurs renvoyées avec `x-should-retry: false`, donc les abandons.
    reprises_coupees: u64,
    /// Requêtes préparées pour Albert, abouties ou non.
    ///
    /// Dénominateur du taux de correction. Le compte des appels aboutis, tenu
    /// par modèle, ne convient pas : les corrections de requête s'appliquent
    /// avant l'envoi, y compris à celles qu'Albert refusera ensuite et le taux
    /// dépassait alors 100 %.
    requetes_traitees: u64,

    /// Ce que la traduction Anthropic vers OpenAI a renoncé à transmettre.
    pertes_traduction: Compteurs,
    /// Motifs d'arrêt renvoyés au client (`end_turn`, `tool_use`, `max_tokens`).
    stop_reasons: Compteurs,
    /// Passes de traduction effectuées et celles qui n'ont rien perdu.
    passes_traduction: u64,
    passes_sans_perte: u64,
    /// Messages avant et après traduction, cumulés : leur rapport mesure ce que
    /// la traduction ajoute au contexte de chaque requête.
    messages_entrants: u64,
    messages_sortants: u64,
    /// Énergie et gaz à effet de serre cumulés, tels qu'Albert les rend appel
    /// par appel. Le compte d'appels renseignés va avec : tous ne portent pas
    /// d'empreinte et un cumul sans son assiette ne se lit pas.
    empreinte_kwh: f64,
    empreinte_kgco2: f64,
    appels_avec_empreinte: u64,

    /// Embeddings et rerank servis du cache et les jetons qu'ils auraient
    /// coûtés. `default` : un `etat.json` d'avant le cache se relit.
    #[serde(default)]
    cache_appels: u64,
    #[serde(default)]
    cache_jetons: u64,

    /// Disponibilité observée heure par heure, par modèle. Seule série
    /// temporelle du proxy : le reste ne connaît que les cumuls et la minute
    /// glissante. `default` : un `etat.json` d'avant s'y relit.
    #[serde(default)]
    disponibilite: HashMap<String, Disponibilite>,

    /// Derniers échanges de chaque modèle, le plus ancien en tête.
    #[serde(skip)]
    rubans: HashMap<String, VecDeque<Pastille>>,
}

impl Etat {
    /// Ajoute une pastille au ruban du modèle, la plus ancienne sortant.
    fn noter_issue(&mut self, modele: &str, issue: Issue) {
        let ruban = self.rubans.entry(modele.to_string()).or_default();
        ruban.push_back(Pastille {
            issue,
            unix: maintenant_unix(),
        });
        while ruban.len() > RUBAN_MAX {
            ruban.pop_front();
        }
    }
}

impl Metriques {
    pub fn new() -> Self {
        Metriques {
            demarrage: Instant::now(),
            etat: Arc::new(Mutex::new(Etat::default())),
            historique: Arc::new(OnceLock::new()),
        }
    }

    /// Durée écoulée depuis le démarrage du proxy.
    pub fn duree_fonctionnement(&self) -> Duration {
        self.demarrage.elapsed()
    }

    /// Temps de fonctionnement sur lequel portent les cumuls, processus
    /// précédents compris.
    pub fn fonctionnement_cumule(&self) -> Duration {
        let anterieur = self
            .historique
            .get()
            .map_or(Duration::ZERO, |h| h.anterieur);
        anterieur + self.duree_fonctionnement()
    }

    /// Date de début des cumuls, absente sans `etat.json`.
    pub fn compte_depuis(&self) -> Option<&str> {
        self.historique.get().map(|h| h.compte_depuis.as_str())
    }

    /// Copie des cumuls, pour `etat.json`.
    pub(crate) fn sauvegarde(&self) -> Option<Etat> {
        self.etat.lock().ok().map(|etat| etat.clone())
    }

    /// Reprend les cumuls lus au démarrage et date leur début.
    pub(crate) fn reprendre(&self, lu: Etat, compte_depuis: String, anterieur: Duration) {
        if let Ok(mut etat) = self.etat.lock() {
            *etat = lu;
        }
        let _ = self.historique.set(Historique {
            compte_depuis,
            anterieur,
        });
    }

    /// Enregistre un appel abouti à Albert.
    ///
    /// Appelé au même endroit que la ligne de journal d'usage : les deux
    /// décrivent le même évènement et ne peuvent donc pas diverger.
    pub fn enregistrer_appel(&self, appel: AppelAlbert) {
        self.modifier(|etat, maintenant| {
            etat.modeles
                .entry(appel.modele.to_string())
                .or_default()
                .enregistrer(&appel, maintenant);

            let heure = heure_courante();
            let dispo = etat
                .disponibilite
                .entry(appel.modele.to_string())
                .or_default();
            dispo.noter_abouti(heure);
            dispo.noter_duree(heure, appel.duree.as_millis() as u64);
            etat.noter_issue(appel.modele, Issue::Abouti);

            let cle = cle_client(&etat.clients, appel.client);
            etat.clients
                .entry(cle)
                .or_default()
                .enregistrer(&appel, maintenant);
        });
    }

    /// Note qu'un modèle a rendu une réponse portant des appels d'outils.
    ///
    /// Séparée de [`Self::enregistrer_appel`] : l'outil se constate après le
    /// pipeline de correction, une fois la réponse comptée.
    pub fn enregistrer_outils(&self, modele: &str) {
        self.modifier(|etat, _| {
            etat.modeles
                .entry(modele.to_string())
                .or_default()
                .enregistrer_outils();
        });
    }

    /// Cumule l'empreinte d'un appel, telle qu'Albert la rend.
    ///
    /// Séparée de [`Self::enregistrer_appel`] : le cumul est global là où le
    /// reste se range par modèle et tous les appels ne portent pas la mesure.
    pub fn enregistrer_empreinte(&self, kwh: f64, kgco2: f64) {
        self.modifier(|etat, _| {
            etat.empreinte_kwh += kwh;
            etat.empreinte_kgco2 += kgco2;
            etat.appels_avec_empreinte += 1;
        });
    }

    /// Note les corrections appliquées à une requête ou à une réponse.
    ///
    /// Les étiquettes sont des chaînes statiques nommant le type de correction,
    /// pas le nombre d'éléments corrigés : ce qui intéresse est la proportion
    /// d'échanges ayant demandé une réparation.
    ///
    /// Le client est retenu en plus du type : un agent qui n'appelle pas
    /// d'outils traverse le pipeline sans rien déclencher et la page doit
    /// pouvoir le dire à qui branche le sien en direct sans incident.
    pub fn enregistrer_corrections(&self, client: &str, etiquettes: &[&'static str]) {
        if etiquettes.is_empty() {
            return;
        }
        self.modifier(|etat, _| {
            for etiquette in etiquettes {
                etat.corrections.incrementer(etiquette);
            }
            let cle = cle_client(&etat.clients, client);
            etat.clients
                .entry(cle)
                .or_default()
                .enregistrer_corrections(etiquettes.len() as u64);
        });
    }

    /// Note une requête préparée pour Albert, aboutie ou non.
    ///
    /// Appelée une fois par requête sortante, au moment où les corrections de
    /// requête viennent d'être appliquées : c'est le dénominateur qui leur
    /// correspond.
    pub fn enregistrer_requete_traitee(&self) {
        self.modifier(|etat, _| etat.requetes_traitees += 1);
    }

    /// Requêtes préparées pour Albert jusqu'ici : la page d'état y voit s'il y a
    /// eu du trafic.
    pub fn requetes_traitees(&self) -> u64 {
        self.etat.lock().map_or(0, |etat| etat.requetes_traitees)
    }

    /// Note un 429 d'Albert, sous le libellé de sa limite (TPM, TPD...).
    pub fn enregistrer_refus_429(&self, limite: &str) {
        self.modifier(|etat, _| etat.refus_429.incrementer(limite));
    }

    /// Note qu'une requête est tombée sur une panne d'Albert, pour la
    /// disponibilité du modèle visé.
    ///
    /// Une fois par requête, au premier 502 ou 503 : les tours de reprise qui
    /// suivent décrivent la même requête contrariée et un quart d'heure de
    /// panne aurait pesé plus lourd que la journée entière.
    pub fn enregistrer_requete_en_panne(&self, modele: &str) {
        self.modifier(|etat, _| {
            etat.disponibilite
                .entry(modele.to_string())
                .or_default()
                .noter_panne(heure_courante());
            etat.noter_issue(modele, Issue::Panne);
        });
    }

    /// Note qu'une requête a été refusée en 429, une fois par requête elle
    /// aussi.
    ///
    /// Distincte de [`Self::enregistrer_refus_429`], qui compte chaque refus
    /// par type de limite : ici c'est la requête gênée qui intéresse et le
    /// modèle qu'elle visait.
    pub fn enregistrer_requete_refusee(&self, modele: &str) {
        self.modifier(|etat, _| {
            etat.disponibilite
                .entry(modele.to_string())
                .or_default()
                .noter_refus(heure_courante());
            etat.noter_issue(modele, Issue::Refus);
        });
    }

    /// Note un flux interrompu en cours de réponse, pour le ruban.
    pub fn enregistrer_flux_coupe(&self, modele: &str) {
        self.modifier(|etat, _| etat.noter_issue(modele, Issue::Coupe));
    }

    /// Note une erreur renvoyée au client, sous son statut HTTP.
    ///
    /// `reprise_coupee` distingue les échecs que le proxy a tranchés, ceux qui
    /// partent avec `x-should-retry: false`.
    pub fn enregistrer_erreur_client(&self, statut: u16, reprise_coupee: bool) {
        self.modifier(|etat, _| {
            etat.erreurs_client.incrementer(&statut.to_string());
            if reprise_coupee {
                etat.reprises_coupees += 1;
            }
        });
    }

    /// Note une passe de traduction et ce qu'elle a laissé de côté.
    ///
    /// Une passe est un sens de traduction, requête ou réponse : une requête
    /// `/v1/messages` menée à terme en produit donc deux. Compter les passes
    /// plutôt que les requêtes permet d'enregistrer le sens aller même quand
    /// Albert échoue ensuite, sans quoi les pertes de la requête seraient
    /// perdues avec elle.
    pub fn enregistrer_traduction(&self, pertes: &[&'static str]) {
        self.modifier(|etat, _| {
            etat.passes_traduction += 1;
            if pertes.is_empty() {
                etat.passes_sans_perte += 1;
            }
            for perte in pertes {
                etat.pertes_traduction.incrementer(perte);
            }
        });
    }

    /// Note l'expansion du nombre de messages sur une requête traduite.
    pub fn enregistrer_expansion(&self, entrants: u64, sortants: u64) {
        self.modifier(|etat, _| {
            etat.messages_entrants += entrants;
            etat.messages_sortants += sortants;
        });
    }

    /// Note le motif d'arrêt renvoyé au client.
    ///
    /// Une part notable de `max_tokens` signale des réponses tronquées, ce qui
    /// explique bien des comportements erratiques en session agentique.
    pub fn enregistrer_stop_reason(&self, motif: &str) {
        self.modifier(|etat, _| etat.stop_reasons.incrementer(motif));
    }

    /// Note un appel servi du cache, avec les jetons de l'appel d'origine.
    pub fn enregistrer_cache(&self, jetons: u32) {
        self.modifier(|etat, _| {
            etat.cache_appels += 1;
            etat.cache_jetons += u64::from(jetons);
        });
    }

    /// Note une requête reçue sur un endpoint.
    pub fn enregistrer_endpoint(&self, endpoint: &'static str) {
        self.modifier(|etat, _| etat.endpoints.incrementer(endpoint));
    }
}

impl Metriques {
    /// Applique une modification sous le verrou, en ignorant l'empoisonnement.
    fn modifier<F>(&self, modification: F)
    where
        F: FnOnce(&mut Etat, Instant),
    {
        if let Ok(mut etat) = self.etat.lock() {
            modification(&mut etat, Instant::now());
        }
    }
}

impl Default for Metriques {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;

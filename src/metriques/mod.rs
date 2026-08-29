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
//! Tout repart de zéro au démarrage : ces compteurs décrivent le processus
//! courant, pas un historique, qui relève de l'export OTLP.
//!
//! Verrou comme dans `ThrottleState` : `std::sync::Mutex`, jamais tenu à
//! travers un `await`, empoisonnement traité comme une absence de mesure.

pub mod compteurs;
mod instantane;
pub mod modeles;

pub use instantane::Instantane;

use compteurs::Compteurs;
use modeles::{AppelAlbert, StatsModele};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
}

#[derive(Default)]
struct Etat {
    modeles: HashMap<String, StatsModele>,
    /// Mêmes appels, rangés par client plutôt que par modèle.
    clients: HashMap<String, StatsModele>,
    corrections: Compteurs,
    refus_429: Compteurs,
    erreurs_client: Compteurs,
    endpoints: Compteurs,
    /// Erreurs renvoyées avec `x-should-retry: false`, donc les abandons.
    reprises_coupees: u64,
    /// Requêtes retenues devant une fenêtre TPM pleine, et le temps cumulé.
    /// L'envers des 429 : ce que le portillon a évité ne se voit nulle part
    /// ailleurs, la carte reste vide alors que le proxy a travaillé.
    attentes_tpm: u64,
    attente_tpm_totale_ms: u64,
    /// Requêtes préparées pour Albert, abouties ou non.
    ///
    /// Dénominateur du taux de correction. Le compte des appels aboutis, tenu
    /// par modèle, ne convient pas : les corrections de requête s'appliquent
    /// avant l'envoi, y compris à celles qu'Albert refusera ensuite, et le taux
    /// dépassait alors 100 %.
    requetes_traitees: u64,

    /// Ce que la traduction Anthropic vers OpenAI a renoncé à transmettre.
    pertes_traduction: Compteurs,
    /// Motifs d'arrêt renvoyés au client (`end_turn`, `tool_use`, `max_tokens`).
    stop_reasons: Compteurs,
    /// Passes de traduction effectuées, et celles qui n'ont rien perdu.
    passes_traduction: u64,
    passes_sans_perte: u64,
    /// Messages avant et après traduction, cumulés : leur rapport mesure ce que
    /// la traduction ajoute au contexte de chaque requête.
    messages_entrants: u64,
    messages_sortants: u64,
    /// Énergie et gaz à effet de serre cumulés, tels qu'Albert les rend appel
    /// par appel. Le compte d'appels renseignés va avec : tous ne portent pas
    /// d'empreinte, et un cumul sans son assiette ne se lit pas.
    empreinte_kwh: f64,
    empreinte_kgco2: f64,
    appels_avec_empreinte: u64,
}

impl Metriques {
    pub fn new() -> Self {
        Metriques {
            demarrage: Instant::now(),
            etat: Arc::new(Mutex::new(Etat::default())),
        }
    }

    /// Durée écoulée depuis le démarrage du proxy.
    pub fn duree_fonctionnement(&self) -> Duration {
        self.demarrage.elapsed()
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
    /// reste se range par modèle, et tous les appels ne portent pas la mesure.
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
    /// d'outils traverse le pipeline sans rien déclencher, et la page doit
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

    /// Note un 429 d'Albert, sous le libellé de sa limite (TPM, TPD...).
    pub fn enregistrer_refus_429(&self, limite: &str) {
        self.modifier(|etat, _| etat.refus_429.incrementer(limite));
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

    /// Note une requête retenue devant une fenêtre TPM pleine.
    pub fn enregistrer_attente_tpm(&self, attente: Duration) {
        self.modifier(|etat, _| {
            etat.attentes_tpm += 1;
            etat.attente_tpm_totale_ms += attente.as_millis() as u64;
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

    /// Note une requête reçue sur un endpoint.
    pub fn enregistrer_endpoint(&self, endpoint: &'static str) {
        self.modifier(|etat, _| etat.endpoints.incrementer(endpoint));
    }

    /// Temps à attendre avant d'appeler `modele`, pour rester sous `limite`
    /// jetons d'entrée par minute. `None` s'il reste de la place.
    ///
    /// Les requêtes déjà parties mais pas encore comptées entrent dans le
    /// calcul, via [`Metriques::reserver_tpm`].
    pub fn attente_tpm(&self, modele: &str, limite: u64) -> Option<Duration> {
        let mut etat = self.etat.lock().ok()?;
        etat.modeles
            .get_mut(modele)?
            .attente_sous_limite(limite, Instant::now())
    }

    /// Temps à attendre avant d'appeler `modele`, pour rester sous `limite`
    /// requêtes par minute. `None` s'il reste de la place.
    pub fn attente_rpm(&self, modele: &str, limite: u64) -> Option<Duration> {
        let mut etat = self.etat.lock().ok()?;
        etat.modeles
            .get_mut(modele)?
            .attente_sous_limite_requetes(limite, Instant::now())
    }

    /// Prend la place d'une requête qui part, sur une estimation en jetons.
    ///
    /// La place est rendue quand le garde tombe, quel que soit le chemin de
    /// sortie : réponse, erreur réseau, ou abandon du client en cours de flux.
    pub fn reserver_tpm(&self, modele: &str, jetons_estimes: u32) -> ReservationTpm {
        let id = PROCHAINE_RESERVATION.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut etat) = self.etat.lock() {
            etat.modeles
                .entry(modele.to_string())
                .or_default()
                .reserver(jetons_estimes, id, Instant::now());
        }
        ReservationTpm {
            metriques: self.clone(),
            modele: modele.to_string(),
            id,
        }
    }
}

/// Compteur des identifiants de réservation, unique au processus.
static PROCHAINE_RESERVATION: AtomicU64 = AtomicU64::new(0);

/// Place tenue dans la fenêtre TPM d'un modèle, rendue à la destruction.
///
/// Le garde existe pour cette raison seule : une requête sort par la réponse,
/// par une erreur réseau ou par l'abandon du client, et oublier un de ces
/// chemins laisserait la place prise pendant une minute.
pub struct ReservationTpm {
    metriques: Metriques,
    modele: String,
    id: u64,
}

impl Drop for ReservationTpm {
    fn drop(&mut self) {
        if let Ok(mut etat) = self.metriques.etat.lock() {
            if let Some(stats) = etat.modeles.get_mut(&self.modele) {
                stats.liberer(self.id);
            }
        }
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

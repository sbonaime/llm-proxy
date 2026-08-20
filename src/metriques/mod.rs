//! # Compteurs d'activité du proxy
//!
//! Agrège ce que les journaux disent déjà appel par appel, pour que la page
//! d'état le montre d'un coup d'oeil. Six familles :
//!
//! - la consommation par modèle ([`modeles`]) ;
//! - les corrections appliquées, par type, qui mesurent la raison d'être du
//!   proxy et permettent de savoir si un correcteur sert encore ;
//! - les refus 429, par type de limite, un TPM et un TPD n'appelant pas la
//!   même conduite ;
//! - les erreurs renvoyées au client, par statut ;
//! - les requêtes, par endpoint ;
//! - la fidélité de la traduction, c'est-à-dire ce que le passage d'un format
//!   à l'autre renonce à transmettre.
//!
//! Tout est remis à zéro au démarrage : ces compteurs décrivent la vie du
//! processus courant, pas un historique. Ce qui a un axe des temps appartient à
//! l'export OTLP et à son collecteur, pas à une page écrite à la main.
//!
//! Le verrou suit le choix déjà fait pour `ThrottleState` : `std::sync::Mutex`,
//! jamais tenu à travers un `await`, et empoisonnement traité comme une absence
//! de mesure plutôt que comme une panne.

pub mod compteurs;
pub mod modeles;

use compteurs::{Compteurs, InstantaneCompteur};
use modeles::{AppelAlbert, InstantaneClient, InstantaneModele, StatsModele};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Longueur maximale retenue d'un `User-Agent`, en caractères.
const LONGUEUR_CLIENT_MAX: usize = 60;

/// Nombre maximal de clients distincts suivis. Le `User-Agent` vient de
/// l'appelant : ce plafond évite que la table enfle sans fin.
const CLIENTS_MAX: usize = 32;

/// Étiquette des appels dont le client n'est pas identifiable.
const CLIENT_INCONNU: &str = "inconnu";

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
}

/// Vue complète de l'activité, telle que la page d'état la sérialise.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Instantane {
    pub fonctionne_depuis_secs: u64,
    pub modeles: Vec<InstantaneModele>,
    /// Mêmes appels, vus par client : qui consomme le quota par minute.
    pub clients: Vec<InstantaneClient>,
    pub corrections: Vec<InstantaneCompteur>,
    /// Corrections appliquées, toutes étiquettes confondues. Des interventions,
    /// pas des requêtes réparées : une requête en demande parfois plusieurs, à
    /// l'aller comme au retour. Le taux rapporté aux requêtes traitées peut donc
    /// dépasser 100 %.
    pub corrections_total: u64,
    /// Requêtes passées par les corrections, dénominateur de leur taux.
    pub requetes_traitees: u64,
    pub refus_429: Vec<InstantaneCompteur>,
    pub erreurs_client: Vec<InstantaneCompteur>,
    pub reprises_coupees: u64,
    pub endpoints: Vec<InstantaneCompteur>,

    /// Pertes de traduction, par type. Ne concerne que `/v1/messages` : sur
    /// `/v1/chat/completions` aucune traduction n'a lieu.
    pub pertes_traduction: Vec<InstantaneCompteur>,
    /// Part des passes de traduction n'ayant rien laissé de côté, en pourcent.
    /// `None` tant qu'aucune traduction n'a eu lieu.
    pub fidelite_pct: Option<u32>,
    pub passes_traduction: u64,
    pub stop_reasons: Vec<InstantaneCompteur>,
    /// Messages transmis à Albert pour cent messages reçus du client. Au-delà
    /// de 100, la traduction ajoute des tours (pontage `tool` vers `user`,
    /// éclatement des `tool_result`). `None` sans traduction.
    pub expansion_messages_pct: Option<u32>,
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
    /// ponytail: la place n'est pas réservée, deux requêtes concurrentes la
    /// voient libre en même temps.
    pub fn attente_tpm(&self, modele: &str, limite: u64) -> Option<Duration> {
        let mut etat = self.etat.lock().ok()?;
        etat.modeles
            .get_mut(modele)?
            .attente_sous_limite(limite, Instant::now())
    }

    /// Vue complète de l'activité.
    pub fn instantane(&self) -> Instantane {
        let Ok(mut etat) = self.etat.lock() else {
            return Instantane {
                fonctionne_depuis_secs: self.duree_fonctionnement().as_secs(),
                modeles: Vec::new(),
                clients: Vec::new(),
                corrections: Vec::new(),
                corrections_total: 0,
                requetes_traitees: 0,
                refus_429: Vec::new(),
                erreurs_client: Vec::new(),
                reprises_coupees: 0,
                endpoints: Vec::new(),
                pertes_traduction: Vec::new(),
                fidelite_pct: None,
                passes_traduction: 0,
                stop_reasons: Vec::new(),
                expansion_messages_pct: None,
            };
        };

        let maintenant = Instant::now();
        let mut modeles: Vec<InstantaneModele> = etat
            .modeles
            .iter_mut()
            .map(|(nom, stats)| stats.instantane(nom, maintenant))
            .collect();
        modeles.sort_by_key(|ligne| std::cmp::Reverse(ligne.requetes));

        let mut clients: Vec<InstantaneClient> = etat
            .clients
            .iter_mut()
            .map(|(nom, stats)| stats.instantane_client(nom, maintenant))
            .collect();
        clients.sort_by_key(|ligne| std::cmp::Reverse(ligne.jetons_entree_minute));

        Instantane {
            fonctionne_depuis_secs: self.duree_fonctionnement().as_secs(),
            modeles,
            clients,
            corrections: etat.corrections.instantane(),
            corrections_total: etat.corrections.total(),
            requetes_traitees: etat.requetes_traitees,
            refus_429: etat.refus_429.instantane(),
            erreurs_client: etat.erreurs_client.instantane(),
            reprises_coupees: etat.reprises_coupees,
            endpoints: etat.endpoints.instantane(),
            pertes_traduction: etat.pertes_traduction.instantane(),
            fidelite_pct: part(etat.passes_sans_perte, etat.passes_traduction),
            passes_traduction: etat.passes_traduction,
            stop_reasons: etat.stop_reasons.instantane(),
            expansion_messages_pct: part(etat.messages_sortants, etat.messages_entrants),
        }
    }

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

/// Part de `numerateur` dans `total`, en pourcent, ou `None` si le total est nul.
///
/// Un pourcentage calculé sur zéro observation ne vaut rien : mieux vaut ne
/// rien afficher qu'un « 0 % » ou un « 100 % » qui n'a jamais été mesuré.
fn part(numerateur: u64, total: u64) -> Option<u32> {
    if total == 0 {
        return None;
    }
    Some((numerateur * 100 / total) as u32)
}

impl Default for Metriques {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn appel(modele: &str) -> AppelAlbert<'_> {
        appel_de(modele, "test/1.0")
    }

    fn appel_de<'a>(modele: &'a str, client: &'a str) -> AppelAlbert<'a> {
        AppelAlbert {
            modele,
            client,
            jetons_entree: 100,
            jetons_sortie: 10,
            duree: Duration::from_millis(200),
            occupation_contexte_pct: Some(5),
        }
    }

    #[test]
    fn les_modeles_sont_tries_par_sollicitation() {
        let metriques = Metriques::new();
        metriques.enregistrer_appel(appel("openweight-small"));
        for _ in 0..3 {
            metriques.enregistrer_appel(appel("openweight-code"));
        }

        let vue = metriques.instantane();
        assert_eq!(vue.modeles[0].modele, "openweight-code");
        assert_eq!(vue.modeles[0].requetes, 3);
        assert_eq!(vue.modeles[1].modele, "openweight-small");
    }

    #[test]
    fn les_corrections_sont_comptees_par_type() {
        let metriques = Metriques::new();
        metriques.enregistrer_corrections("test", &["tool_calls_xml", "arguments_json_repares"]);
        metriques.enregistrer_corrections("test", &["tool_calls_xml"]);

        let vue = metriques.instantane();
        assert_eq!(vue.corrections_total, 3);
        assert_eq!(vue.corrections[0].nom, "tool_calls_xml");
        assert_eq!(vue.corrections[0].total, 2);
    }

    /// Deux clients sur le même modèle n'ont pas les mêmes besoins : celui qui
    /// n'appelle pas d'outils traverse le pipeline sans rien déclencher. Sans
    /// cette ventilation, la page attribue à tous ce qu'un seul a demandé.
    #[test]
    fn les_corrections_sont_ventilees_par_client() {
        let metriques = Metriques::new();

        metriques.enregistrer_appel(appel_de("openweight-code", "claude-cli/1.2"));
        metriques.enregistrer_appel(appel_de("openweight-code", "Charm-Crush/0.88"));
        metriques.enregistrer_corrections("claude-cli/1.2", &["tool_calls_xml", "system_replie"]);

        let vue = metriques.instantane();
        let corrections = |nom: &str| {
            vue.clients
                .iter()
                .find(|c| c.client == nom)
                .expect("client présent")
                .corrections
        };

        assert_eq!(corrections("claude-cli/1.2"), 2);
        assert_eq!(corrections("Charm-Crush/0.88"), 0);
    }

    /// Un client qui n'a jamais abouti garde ses corrections : elles se
    /// perdaient si seule la table des appels aboutis créait les lignes.
    #[test]
    fn un_client_sans_appel_abouti_garde_ses_corrections() {
        let metriques = Metriques::new();
        metriques.enregistrer_corrections("Charm-Crush/0.88", &["outils_vides_retires"]);

        let vue = metriques.instantane();
        assert_eq!(vue.clients.len(), 1);
        assert_eq!(vue.clients[0].client, "Charm-Crush/0.88");
        assert_eq!(vue.clients[0].corrections, 1);
        assert_eq!(vue.clients[0].requetes, 0);
    }

    /// Une liste vide est le cas courant : la majorité des réponses n'a besoin
    /// d'aucune correction, et n'a donc pas à créer d'entrée.
    #[test]
    fn aucune_correction_ne_cree_aucune_ligne() {
        let metriques = Metriques::new();
        metriques.enregistrer_corrections("test", &[]);

        let vue = metriques.instantane();
        assert!(vue.corrections.is_empty());
        assert_eq!(vue.corrections_total, 0);
    }

    /// Le taux de correction ne peut pas dépasser 100 %. Il le faisait quand le
    /// dénominateur comptait les appels aboutis : une requête corrigée puis
    /// refusée par Albert augmentait le numérateur sans toucher au diviseur.
    #[test]
    fn le_taux_de_correction_ne_depasse_pas_cent_pour_cent() {
        let metriques = Metriques::new();

        // Deux requêtes préparées, toutes deux corrigées, mais une seule
        // aboutit chez Albert.
        for _ in 0..2 {
            metriques.enregistrer_requete_traitee();
            metriques.enregistrer_corrections("test", &["identifiants_raccourcis"]);
        }
        metriques.enregistrer_appel(appel("openweight-code"));

        let vue = metriques.instantane();
        assert_eq!(vue.requetes_traitees, 2);
        assert_eq!(vue.corrections[0].total, 2);
        // 2 / 2 = 100 %, et non 2 / 1 = 200 %.
        assert!(vue.corrections[0].total <= vue.requetes_traitees);
    }

    #[test]
    fn les_abandons_sont_distingues_des_autres_erreurs() {
        let metriques = Metriques::new();
        metriques.enregistrer_erreur_client(429, true);
        metriques.enregistrer_erreur_client(429, true);
        metriques.enregistrer_erreur_client(502, false);

        let vue = metriques.instantane();
        assert_eq!(vue.reprises_coupees, 2);
        assert_eq!(vue.erreurs_client[0].nom, "429");
        assert_eq!(vue.erreurs_client[0].total, 2);
    }

    /// Le cas qui motive la dimension client : deux agents sur un seul modèle.
    #[test]
    fn deux_clients_sur_le_meme_modele_restent_distincts() {
        let metriques = Metriques::new();
        metriques.enregistrer_appel(appel_de("openweight-code", "Charm-Crush/0.88.0"));
        for _ in 0..3 {
            metriques.enregistrer_appel(appel_de("openweight-code", "claude-cli/1.2.3"));
        }

        let vue = metriques.instantane();
        assert_eq!(vue.modeles.len(), 1);
        assert_eq!(vue.modeles[0].requetes, 4);
        // Trié par consommation de la dernière minute : le plus gourmand devant.
        assert_eq!(vue.clients[0].client, "claude-cli/1.2.3");
        assert_eq!(vue.clients[0].requetes, 3);
        assert_eq!(vue.clients[1].client, "Charm-Crush/0.88.0");
        assert_eq!(vue.clients[1].requetes, 1);
    }

    #[test]
    fn les_clients_surnumeraires_sont_regroupes() {
        let metriques = Metriques::new();
        for i in 0..CLIENTS_MAX + 5 {
            metriques.enregistrer_appel(appel_de("m", &format!("client-{i}")));
        }

        let vue = metriques.instantane();
        assert_eq!(vue.clients.len(), CLIENTS_MAX + 1);
        let autres = vue.clients.iter().find(|c| c.client == CLIENT_AUTRES);
        assert_eq!(autres.map(|c| c.requetes), Some(5));
    }

    #[test]
    fn le_user_agent_est_reduit_a_son_premier_jeton() {
        assert_eq!(
            client_depuis_user_agent(Some("Charm-Crush/0.88.0 (https://charm.land/crush)")),
            "Charm-Crush/0.88.0"
        );
        assert_eq!(client_depuis_user_agent(None), CLIENT_INCONNU);
        assert_eq!(client_depuis_user_agent(Some("   ")), CLIENT_INCONNU);
        assert_eq!(client_depuis_user_agent(Some(&"x".repeat(200))).len(), 60);
    }

    #[test]
    fn un_proxy_sans_trafic_a_un_instantane_vide() {
        let vue = Metriques::new().instantane();
        assert!(vue.modeles.is_empty());
        assert!(vue.clients.is_empty());
        assert!(vue.corrections.is_empty());
        assert!(vue.refus_429.is_empty());
        assert!(vue.endpoints.is_empty());
    }
}

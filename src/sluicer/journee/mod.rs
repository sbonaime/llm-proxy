//! # Ce que la journée a consommé, modèle par modèle
//!
//! Les quotas journaliers d'Albert ne préviennent pas : un refus "per day"
//! part en abandon, sans reprise. Ce relevé dit où en est la journée avant d'y
//! arriver. Il ne retient rien : attendre minuit n'aiderait personne.
//!
//! Deux sources. `/v1/usage` fait foi et voit tous les clients de la clé,
//! y compris une autre instance du proxy. Un compteur local comble l'intervalle
//! entre deux relevés et repart à zéro à chaque passage, l'écart ne dure donc
//! jamais plus d'un intervalle.

mod releve;

use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Intervalle entre deux relevés, un appel par nom de modèle. Trente et un
/// appels de suite passent sans refus (mesuré le 2026-11-24).
pub(super) const RELEVE_JOURNEE: Duration = Duration::from_secs(300);

const SECONDES_PAR_JOUR: u64 = 86_400;

/// Ce qu'un modèle a consommé aujourd'hui.
#[derive(Default, Clone, Copy)]
pub(super) struct Consommation {
    /// Ce que le relevé a compté.
    pub(super) requetes: u64,
    pub(super) jetons: u64,
    /// Ce qui est parti depuis, pas encore relevé.
    pub(super) requetes_depuis: u64,
    pub(super) jetons_depuis: u64,
}

impl Consommation {
    pub(super) fn total_requetes(&self) -> u64 {
        self.requetes + self.requetes_depuis
    }

    pub(super) fn total_jetons(&self) -> u64 {
        self.jetons + self.jetons_depuis
    }
}

/// Tout ce qui est ici disparaît au changement de jour, donc aussi au premier
/// relevé, le jour partant de zéro. Ce qui ne dépend pas du jour vit ailleurs.
#[derive(Default)]
struct Etat {
    /// Jour UTC du relevé courant. Au changement, tout repart de zéro.
    jour: u64,
    modeles: HashMap<String, Consommation>,
    releve: Option<Instant>,
    /// Un relevé raté ne se dit qu'une fois, jusqu'au prochain qui passe.
    echec_signale: bool,
    /// Total d'Albert au premier relevé, point de départ de la comparaison.
    reference: Option<u64>,
    /// Jetons vus par ce proxy depuis ce point. Les autres clients de la clé ne
    /// peuvent qu'ajouter au compte d'Albert : s'il compte moins que nous,
    /// c'est qu'il ne compte plus la même chose.
    jetons_proxy: u64,
    /// Dernière requête comptée localement. Le témoin ne compare qu'au repos :
    /// en pleine rafale, le relevé a du retard sur le proxy et l'écart n'est
    /// qu'une avance, pas un changement d'assiette.
    dernier_noter: Option<Instant>,
    /// Total d'Albert au relevé précédent. Tant qu'il bouge, la facturation
    /// rattrape encore et l'écart ne prouve rien.
    dernier_albert: Option<u64>,
    temoin_signale: bool,
}

/// La consommation du jour, partagée avec le reste du sluicer.
#[derive(Clone)]
pub(super) struct Journee {
    etat: Arc<Mutex<Etat>>,
    /// Chaque modèle sous son nom court, avec ses autres noms : le relevé
    /// interroge Albert modèle par modèle. Hors de [`Etat`], que le changement
    /// de jour remet à zéro.
    noms: Arc<Mutex<super::NomsModeles>>,
    client: Client,
    url_base: String,
    cle: String,
}

impl Journee {
    pub(super) fn new(client: Client, url_base: String, cle: String) -> Self {
        Journee {
            etat: Arc::new(Mutex::new(Etat::default())),
            noms: Arc::new(Mutex::new(Vec::new())),
            client,
            url_base,
            cle,
        }
    }

    /// Retient chaque modèle et ses autres noms.
    pub(super) fn retenir_alias(&self, modeles: super::NomsModeles) {
        if let Ok(mut noms) = self.noms.lock() {
            *noms = modeles;
        }
    }

    /// Compte une requête partie, en attendant qu'un relevé la confirme.
    pub(super) fn noter(&self, modele: &str, jetons: u64) {
        if let Ok(mut etat) = self.etat.lock() {
            let entree = etat.modeles.entry(modele.to_string()).or_default();
            entree.requetes_depuis += 1;
            entree.jetons_depuis += jetons;
            etat.jetons_proxy += jetons;
            etat.dernier_noter = Some(Instant::now());
        }
    }

    /// La consommation par modèle, pour la page d'état.
    pub(super) fn consommations(&self) -> Vec<(String, Consommation)> {
        let Ok(etat) = self.etat.lock() else {
            return Vec::new();
        };
        // Résolution ici et non à l'écriture : avant le chargement de la
        // liste, le compteur local range sous le nom demandé par le client.
        let noms = self.noms.lock().ok();
        let mut par_modele: HashMap<String, Consommation> = HashMap::new();
        for (nom, conso) in etat.modeles.iter() {
            let court = noms
                .as_ref()
                .and_then(|liste| liste.iter().find(|(_, autres)| autres.contains(nom)))
                .map_or(nom, |(canonique, _)| canonique);
            let entree = par_modele.entry(court.clone()).or_default();
            entree.requetes += conso.requetes;
            entree.jetons += conso.jetons;
            entree.requetes_depuis += conso.requetes_depuis;
            entree.jetons_depuis += conso.jetons_depuis;
        }
        let mut vues: Vec<(String, Consommation)> = par_modele.into_iter().collect();
        vues.sort_by(|a, b| a.0.cmp(&b.0));
        vues
    }

    /// Ancienneté du dernier relevé réussi.
    pub(super) fn releve_il_y_a(&self) -> Option<Duration> {
        let etat = self.etat.lock().ok()?;
        etat.releve.map(|instant| instant.elapsed())
    }

    /// Relève le total du jour de chaque modèle, de minuit UTC à maintenant.
    pub(super) async fn relever(&self) {
        let maintenant = maintenant_unix();
        let jour = maintenant / SECONDES_PAR_JOUR;

        // Les verrous sont relâchés avant l'appel : rien ne doit les tenir à
        // travers un `await`.
        {
            let Ok(mut etat) = self.etat.lock() else {
                return;
            };
            if etat.jour != jour {
                *etat = Etat {
                    jour,
                    ..Etat::default()
                };
            }
        }
        let noms = self
            .noms
            .lock()
            .map(|noms| noms.clone())
            .unwrap_or_default();

        let mut releves = Vec::with_capacity(noms.len());
        for (canonique, mut tous) in noms {
            tous.push(canonique.clone());
            // Le max et non la somme : si Albert acceptait un jour les alias,
            // deux noms rendraient le même total.
            let mut totaux = (0, 0);
            for nom in &tous {
                match self
                    .lire_usage(nom, minuit_utc(jour), maintenant as i64)
                    .await
                {
                    Ok(lus) => totaux = totaux.max(lus),
                    Err(erreur) => return self.signaler_echec(&erreur),
                }
            }
            releves.push((canonique, totaux));
        }

        // Liste des modèles pas encore chargée : rien n'a été demandé.
        if !releves.is_empty() {
            self.ranger(jour, releves);
        }
    }

    /// Un relevé raté ne se dit qu'une fois : il repasse toutes les cinq minutes.
    fn signaler_echec(&self, erreur: &anyhow::Error) {
        let Ok(mut etat) = self.etat.lock() else {
            return;
        };
        if !etat.echec_signale {
            etat.echec_signale = true;
            tracing::warn!("⚠  Relevé de la consommation du jour impossible : {erreur:#}");
        }
    }
}

/// Secondes écoulées depuis l'époque Unix.
fn maintenant_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|ecoule| ecoule.as_secs())
        .unwrap_or(0)
}

/// Numéro du jour UTC, pour les tests : `relever` le tire de la même lecture
/// d'horloge que sa borne de fin.
#[cfg(test)]
fn jour_utc() -> u64 {
    maintenant_unix() / SECONDES_PAR_JOUR
}

/// Minuit UTC de ce jour, en temps Unix.
fn minuit_utc(jour: u64) -> i64 {
    (jour * SECONDES_PAR_JOUR) as i64
}

#[cfg(test)]
mod tests;

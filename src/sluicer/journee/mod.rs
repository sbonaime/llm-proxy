//! # Ce que la journée a consommé, modèle par modèle
//!
//! Les quotas journaliers d'Albert ne préviennent pas : un refus "per day"
//! part en abandon, sans reprise. Ce relevé dit où en est la journée avant d'y
//! arriver. Il ne retient rien : attendre minuit n'aiderait personne.
//!
//! Deux sources. `/v1/me/usage` fait foi et voit tous les clients de la clé,
//! y compris une autre instance du proxy. Un compteur local comble l'intervalle
//! entre deux relevés et repart à zéro à chaque passage, l'écart ne dure donc
//! jamais plus d'un intervalle.

mod releve;

use reqwest::Client;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Intervalle entre deux relevés. L'appel ne compte pas dans le quota, il
/// n'apparaît pas dans sa propre liste (mesuré le 2026-09-01).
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

/// Ce qui identifie un enregistrement à défaut d'un identifiant : l'API n'en
/// donne pas.
type Empreinte = (i64, String, u64);

/// Tout ce qui est ici disparaît au changement de jour, donc aussi au premier
/// relevé, le jour partant de zéro. Ce qui ne dépend pas du jour vit ailleurs.
#[derive(Default)]
struct Etat {
    /// Jour UTC du relevé courant. Au changement, tout repart de zéro.
    jour: u64,
    modeles: HashMap<String, Consommation>,
    /// Horodatage du dernier enregistrement vu : le relevé suivant ne demande
    /// que la suite.
    dernier_vu: Option<i64>,
    /// Empreintes portant `dernier_vu`. `start_time` est inclusif, ces
    /// enregistrements reviennent une seconde fois.
    vus: HashSet<Empreinte>,
    releve: Option<Instant>,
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
    /// Chaque nom d'Albert vers le nom court : sans cette table, le compteur
    /// local et le relevé feraient deux lignes du même modèle. Hors de [`Etat`],
    /// que le changement de jour remet à zéro.
    alias: Arc<Mutex<HashMap<String, String>>>,
    client: Client,
    url_base: String,
    cle: String,
}

impl Journee {
    pub(super) fn new(client: Client, url_base: String, cle: String) -> Self {
        Journee {
            etat: Arc::new(Mutex::new(Etat::default())),
            alias: Arc::new(Mutex::new(HashMap::new())),
            client,
            url_base,
            cle,
        }
    }

    /// Retient les autres noms de chaque modèle, pour ramener au nom court ce
    /// que le relevé rend en identifiants complets.
    pub(super) fn retenir_alias(&self, modeles: super::NomsModeles) {
        let Ok(mut alias) = self.alias.lock() else {
            return;
        };
        *alias = modeles
            .into_iter()
            .flat_map(|(canonique, autres)| {
                autres
                    .into_iter()
                    .map(move |autre| (autre, canonique.clone()))
            })
            .collect();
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
        // Résolution ici et non à l'écriture : les lignes entrent par le
        // compteur local, sous le nom court, puis par le relevé, sous
        // l'identifiant complet d'Albert. Un seul endroit à couvrir.
        let alias = self.alias.lock().ok();
        let mut par_modele: HashMap<String, Consommation> = HashMap::new();
        for (nom, conso) in etat.modeles.iter() {
            let court = alias
                .as_ref()
                .and_then(|table| table.get(nom))
                .unwrap_or(nom);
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

    /// Relève la consommation depuis le dernier enregistrement vu ou depuis
    /// minuit UTC au premier passage et au changement de jour.
    pub(super) async fn relever(&self) {
        let jour = jour_utc();

        // Le verrou est relâché avant l'appel : rien ne doit le tenir à travers
        // un `await`.
        let depuis = {
            let Ok(mut etat) = self.etat.lock() else {
                return;
            };
            if etat.jour != jour {
                *etat = Etat {
                    jour,
                    ..Etat::default()
                };
            }
            etat.dernier_vu.unwrap_or_else(|| minuit_utc(jour))
        };

        match self.lire_usage(depuis).await {
            Ok(page) => self.ranger(jour, page),
            Err(erreur) => {
                tracing::debug!("Relevé de la consommation du jour impossible : {erreur:#}")
            }
        }
    }
}

/// Numéro du jour UTC écoulé depuis l'époque Unix.
fn jour_utc() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|ecoule| ecoule.as_secs() / SECONDES_PAR_JOUR)
        .unwrap_or(0)
}

/// Minuit UTC de ce jour, en temps Unix.
fn minuit_utc(jour: u64) -> i64 {
    (jour * SECONDES_PAR_JOUR) as i64
}

#[cfg(test)]
mod tests;

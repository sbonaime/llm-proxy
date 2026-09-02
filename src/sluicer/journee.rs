//! # Ce que la journée a consommé, modèle par modèle
//!
//! Les quotas journaliers d'Albert ne préviennent pas : un refus « per day »
//! part en abandon, sans reprise. Ce relevé dit où en est la journée avant d'y
//! arriver. Il ne retient rien : attendre minuit n'aiderait personne.
//!
//! Deux sources. `/v1/me/usage` fait foi et voit tous les clients de la clé,
//! y compris une autre instance du proxy. Un compteur local comble l'intervalle
//! entre deux relevés et repart à zéro à chaque passage, l'écart ne dure donc
//! jamais plus d'un intervalle.

use anyhow::{Context, Result};
use reqwest::Client;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Intervalle entre deux relevés.
///
/// L'appel ne compte pas dans le quota : il n'apparaît pas dans sa propre liste
/// (mesuré le 2026-09-01). Il peut donc être fréquent.
pub(super) const RELEVE_JOURNEE: Duration = Duration::from_secs(300);

/// Enregistrements par page. Au-delà de cent, l'API rend une liste vide sans
/// erreur (mesuré le 2026-09-01).
const PAGE: usize = 100;

/// Garde-fou de pagination, soit dix mille enregistrements.
const PAGES_MAX: usize = 100;

const SECONDES_PAR_JOUR: u64 = 86_400;

/// Délai de l'appel. Le relevé est de fond, il ne retarde rien.
const TIMEOUT_USAGE: Duration = Duration::from_secs(15);

/// Jetons à avoir vus avant de comparer notre compte à celui d'Albert. En deçà,
/// un écart ne veut rien dire.
const SEUIL_TEMOIN: u64 = 200_000;

/// Sous cette part, Albert compte nettement moins que nous. Voir "Assiette du
/// comptage TPM" dans `docs/notes-techniques.md`.
const PART_TEMOIN: f64 = 0.9;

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
    temoin_signale: bool,
}

/// La consommation du jour, partagée avec le reste du sluicer.
#[derive(Clone)]
pub(super) struct Journee {
    etat: Arc<Mutex<Etat>>,
    /// Chaque nom d'Albert vers le nom court. Le compteur local emploie le nom
    /// court, le relevé rend l'identifiant complet : sans cette table, le même
    /// modèle tiendrait deux lignes.
    ///
    /// Hors de [`Etat`], que le changement de jour remet à zéro : la table des
    /// alias, elle, ne dépend pas du jour.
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
        // compteur local, sous le nom court, et par le relevé, sous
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

    /// Relève la consommation depuis le dernier enregistrement vu, ou depuis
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

    /// Les enregistrements depuis `depuis`, page par page.
    ///
    /// L'API les rend du plus récent au plus ancien (mesuré le 2026-09-01), et
    /// `start_time` les borne : la pagination s'arrête d'elle-même.
    async fn lire_usage(&self, depuis: i64) -> Result<Vec<Enregistrement>> {
        let url = crate::utils::joindre_url(&self.url_base, "me/usage");
        let mut tout = Vec::new();

        for page in 0..PAGES_MAX {
            // Paramètres assemblés à la main : tous numériques, rien à échapper.
            let page_url = format!(
                "{url}?start_time={depuis}&limit={PAGE}&offset={}",
                page * PAGE
            );

            let corps = self
                .client
                .get(&page_url)
                .header("Authorization", format!("Bearer {}", self.cle))
                .timeout(TIMEOUT_USAGE)
                .send()
                .await
                .context("Appel de /me/usage")?
                .error_for_status()
                .context("Statut de /me/usage")?
                .text()
                .await
                .context("Lecture de /me/usage")?;

            let lue: PageUsage = serde_json::from_str(&corps).context("Corps de /me/usage")?;
            let complete = lue.data.len() >= PAGE;
            tout.extend(lue.data);
            if !complete {
                return Ok(tout);
            }
        }

        // Garde-fou atteint : ce qui est lu vaut mieux que rien, le relevé
        // suivant reprendra où celui-ci s'arrête.
        tracing::warn!(
            "Relevé de la journée tronqué à {} enregistrements",
            tout.len()
        );
        Ok(tout)
    }

    /// Ajoute les enregistrements neufs et remet les compteurs locaux à zéro.
    fn ranger(&self, jour: u64, page: Vec<Enregistrement>) {
        let Ok(mut etat) = self.etat.lock() else {
            return;
        };
        // Le jour a tourné pendant l'appel : ce relevé porte sur la veille.
        if etat.jour != jour {
            return;
        }

        let mut neufs: HashMap<String, (u64, u64)> = HashMap::new();
        let mut plus_recent = etat.dernier_vu;
        let mut vus = HashSet::new();

        for enr in page {
            let Some(modele) = enr.model else { continue };
            let jetons = enr.usage.and_then(|u| u.total_tokens).unwrap_or(0);
            let empreinte = (enr.created, modele.clone(), jetons);

            if Some(enr.created) == etat.dernier_vu && etat.vus.contains(&empreinte) {
                continue;
            }

            let compte = neufs.entry(modele).or_default();
            compte.0 += 1;
            compte.1 += jetons;

            match plus_recent {
                Some(vu) if vu > enr.created => {}
                Some(vu) if vu == enr.created => {
                    vus.insert(empreinte);
                }
                _ => {
                    plus_recent = Some(enr.created);
                    vus.clear();
                    vus.insert(empreinte);
                }
            }
        }

        for (modele, (requetes, jetons)) in neufs {
            let entree = etat.modeles.entry(modele).or_default();
            entree.requetes += requetes;
            entree.jetons += jetons;
        }

        // Le relevé fait foi : ce qu'il vient de compter couvre ce que le
        // compteur local suivait.
        for conso in etat.modeles.values_mut() {
            conso.requetes_depuis = 0;
            conso.jetons_depuis = 0;
        }

        // Les empreintes de l'ancien `dernier_vu` restent utiles si aucun
        // enregistrement plus récent n'est arrivé.
        if plus_recent != etat.dernier_vu {
            etat.dernier_vu = plus_recent;
            etat.vus = vus;
        } else {
            etat.vus.extend(vus);
        }
        etat.releve = Some(Instant::now());
        comparer(&mut etat);
    }
}

/// Compare ce qu'Albert facture à ce que le proxy a compté sur la même période.
///
/// Un écart franc veut dire qu'Albert a changé d'assiette : voir "Assiette du
/// comptage TPM" dans `docs/notes-techniques.md`.
fn comparer(etat: &mut Etat) {
    let albert: u64 = etat.modeles.values().map(|conso| conso.jetons).sum();

    // Premier relevé : il porte la journée entière, dont ce qui a précédé le
    // démarrage. C'est le point zéro, pas une mesure.
    let Some(reference) = etat.reference else {
        etat.reference = Some(albert);
        etat.jetons_proxy = 0;
        return;
    };

    let vus_albert = albert.saturating_sub(reference);
    if etat.temoin_signale || etat.jetons_proxy < SEUIL_TEMOIN {
        return;
    }

    // Au repos seulement : passé une période de relevé sans requête, `/me/usage`
    // a rattrapé tout ce que le proxy a compté. Sans cette garde le témoin
    // criait à chaque grosse session, ce qui est le meilleur moyen de le faire
    // ignorer le jour où il a raison.
    let au_repos = etat
        .dernier_noter
        .is_none_or(|vu| vu.elapsed() >= RELEVE_JOURNEE);
    if !au_repos {
        return;
    }

    let part = vus_albert as f64 / etat.jetons_proxy as f64;
    if part < PART_TEMOIN {
        etat.temoin_signale = true;
        tracing::warn!(
            "⚖ Albert compte {:.0} % des jetons que le proxy a vus ({} contre {}). \
             Assiette du comptage TPM changée ? Voir docs/notes-techniques.md",
            part * 100.0,
            vus_albert,
            etat.jetons_proxy
        );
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

#[derive(serde::Deserialize)]
struct PageUsage {
    data: Vec<Enregistrement>,
}

/// Un appel facturé. Les champs absents ou nuls valent zéro plutôt que de faire
/// échouer tout le relevé.
#[derive(serde::Deserialize)]
struct Enregistrement {
    model: Option<String>,
    created: i64,
    usage: Option<UsageJetons>,
}

#[derive(serde::Deserialize)]
struct UsageJetons {
    total_tokens: Option<u64>,
}

#[cfg(test)]
mod tests;

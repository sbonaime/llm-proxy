//! L'appel à `/v1/me/usage` et ce qu'on en tire : les enregistrements neufs
//! rangés dans l'état du jour, puis la comparaison avec notre propre compte.

use super::{Empreinte, Etat, Journee, RELEVE_JOURNEE};
use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// Enregistrements par page. Au-delà de cent, l'API rend une liste vide sans
/// erreur (mesuré le 2026-09-01).
const PAGE: usize = 100;

/// Garde-fou de pagination, soit dix mille enregistrements.
const PAGES_MAX: usize = 100;

/// Délai de l'appel. Le relevé est de fond, il ne retarde rien.
const TIMEOUT_USAGE: Duration = Duration::from_secs(15);

/// Jetons à avoir vus avant de comparer notre compte à celui d'Albert. En deçà,
/// un écart ne veut rien dire.
const SEUIL_TEMOIN: u64 = 200_000;

/// Sous cette part, Albert compte nettement moins que nous. Voir "Assiette du
/// comptage TPM" dans `docs/notes-techniques.md`.
const PART_TEMOIN: f64 = 0.9;

#[derive(serde::Deserialize)]
struct PageUsage {
    data: Vec<Enregistrement>,
}

/// Un appel facturé. Les champs absents ou nuls valent zéro plutôt que de faire
/// échouer tout le relevé.
#[derive(serde::Deserialize)]
pub(super) struct Enregistrement {
    pub model: Option<String>,
    pub created: i64,
    pub usage: Option<UsageJetons>,
}

#[derive(serde::Deserialize)]
pub(super) struct UsageJetons {
    pub total_tokens: Option<u64>,
}

impl Journee {
    /// Les enregistrements depuis `depuis`, page par page. `start_time` les
    /// borne, la pagination s'arrête donc d'elle-même.
    pub(super) async fn lire_usage(&self, depuis: i64) -> Result<Vec<Enregistrement>> {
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
    pub(super) fn ranger(&self, jour: u64, page: Vec<Enregistrement>) {
        let Ok(mut etat) = self.etat.lock() else {
            return;
        };
        // Le jour a tourné pendant l'appel : ce relevé porte sur la veille.
        if etat.jour != jour {
            return;
        }

        let (neufs, plus_recent, vus) = trier_neufs(&etat, page);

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

/// Ce qu'une page apporte : requêtes et jetons par modèle, le nouvel
/// horodatage le plus récent et les empreintes qui le portent.
type Neufs = (HashMap<String, (u64, u64)>, Option<i64>, HashSet<Empreinte>);

/// Écarte les enregistrements déjà vus et compte le reste par modèle. Les
/// empreintes rendues reviendront au relevé suivant, `start_time` étant
/// inclusif.
fn trier_neufs(etat: &Etat, page: Vec<Enregistrement>) -> Neufs {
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

    (neufs, plus_recent, vus)
}

/// Compare ce qu'Albert facture à ce que le proxy a compté. Un écart franc veut
/// dire qu'Albert a changé d'assiette : voir `docs/notes-techniques.md`.
fn comparer(etat: &mut Etat) {
    let albert: u64 = etat.modeles.values().map(|conso| conso.jetons).sum();
    let precedent = etat.dernier_albert.replace(albert);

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

    // Au repos seulement : passé une période sans requête, `/me/usage` a
    // rattrapé le proxy. Sans cette garde le témoin criait à chaque session.
    let au_repos = etat
        .dernier_noter
        .is_none_or(|vu| vu.elapsed() >= RELEVE_JOURNEE);
    if !au_repos {
        return;
    }

    // Albert facture avec des minutes de retard : un total qui bouge encore
    // n'est qu'un arriéré. Seul le palier compte.
    if precedent != Some(albert) {
        return;
    }

    let part = vus_albert as f64 / etat.jetons_proxy as f64;
    if part < PART_TEMOIN {
        etat.temoin_signale = true;
        tracing::warn!(
            "⚖ Albert facture {:.0} % des jetons que le proxy a comptés ({} contre {}). \
             La fenêtre TPM du proxy surestime donc la consommation et le portillon \
             retient pour rien. Assiette du comptage changée côté Albert ?",
            part * 100.0,
            vus_albert,
            etat.jetons_proxy
        );
    }
}

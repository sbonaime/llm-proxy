//! L'appel à `/v1/me/usage` et ce qu'on en tire : le total du jour de chaque
//! modèle, puis la comparaison avec notre propre compte.

use super::{Etat, Journee, RELEVE_JOURNEE};
use anyhow::{Context, Result};
use std::time::{Duration, Instant};

/// Délai de l'appel. Le relevé est de fond, il ne retarde rien.
const TIMEOUT_USAGE: Duration = Duration::from_secs(15);

/// Jetons à avoir vus avant de comparer notre compte à celui d'Albert. En deçà,
/// un écart ne veut rien dire.
const SEUIL_TEMOIN: u64 = 200_000;

/// Sous cette part, Albert compte nettement moins que nous. Voir "Assiette du
/// comptage TPM" dans `docs/notes-techniques.md`.
const PART_TEMOIN: f64 = 0.9;

/// Requêtes et jetons d'un modèle sur la journée.
pub(super) type Totaux = (u64, u64);

#[derive(serde::Deserialize)]
struct PageUsage {
    data: Vec<Seau>,
}

/// Un jour de consommation. Les champs absents ou nuls valent zéro plutôt que
/// de faire échouer tout le relevé.
#[derive(serde::Deserialize)]
struct Seau {
    requests: Option<u64>,
    total_tokens: Option<u64>,
}

/// Additionne les seaux d'une réponse de `/v1/me/usage`.
pub(super) fn totaux(corps: &str) -> Result<Totaux> {
    let page: PageUsage = serde_json::from_str(corps).context("Corps de /me/usage")?;
    let mut total = (0, 0);
    for seau in page.data {
        total.0 += seau.requests.unwrap_or(0);
        total.1 += seau.total_tokens.unwrap_or(0);
    }
    Ok(total)
}

impl Journee {
    /// Ce qu'un modèle a consommé entre `depuis` et `fin`. Albert filtre sur
    /// son identifiant et ignore les noms qu'il ne connaît pas : on les envoie
    /// tous (mesuré le 2026-10-07).
    pub(super) async fn lire_usage(
        &self,
        noms: &[String],
        depuis: i64,
        fin: i64,
    ) -> Result<Totaux> {
        let mut parametres = vec![
            ("start_time", depuis.to_string()),
            ("end_time", fin.to_string()),
        ];
        parametres.extend(noms.iter().map(|nom| ("models", nom.clone())));
        let url = reqwest::Url::parse_with_params(
            &crate::utils::joindre_url(&self.url_base, "me/usage"),
            &parametres,
        )
        .context("Adresse de /me/usage")?;

        let corps = self
            .client
            .get(url)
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

        totaux(&corps)
    }

    /// Pose le total du jour de chaque modèle et remet les compteurs locaux à
    /// zéro.
    pub(super) fn ranger(&self, jour: u64, releves: Vec<(String, Totaux)>) {
        let Ok(mut etat) = self.etat.lock() else {
            return;
        };
        // Le jour a tourné pendant l'appel : ce relevé porte sur la veille.
        if etat.jour != jour {
            return;
        }

        for (modele, (requetes, jetons)) in releves {
            // Un modèle resté au repos n'a pas de ligne.
            if requetes == 0 && jetons == 0 && !etat.modeles.contains_key(&modele) {
                continue;
            }
            let entree = etat.modeles.entry(modele).or_default();
            entree.requetes = requetes;
            entree.jetons = jetons;
        }

        // Le relevé fait foi : ce qu'il vient de compter couvre ce que le
        // compteur local suivait.
        for conso in etat.modeles.values_mut() {
            conso.requetes_depuis = 0;
            conso.jetons_depuis = 0;
        }

        etat.releve = Some(Instant::now());
        etat.echec_signale = false;
        comparer(&mut etat);
    }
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

//! Ce que le compte Albert déclare et comment le rattacher aux modèles.
//!
//! `/v1/me/info` donne les quotas par `router_id` sans nommer le modèle. Chez
//! Albert un modèle est un routeur et les identifiants suivent l'ordre de
//! création : le rang comble ce trou, voir [`aligner`].

use super::{
    Plafonds, Pose, QuotaRouteur, QuotasRouteurs, RELEVE_PLAFONDS, RELEVE_PLAFONDS_ECHEC,
    SOURCE_COMPTE, SOURCE_PRUDENT, TIMEOUT_ME_INFO,
};
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Ce que `/v1/me/info` dit du compte : seules ses limites nous intéressent.
#[derive(serde::Deserialize)]
struct InfoCompte {
    limits: Vec<LimiteCompte>,
}

/// Une limite du compte. `value` est nul quand la limite n'est pas appliquée.
#[derive(serde::Deserialize)]
struct LimiteCompte {
    #[serde(rename = "type")]
    genre: String,
    value: Option<u64>,
    /// Le routeur auquel la limite s'applique. Le compte ne dit pas quel
    /// modèle c'est ; voir [`aligner`].
    #[serde(default)]
    router_id: u64,
}

/// Le plafond à appliquer et d'où il vient.
///
/// Une seule valeur déclarée, elle vaut pour tous. Plusieurs et rien pour dire
/// laquelle va à quel modèle : le plus bas ne fera jamais déborder le vrai. Il
/// bride les modèles mieux dotés, mais un contrôle trop serré coûte de
/// l'attente là où l'absence de contrôle coûte des 429.
pub fn plafond_applicable(declares: &[u64]) -> (Option<u64>, &'static str) {
    if let [unique] = declares {
        return (Some(*unique), SOURCE_COMPTE);
    }
    (declares.iter().copied().min(), SOURCE_PRUDENT)
}

/// Lit les plafonds du corps de `/me/info`, un par routeur, triés par id.
pub fn quotas_par_routeur(corps: &str) -> Result<QuotasRouteurs> {
    let info: InfoCompte = serde_json::from_str(corps).context("Corps de /me/info")?;

    let mut par_routeur: HashMap<u64, QuotaRouteur> = HashMap::new();
    for limite in info.limits {
        let entree = par_routeur.entry(limite.router_id).or_default();
        entree.id = limite.router_id;
        match limite.genre.as_str() {
            "rpm" => entree.rpm = limite.value.map(|valeur| valeur as u32),
            "tpm" => entree.tpm = limite.value,
            "rpd" => entree.rpd = limite.value,
            "tpd" => entree.tpd = limite.value,
            _ => {}
        }
    }

    let mut routeurs: QuotasRouteurs = par_routeur.into_values().collect();
    routeurs.sort_by_key(|routeur| routeur.id);
    Ok(routeurs)
}

/// Rattache chaque plafond du compte à son modèle, par le rang : chez Albert un
/// modèle est un routeur et les `router_id` suivent l'ordre de création.
///
/// `None` si les longueurs diffèrent. Un routeur sans backend garde son quota
/// mais sort de `/v1/models` : un seul décalage donnerait à chaque modèle le
/// plafond du voisin.
pub fn aligner<T: Copy>(
    routeurs: &QuotasRouteurs,
    modeles: &[String],
    grandeur: impl Fn(&QuotaRouteur) -> Option<T>,
) -> Option<HashMap<String, T>> {
    if routeurs.is_empty() || routeurs.len() != modeles.len() {
        return None;
    }

    Some(
        routeurs
            .iter()
            .zip(modeles)
            .filter_map(|(routeur, modele)| {
                grandeur(routeur).map(|valeur| (modele.clone(), valeur))
            })
            .collect(),
    )
}

/// Les routeurs que le compte ne déclare plus, chacun avec son modèle.
pub fn routeurs_absents(rattaches: &[(u64, String)], routeurs: &QuotasRouteurs) -> Vec<String> {
    rattaches
        .iter()
        .filter(|(id, _)| !routeurs.iter().any(|routeur| routeur.id == *id))
        .map(|(id, modele)| format!("routeur {} ({})", id, modele))
        .collect()
}

/// Signale l'écart entre routeurs et modèles, en nommant les routeurs absents.
pub fn signaler_desaccord(rattaches: &[(u64, String)], routeurs: &QuotasRouteurs, modeles: usize) {
    let absents = routeurs_absents(rattaches, routeurs);
    let precision = if absents.is_empty() {
        String::new()
    } else {
        format!(" ; absent du compte : {}", absents.join(", "))
    };

    tracing::warn!(
        "⚠  {} routeur(s) sur le compte pour {} modèle(s) servi(s) : \
         déduction impossible, plus bas plafond TPM appliqué à tous{}",
        routeurs.len(),
        modeles,
        precision
    );
}

impl Plafonds {
    /// Lit `/v1/me/info` et retient le plafond commun, celui qui sert quand le
    /// rang n'a pas pu rattacher les quotas à leurs modèles. Rend le délai
    /// avant le prochain relevé.
    pub async fn resoudre_tpm(&self) -> Duration {
        let declares = match self.lire_limites_compte().await {
            Ok(valeurs) => valeurs,
            Err(e) => {
                tracing::warn!("⚠  Plafonds TPM du compte illisibles : {:#}", e);
                return RELEVE_PLAFONDS_ECHEC;
            }
        };

        let (retenu, source) = plafond_applicable(&declares);

        let Ok(mut courant) = self.tpm.lock() else {
            return RELEVE_PLAFONDS;
        };
        if courant.map(|pose| pose.valeur) != retenu {
            // Rien à dire sur un compte hétérogène : c'est `deduire_plafonds`
            // qui sait si le rang a rattaché les quotas et qui parle alors.
            match retenu {
                Some(valeur) => tracing::info!(
                    "📉 Plafond TPM de repli relevé sur le compte : {} jetons/min",
                    valeur
                ),
                None => tracing::warn!("⚠  Aucun plafond TPM applicable, contrôle suspendu"),
            }
            *courant = retenu.map(|valeur| Pose {
                valeur,
                source,
                depuis: Instant::now(),
            });
        }
        RELEVE_PLAFONDS
    }

    /// Plafonds TPM appliqués au compte, lus sur `/v1/me/info`.
    async fn lire_limites_compte(&self) -> Result<Vec<u64>> {
        let url = crate::utils::joindre_url(&self.compte.url_base, "me/info");

        let reponse = self
            .compte
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.compte.cle))
            .timeout(TIMEOUT_ME_INFO)
            .send()
            .await
            .context("Appel de /me/info")?;

        // Une clé refusée est le seul échec que la page doit nommer : tout le
        // reste tient à Albert, celui-là tient à la configuration.
        self.noter_refus_cle(reponse.status().as_u16());

        let corps = reponse
            .error_for_status()
            .context("Statut de /me/info")?
            .text()
            .await
            .context("Lecture de /me/info")?;

        // Une seule analyse du corps : les quotas par routeur, que
        // `deduire_plafonds` rattachera aux modèles et les plafonds TPM
        // distincts qui en découlent pour le repli commun.
        let routeurs = quotas_par_routeur(&corps)?;
        let mut declares: Vec<u64> = routeurs.iter().filter_map(|r| r.tpm).collect();
        declares.sort_unstable();
        declares.dedup();

        self.retenir_routeurs(routeurs);
        Ok(declares)
    }
}

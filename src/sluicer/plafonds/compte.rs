//! Ce que le compte Albert déclare et comment le rattacher aux modèles.
//!
//! `/v1/limits` nomme le modèle de chaque quota. Avant elle, `/v1/me` donne
//! les quotas par `router_id` sans nommer le modèle. Chez Albert un modèle est
//! un routeur et les identifiants suivent l'ordre de création : le rang comble
//! ce trou, voir [`aligner`]. Le proxy essaie la première et retombe sur la
//! seconde tant qu'Albert ne la sert pas (404 sur la 0.9.2, le 2026-11-14).

use super::{
    Plafonds, Pose, QuotaRouteur, QuotasRouteurs, RELEVE_PLAFONDS, RELEVE_PLAFONDS_ECHEC,
    SOURCE_COMPTE, SOURCE_PRUDENT, TIMEOUT_ME_INFO,
};
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Les deux corps qui portent des quotas : `limits` pour `/v1/me`, `data`
/// pour `/v1/limits`. Un seul des deux est rempli.
#[derive(serde::Deserialize)]
struct InfoCompte {
    #[serde(default)]
    limits: Vec<LimiteCompte>,
    #[serde(default)]
    data: Vec<LimitesModele>,
}

/// Une limite du compte. `value` est nul quand la limite n'est pas appliquée.
#[derive(serde::Deserialize)]
struct LimiteCompte {
    #[serde(rename = "type")]
    genre: String,
    value: Option<u64>,
    /// Le routeur auquel la limite s'applique. `/v1/me` ne dit pas quel
    /// modèle c'est ; voir [`aligner`].
    #[serde(default)]
    router_id: u64,
}

/// Les limites d'un modèle dans `/v1/limits`, nommé par son identifiant de
/// `/v1/models`.
#[derive(serde::Deserialize)]
struct LimitesModele {
    router_id: u64,
    model: String,
    limits: Vec<LimiteCompte>,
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

/// Lit les plafonds d'un corps de `/v1/limits` ou de `/v1/me`, un par
/// routeur, triés par id. Seul le premier nomme les modèles.
pub fn quotas_par_routeur(corps: &str) -> Result<QuotasRouteurs> {
    let info: InfoCompte = serde_json::from_str(corps).context("Corps du compte")?;

    let mut par_routeur: HashMap<u64, QuotaRouteur> = HashMap::new();
    let mut poser = |routeur: u64, modele: Option<&str>, limite: LimiteCompte| {
        let entree = par_routeur.entry(routeur).or_default();
        entree.id = routeur;
        if let Some(nom) = modele {
            entree.modele = Some(nom.to_string());
        }
        match limite.genre.as_str() {
            "rpm" => entree.rpm = limite.value.map(|valeur| valeur as u32),
            "tpm" => entree.tpm = limite.value,
            "rpd" => entree.rpd = limite.value,
            "tpd" => entree.tpd = limite.value,
            _ => {}
        }
    };
    for limite in info.limits {
        poser(limite.router_id, None, limite);
    }
    for modele in info.data {
        for limite in modele.limits {
            poser(modele.router_id, Some(&modele.model), limite);
        }
    }

    let mut routeurs: QuotasRouteurs = par_routeur.into_values().collect();
    routeurs.sort_by_key(|routeur| routeur.id);
    Ok(routeurs)
}

/// Les modèles à zipper avec les routeurs quand `/v1/limits` les nomme :
/// chaque nom ramené à son nom canonique par la table des alias. `None` dès
/// qu'un routeur n'est pas nommé, et le rang reprend la main.
pub fn modeles_nommes(
    routeurs: &QuotasRouteurs,
    noms: &[(String, Vec<String>)],
) -> Option<Vec<String>> {
    routeurs
        .iter()
        .map(|routeur| {
            let nom = routeur.modele.as_deref()?;
            Some(
                noms.iter()
                    .find(|(canonique, autres)| canonique == nom || autres.iter().any(|a| a == nom))
                    .map(|(canonique, _)| canonique.clone())
                    .unwrap_or_else(|| nom.to_string()),
            )
        })
        .collect()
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
    /// Lit les quotas du compte et retient le plafond commun, celui qui sert
    /// quand rien n'a pu rattacher les quotas à leurs modèles. Rend le délai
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

    /// Plafonds TPM appliqués au compte : `/v1/limits`, sinon `/v1/me`.
    async fn lire_limites_compte(&self) -> Result<Vec<u64>> {
        let corps = match self.lire_route_compte("limits").await? {
            Some(corps) => corps,
            None => self
                .lire_route_compte("me")
                .await?
                .context("Statut de /me : 404")?,
        };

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

    /// Le corps d'une route du compte, `None` quand Albert ne la sert pas.
    async fn lire_route_compte(&self, route: &str) -> Result<Option<String>> {
        let url = crate::utils::joindre_url(&self.compte.url_base, route);

        let reponse = self
            .compte
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.compte.cle))
            .timeout(TIMEOUT_ME_INFO)
            .send()
            .await
            .with_context(|| format!("Appel de /{route}"))?;

        // Une clé refusée est le seul échec que la page doit nommer : tout le
        // reste tient à Albert, celui-là tient à la configuration.
        self.noter_refus_cle(reponse.status().as_u16());
        if reponse.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }

        let corps = reponse
            .error_for_status()
            .with_context(|| format!("Statut de /{route}"))?
            .text()
            .await
            .with_context(|| format!("Lecture de /{route}"))?;
        Ok(Some(corps))
    }
}

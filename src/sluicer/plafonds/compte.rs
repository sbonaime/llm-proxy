//! Ce que le compte Albert déclare, et comment le rattacher aux modèles.
//!
//! `/v1/me/info` donne les quotas par `router_id` sans nommer le modèle. Chez
//! Albert un modèle est un routeur et les identifiants suivent l'ordre de
//! création : le rang comble ce trou, voir [`aligner`].

use super::{QuotasRouteurs, SOURCE_COMPTE, SOURCE_PRUDENT};
use anyhow::{Context, Result};
use std::collections::HashMap;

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

/// Le plafond applicable à tous les modèles, s'il n'y en a qu'un.
///
/// Deux valeurs ou plus, aucune attribution n'est possible : le compte ne dit
/// pas quel routeur sert quel modèle.
pub fn plafond_unique(declares: &[u64]) -> Option<u64> {
    match declares {
        [unique] => Some(*unique),
        _ => None,
    }
}

/// Le plafond à appliquer et d'où il vient.
///
/// Plusieurs plafonds et rien pour dire lequel va à quel modèle : le plus bas
/// ne fera jamais déborder le vrai. Il bride les modèles mieux dotés, mais un
/// contrôle trop serré coûte de l'attente là où l'absence de contrôle coûte des
/// 429.
pub fn plafond_applicable(declares: &[u64]) -> (Option<u64>, &'static str) {
    match plafond_unique(declares) {
        Some(valeur) => (Some(valeur), SOURCE_COMPTE),
        None => (declares.iter().copied().min(), SOURCE_PRUDENT),
    }
}

/// Lit les plafonds du corps de `/me/info`, un par routeur, triés par id.
pub fn quotas_par_routeur(corps: &str) -> Result<QuotasRouteurs> {
    let info: InfoCompte = serde_json::from_str(corps).context("Corps de /me/info")?;

    let mut par_routeur: HashMap<u64, (Option<u32>, Option<u64>)> = HashMap::new();
    for limite in info.limits {
        let entree = par_routeur.entry(limite.router_id).or_insert((None, None));
        match limite.genre.as_str() {
            "rpm" => entree.0 = limite.value.map(|valeur| valeur as u32),
            "tpm" => entree.1 = limite.value,
            _ => {}
        }
    }

    let mut routeurs: QuotasRouteurs = par_routeur
        .into_iter()
        .map(|(id, (rpm, tpm))| (id, rpm, tpm))
        .collect();
    routeurs.sort_by_key(|(id, _, _)| *id);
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
    grandeur: impl Fn(&(u64, Option<u32>, Option<u64>)) -> Option<T>,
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

/// Les plafonds TPM distincts déclarés par le compte, triés.
pub fn tpm_declares(corps: &str) -> Result<Vec<u64>> {
    let info: InfoCompte = serde_json::from_str(corps).context("Corps de /me/info")?;

    let mut valeurs: Vec<u64> = info
        .limits
        .into_iter()
        .filter(|limite| limite.genre == "tpm")
        .filter_map(|limite| limite.value)
        .collect();
    valeurs.sort_unstable();
    valeurs.dedup();
    Ok(valeurs)
}

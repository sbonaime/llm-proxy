//! La lecture des variables d'environnement.
//!
//! Chaque fonction rend une valeur par défaut plutôt qu'une erreur : une
//! variable mal écrite est signalée dans le journal, elle n'empêche pas le
//! proxy de démarrer.

use std::collections::HashMap;
use std::env;

/// Lit une variable, en retombant sur `defaut` si elle est absente ou vide.
///
/// Vide vaut absente : `PASSTHROUGH_MODEL_PREFIX=` casserait le routage,
/// `starts_with("")` étant toujours vrai.
pub(crate) fn env_ou_defaut(name: &str, defaut: &str) -> String {
    match env::var(name) {
        Ok(valeur) if !valeur.trim().is_empty() => valeur,
        _ => defaut.to_string(),
    }
}

/// Parse une variable d'environnement booléenne avec des conventions tolérantes.
///
/// Accepte (insensible à la casse) `true`/`false`, `1`/`0`, `yes`/`no`, `on`/`off`.
/// Toute autre valeur ou variable absente → `default`.
pub(crate) fn parse_bool_env(name: &str, default: bool) -> bool {
    match env::var(name) {
        Ok(s) => match s.trim().to_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => true,
            "false" | "0" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

/// Lit un pourcentage entier, de 0 à 100. Hors bornes ou illisible, le défaut
/// est conservé et la valeur signalée.
pub(crate) fn parse_pourcentage_env(name: &str, defaut: u8) -> u8 {
    let Ok(brut) = env::var(name) else {
        return defaut;
    };

    match brut.trim().parse::<u8>() {
        Ok(pourcent) if pourcent <= 100 => pourcent,
        _ => {
            tracing::warn!(
                "⚠  {}='{}' ignoré (attendu : un entier de 0 à 100), valeur par défaut de {} conservée",
                name,
                brut,
                defaut
            );
            defaut
        }
    }
}

/// Lit `modele:valeur,...`, une entrée mal formée signalée et sautée.
///
/// `rsplit_once` : un nom de modèle peut porter des deux-points.
pub(crate) fn parse_rpm_env(name: &str) -> HashMap<String, u32> {
    let Ok(brut) = env::var(name) else {
        return HashMap::new();
    };

    brut.split(',')
        .map(str::trim)
        .filter(|entree| !entree.is_empty())
        .filter_map(|entree| lire_plafond(name, entree))
        .collect()
}

/// Lit une entrée `modele:valeur` ou la signale et rend `None`.
fn lire_plafond(name: &str, entree: &str) -> Option<(String, u32)> {
    let Some((modele, valeur)) = entree.rsplit_once(':') else {
        tracing::warn!(
            "⚠  {}: entrée '{}' ignorée (attendu : modele:nombre)",
            name,
            entree
        );
        return None;
    };

    let modele = modele.trim();
    // Zéro exclu : il ne bloquerait pas le modèle, il ferait attendre chaque
    // requête sans fin.
    let plafond = valeur.trim().parse::<u32>().ok().filter(|&p| p > 0);
    match (modele.is_empty(), plafond) {
        (false, Some(plafond)) => Some((modele.to_string(), plafond)),
        _ => {
            tracing::warn!(
                "⚠  {}: entrée '{}' ignorée (attendu : modele:nombre, nombre supérieur à zéro)",
                name,
                entree
            );
            None
        }
    }
}

/// Lit `modele:alias,...`, une entrée mal formée signalée et sautée.
///
/// Coupé au dernier deux-points : un nom de modèle peut en porter.
pub(crate) fn parse_alias_env(name: &str) -> HashMap<String, String> {
    env::var(name)
        .map(|brut| lire_alias(name, &brut))
        .unwrap_or_default()
}

fn lire_alias(name: &str, brut: &str) -> HashMap<String, String> {
    let mut alias = HashMap::new();
    for entree in brut.split(',').map(str::trim) {
        if entree.is_empty() {
            continue;
        }
        let (modele, nom) = entree.rsplit_once(':').unwrap_or(("", ""));
        let (nom, modele) = (nom.trim(), modele.trim());
        if nom.is_empty() || modele.is_empty() {
            tracing::warn!(
                "⚠  {}: entrée '{}' ignorée (attendu : modele:alias)",
                name,
                entree
            );
            continue;
        }
        alias.insert(nom.to_string(), modele.to_string());
    }
    alias
}

/// Lit un nombre de jetons, `defaut` si absent, illisible ou nul.
///
/// Zéro est écarté : il couperait toutes les réponses.
pub(crate) fn parse_jetons_env(name: &str, defaut: u32) -> u32 {
    let Ok(brut) = env::var(name) else {
        return defaut;
    };

    match brut.trim().parse::<u32>() {
        Ok(jetons) if jetons > 0 => jetons,
        _ => {
            tracing::warn!(
                "⚠  {}='{}' ignoré (attendu : un nombre de jetons supérieur à zéro), valeur par défaut de {} conservée",
                name,
                brut,
                defaut
            );
            defaut
        }
    }
}

/// Lit une durée en secondes, `defaut` si absente, illisible ou nulle.
///
/// Zéro est écarté : chez `reqwest` il ne désactive pas le délai, il le rend
/// immédiat et une faute de frappe ferait échouer toutes les requêtes.
pub(crate) fn parse_duree_secondes_env(name: &str, defaut: u64) -> u64 {
    let Ok(brut) = env::var(name) else {
        return defaut;
    };

    match brut.trim().parse::<u64>() {
        Ok(secondes) if secondes > 0 => secondes,
        _ => {
            tracing::warn!(
                "⚠  {}='{}' ignoré (attendu : un nombre de secondes supérieur à zéro),                  valeur par défaut de {} s conservée",
                name,
                brut,
                defaut
            );
            defaut
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lire_alias_garde_les_paires_et_saute_le_reste() {
        let alias = lire_alias(
            "ALIAS_MODELES",
            " deepseek-v4-flash : flash , gemma-4-31b-it:g4-31b,qwen3:8b:q,seul,:x,y:",
        );
        assert_eq!(alias.len(), 3);
        assert_eq!(alias.get("q").map(String::as_str), Some("qwen3:8b"));
        assert_eq!(
            alias.get("flash").map(String::as_str),
            Some("deepseek-v4-flash")
        );
        assert_eq!(
            alias.get("g4-31b").map(String::as_str),
            Some("gemma-4-31b-it")
        );
    }
}

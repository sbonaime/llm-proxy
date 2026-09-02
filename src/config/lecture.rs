//! La lecture des variables d'environnement.
//!
//! Chaque fonction rend une valeur par défaut plutôt qu'une erreur : une
//! variable mal écrite est signalée dans le journal, elle n'empêche pas le
//! proxy de démarrer.

use std::collections::HashMap;
use std::env;

/// Lit une variable d'environnement en tombant sur `defaut` si elle est absente
/// OU vide (après trim).
///
/// Sans ce garde-fou, une variable définie mais vide (par ex.
/// `PASSTHROUGH_MODEL_PREFIX=`) écraserait la valeur par défaut par une chaîne
/// vide, ce qui casserait le routage (`starts_with("")` est toujours vrai).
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

/// Parse une durée en secondes depuis une variable d'environnement.
///
/// Revient à `defaut` si la variable est absente, illisible ou vaut zéro. Le
/// cas de zéro mérite d'être écarté : `Duration::from_secs(0)` ne désactive pas
/// le délai chez `reqwest`, il le rend immédiat, si bien qu'une faute de frappe
/// ferait échouer toutes les requêtes. Une valeur invalide est signalée, pour
/// qu'un réglage silencieusement ignoré ne se transforme pas en mystère.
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

/// Lit `modele:valeur,...`. Une entrée mal formée est signalée et sautée : un
/// plafond recopié de travers ne doit pas empêcher le démarrage.
///
/// `rsplit_once` et non `split_once` : un nom de modèle peut porter des
/// deux-points, la valeur est ce qui suit le dernier.
pub(crate) fn parse_rpm_env(name: &str) -> HashMap<String, u32> {
    let Ok(brut) = env::var(name) else {
        return HashMap::new();
    };

    brut.split(',')
        .map(str::trim)
        .filter(|entree| !entree.is_empty())
        .filter_map(|entree| {
            match entree.rsplit_once(':') {
                Some((modele, valeur)) => {
                    let modele = modele.trim();
                    // Zéro exclu : il ne bloquerait pas le modèle, il ferait
                    // attendre chaque requête sans fin.
                    match (modele.is_empty(), valeur.trim().parse::<u32>()) {
                        (false, Ok(plafond)) if plafond > 0 => {
                            Some((modele.to_string(), plafond))
                        }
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
                None => {
                    tracing::warn!(
                        "⚠  {}: entrée '{}' ignorée (attendu : modele:nombre)",
                        name,
                        entree
                    );
                    None
                }
            }
        })
        .collect()
}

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

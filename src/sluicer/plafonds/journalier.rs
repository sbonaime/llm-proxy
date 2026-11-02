//! Les quotas journaliers : requêtes et jetons par jour.
//!
//! Appris des refus et des en-têtes, sans péremption : ils ne bougent qu'avec
//! le compte.

use super::par_modele::{annoncer, valeurs};
use super::{Plafonds, Pose, SOURCE_COMPTE, SOURCE_ENTETES, SOURCE_REFUS};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

/// Retient un quota journalier dans sa table. Rend vrai si la valeur est
/// nouvelle.
fn retenir(
    table: &Mutex<HashMap<String, Pose>>,
    modele: &str,
    plafond: u64,
    source: &'static str,
) -> bool {
    let Ok(mut table) = table.lock() else {
        return false;
    };
    let connu = table.get(modele).copied();
    if let Some(pose) = connu {
        if pose.source == SOURCE_COMPTE && pose.valeur != plafond {
            tracing::warn!(
                "⚠  Quota du jour de {} : le compte annonce {}, Albert applique {}, rang faux ?",
                modele,
                pose.valeur,
                plafond
            );
        }
    }
    table.insert(
        modele.to_string(),
        Pose {
            valeur: plafond,
            source,
            depuis: Instant::now(),
        },
    );
    connu.map(|pose| pose.valeur) != Some(plafond)
}

/// Les quotas d'une table, triés par modèle, pour la page d'état.
fn poses(table: &Mutex<HashMap<String, Pose>>) -> Vec<(String, Pose)> {
    let Ok(table) = table.lock() else {
        return Vec::new();
    };
    let mut connus: Vec<(String, Pose)> = table
        .iter()
        .map(|(modele, pose)| (modele.clone(), *pose))
        .collect();
    connus.sort_by(|a, b| a.0.cmp(&b.0));
    connus
}

/// Pose les quotas déduits du compte, sans toucher à ceux qu'un refus a appris.
///
/// Le refus l'emporte : il dit ce qu'Albert applique vraiment, là où la valeur
/// du compte dépend d'un rattachement par rang qui peut être faux.
fn poser_compte(
    table: &Mutex<HashMap<String, Pose>>,
    deduits: Option<HashMap<String, u64>>,
    grandeur: &str,
) {
    let Ok(mut table) = table.lock() else {
        return;
    };
    let ancien = valeurs(&table);
    table.retain(|_, pose| pose.source != SOURCE_COMPTE);

    for (modele, valeur) in deduits.unwrap_or_default() {
        if table.contains_key(&modele) {
            continue;
        }
        table.insert(
            modele,
            Pose {
                valeur,
                source: SOURCE_COMPTE,
                depuis: Instant::now(),
            },
        );
    }
    annoncer(&valeurs(&table), &ancien, "🗓", grandeur);
}

impl Plafonds {
    /// Pose les quotas de requêtes du jour rattachés aux modèles par le rang.
    pub fn poser_rpd_compte(&self, deduits: Option<HashMap<String, u64>>) {
        poser_compte(&self.rpd, deduits, "RPD");
    }

    /// Pose les quotas de jetons du jour rattachés aux modèles par le rang.
    pub fn poser_tpd_compte(&self, deduits: Option<HashMap<String, u64>>) {
        poser_compte(&self.tpd, deduits, "TPD");
    }

    /// Retient le quota de requêtes du jour cité par un refus.
    pub fn retenir_rpd(&self, modele: &str, plafond: u64) -> bool {
        retenir(&self.rpd, modele, plafond, SOURCE_REFUS)
    }

    /// Retient le quota de jetons du jour cité par un refus.
    pub fn retenir_tpd(&self, modele: &str, plafond: u64) -> bool {
        retenir(&self.tpd, modele, plafond, SOURCE_REFUS)
    }

    /// Retient le quota de requêtes du jour lu dans les en-têtes.
    pub fn lire_rpd(&self, modele: &str, plafond: u64) -> bool {
        retenir(&self.rpd, modele, plafond, SOURCE_ENTETES)
    }

    /// Retient le quota de jetons du jour lu dans les en-têtes.
    pub fn lire_tpd(&self, modele: &str, plafond: u64) -> bool {
        retenir(&self.tpd, modele, plafond, SOURCE_ENTETES)
    }

    pub fn rpd_poses(&self) -> Vec<(String, Pose)> {
        poses(&self.rpd)
    }

    pub fn tpd_poses(&self) -> Vec<(String, Pose)> {
        poses(&self.tpd)
    }
}

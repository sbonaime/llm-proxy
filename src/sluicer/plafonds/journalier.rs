//! Les quotas journaliers : requêtes et jetons par jour.
//!
//! Appris des refus, comme les plafonds par minute, mais sans péremption : ils
//! ne bougent qu'avec le compte et un refus journalier est rare. Le rang du
//! compte ne les déduit pas non plus, `/v1/me/info` les donnant par routeur
//! comme le reste mais sans qu'on ait eu de refus pour les vérifier.

use super::{Plafonds, Pose, SOURCE_REFUS};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

/// Retient un quota journalier dans sa table. Rend vrai si la valeur est
/// nouvelle.
fn retenir(table: &Mutex<HashMap<String, Pose>>, modele: &str, plafond: u64) -> bool {
    let Ok(mut table) = table.lock() else {
        return false;
    };
    let connu = table.get(modele).map(|pose| pose.valeur);
    table.insert(
        modele.to_string(),
        Pose {
            valeur: plafond,
            source: SOURCE_REFUS,
            depuis: Instant::now(),
        },
    );
    connu != Some(plafond)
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

impl Plafonds {
    /// Retient le quota de requêtes du jour cité par un refus.
    pub fn retenir_rpd(&self, modele: &str, plafond: u64) -> bool {
        retenir(&self.rpd, modele, plafond)
    }

    /// Retient le quota de jetons du jour cité par un refus.
    pub fn retenir_tpd(&self, modele: &str, plafond: u64) -> bool {
        retenir(&self.tpd, modele, plafond)
    }

    pub fn rpd_poses(&self) -> Vec<(String, Pose)> {
        poses(&self.rpd)
    }

    pub fn tpd_poses(&self) -> Vec<(String, Pose)> {
        poses(&self.tpd)
    }
}

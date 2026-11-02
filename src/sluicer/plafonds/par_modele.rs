//! Un plafond par modèle, avec ses trois provenances.
//!
//! Même mécanique pour les requêtes et pour les jetons : seule la grandeur
//! change. [`super::Plafonds`] en tient une par grandeur et décide de son
//! propre repli quand aucune des trois ne parle.

use super::{Pose, PEREMPTION, SOURCE_COMPTE, SOURCE_CONFIG, SOURCE_ENTETES, SOURCE_REFUS};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
#[cfg(test)]
use std::time::Duration;
use std::time::Instant;

/// La valeur de chaque pose, sans sa provenance ni sa date : de quoi comparer
/// deux états de la table.
pub(super) fn valeurs(table: &HashMap<String, Pose>) -> HashMap<String, u64> {
    table
        .iter()
        .map(|(modele, pose)| (modele.clone(), pose.valeur))
        .collect()
}

/// Annonce la table déduite quand elle change. Le silence est voulu sinon : le
/// relevé repasse toutes les six heures et rendrait le journal illisible.
pub(super) fn annoncer(
    nouveau: &HashMap<String, u64>,
    ancien: &HashMap<String, u64>,
    icone: &str,
    grandeur: &str,
) {
    if nouveau.is_empty() || nouveau == ancien {
        return;
    }
    let mut lignes: Vec<String> = nouveau
        .iter()
        .map(|(modele, valeur)| format!("{}={}", modele, valeur))
        .collect();
    lignes.sort();
    tracing::info!(
        "{} Plafonds {} déduits du compte : {}",
        icone,
        grandeur,
        lignes.join(", ")
    );
}

/// Un plafond par modèle, avec ses trois provenances.
///
/// Même chaîne pour les requêtes et pour les jetons : le refus l'emporte tant
/// qu'il est frais, sinon la valeur posée à la main, sinon celle déduite du
/// compte. Rien en dessous, l'appelant décide de son propre repli.
#[derive(Clone)]
pub struct PlafondParModele {
    /// Appris d'un refus, périmé au bout d'une heure : Albert change ses quotas
    /// sans préavis.
    appris: Arc<Mutex<HashMap<String, Pose>>>,
    /// Déduit du compte par rang de création, recalculé à chaque relevé.
    compte: Arc<Mutex<HashMap<String, Pose>>>,
    /// Posé à la main, jamais périmé : c'est une correction délibérée.
    config: Arc<HashMap<String, Pose>>,
}

impl PlafondParModele {
    pub fn new(config: HashMap<String, u64>) -> Self {
        PlafondParModele {
            appris: Arc::new(Mutex::new(HashMap::new())),
            compte: Arc::new(Mutex::new(HashMap::new())),
            config: Arc::new(
                config
                    .into_iter()
                    .map(|(modele, valeur)| {
                        (
                            modele,
                            Pose {
                                valeur,
                                source: SOURCE_CONFIG,
                                depuis: Instant::now(),
                            },
                        )
                    })
                    .collect(),
            ),
        }
    }

    /// Le plafond qui décide pour ce modèle.
    pub fn connu(&self, modele: &str) -> Option<u64> {
        self.pose(modele).map(|pose| pose.valeur)
    }

    /// La seule valeur apprise d'un refus, tant qu'elle est récente.
    pub fn appris(&self, modele: &str) -> Option<u64> {
        let table = self.appris.lock().ok()?;
        table
            .get(modele)
            .filter(|pose| pose.depuis.elapsed() < PEREMPTION)
            .map(|pose| pose.valeur)
    }

    /// La seule valeur déduite du compte, sans les autres provenances.
    pub fn deduit(&self, modele: &str) -> Option<u64> {
        Some(self.compte.lock().ok()?.get(modele)?.valeur)
    }

    fn pose(&self, modele: &str) -> Option<Pose> {
        let appris = self.appris.lock().ok().and_then(|table| {
            table
                .get(modele)
                .filter(|pose| pose.depuis.elapsed() < PEREMPTION)
                .copied()
        });
        appris.or_else(|| self.repli(modele))
    }

    /// Ce qui reste quand aucun refus frais ne parle.
    fn repli(&self, modele: &str) -> Option<Pose> {
        if let Some(pose) = self.config.get(modele) {
            return Some(*pose);
        }
        self.compte.lock().ok()?.get(modele).copied()
    }

    /// Retient la valeur citée par un refus. Rend vrai si elle est nouvelle.
    pub fn retenir(&self, modele: &str, valeur: u64, grandeur: &str) -> bool {
        let Ok(mut table) = self.appris.lock() else {
            return false;
        };
        // Le repli compte comme connu : sans lui, un premier refus citant la
        // valeur du repli s'annoncerait comme un nouveau plafond.
        let repli = self.repli(modele);
        let connu = table
            .get(modele)
            .filter(|pose| pose.depuis.elapsed() < PEREMPTION)
            .copied()
            .or(repli)
            .map(|pose| pose.valeur);

        // Un refus qui contredit la déduction prouve qu'au moins un rang est
        // faux. Le refus l'emporte pour ce modèle ; le reste de la table est
        // probablement bon, on ne la jette pas.
        if let Some(pose) = repli {
            if pose.source == SOURCE_COMPTE && pose.valeur != valeur {
                tracing::warn!(
                    "⚠  Plafond {} déduit du compte contredit par un refus sur {} : {} contre {}",
                    grandeur,
                    modele,
                    pose.valeur,
                    valeur
                );
            }
        }
        table.insert(
            modele.to_string(),
            Pose {
                valeur,
                source: SOURCE_REFUS,
                depuis: Instant::now(),
            },
        );
        connu != Some(valeur)
    }

    /// Pose la valeur lue dans les en-têtes d'Albert, sans la comparer au
    /// repli : elle arrive à chaque réponse. Rend vrai si elle change.
    pub fn lire(&self, modele: &str, valeur: u64) -> bool {
        let nouvelle = self.appris(modele) != Some(valeur);
        self.relever(modele, valeur, SOURCE_ENTETES);
        nouvelle
    }

    /// Pose une valeur observée, sans la comparer au repli : le trafic accepté
    /// prouve que le plafond est au moins celui-là.
    pub fn relever(&self, modele: &str, valeur: u64, source: &'static str) {
        let Ok(mut table) = self.appris.lock() else {
            return;
        };
        table.insert(
            modele.to_string(),
            Pose {
                valeur,
                source,
                depuis: Instant::now(),
            },
        );
    }

    /// Les plafonds qui décident, par modèle, pour la page d'état.
    pub fn poses(&self) -> Vec<(String, Pose)> {
        let mut noms: Vec<String> = self.config.keys().cloned().collect();
        if let Ok(table) = self.compte.lock() {
            noms.extend(table.keys().cloned());
        }
        if let Ok(table) = self.appris.lock() {
            noms.extend(
                table
                    .iter()
                    .filter(|(_, pose)| pose.depuis.elapsed() < PEREMPTION)
                    .map(|(modele, _)| modele.clone()),
            );
        }
        noms.sort();
        noms.dedup();
        let mut poses: Vec<(String, Pose)> = noms
            .into_iter()
            .filter_map(|modele| self.pose(&modele).map(|pose| (modele, pose)))
            .collect();
        poses.sort_by(|a, b| a.0.cmp(&b.0));
        poses
    }

    /// Remplace la table déduite et annonce ce qui a changé.
    pub fn poser_compte(&self, deduits: Option<HashMap<String, u64>>, icone: &str, grandeur: &str) {
        let Ok(mut table) = self.compte.lock() else {
            return;
        };
        let ancien = valeurs(&table);
        *table = deduits
            .unwrap_or_default()
            .into_iter()
            .map(|(modele, valeur)| {
                (
                    modele,
                    Pose {
                        valeur,
                        source: SOURCE_COMPTE,
                        depuis: Instant::now(),
                    },
                )
            })
            .collect();
        annoncer(&valeurs(&table), &ancien, icone, grandeur);
    }

    /// Vieillit le plafond appris au-delà de la péremption, pour les tests :
    /// l'horloge ne se remonte pas.
    #[cfg(test)]
    pub fn perimer(&self, modele: &str) {
        let mut table = self.appris.lock().expect("verrou des plafonds");
        if let Some(pose) = table.get_mut(modele) {
            pose.depuis = pose
                .depuis
                .checked_sub(PEREMPTION + Duration::from_secs(1))
                .expect("horloge trop jeune pour le test");
        }
    }
}

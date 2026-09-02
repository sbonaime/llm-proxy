//! Ce qu'un rechargement change, dit dans le journal.
//!
//! Une fenêtre qui bouge en silence est justement ce que la péremption sert à
//! rattraper : elle doit se lire.

use super::ModeleDeclare;
use std::collections::HashSet;

/// Dit dans le journal ce qu'un chargement change par rapport au précédent.
///
/// Un rechargement qui ne dit rien laisserait une fenêtre bouger en silence,
/// alors que c'est justement ce que la péremption sert à rattraper.
pub(super) fn journaliser_rechargement(
    avant: &[ModeleDeclare],
    corriges: &HashSet<String>,
    apres: &[ModeleDeclare],
) {
    if avant.is_empty() {
        tracing::info!(
            "📊 Fenêtres de contexte chargées ({} modèle(s))",
            apres.len()
        );
        return;
    }

    for (alerte, ligne) in ecarts(avant, corriges, apres) {
        if alerte {
            tracing::warn!("{}", ligne);
        } else {
            tracing::info!("{}", ligne);
        }
    }

    tracing::info!(
        "📊 Fenêtres de contexte revalidées ({} modèle(s))",
        apres.len()
    );
}

/// Les changements entre deux chargements, un par ligne, `true` en tête pour
/// ceux qui méritent une alerte.
pub(super) fn ecarts(
    avant: &[ModeleDeclare],
    corriges: &HashSet<String>,
    apres: &[ModeleDeclare],
) -> Vec<(bool, String)> {
    let mut lignes = Vec::new();

    for modele in apres {
        match avant.iter().find(|ancien| ancien.nom == modele.nom) {
            None => lignes.push((
                false,
                format!(
                    "📊 Modèle apparu : {} ({} tokens)",
                    modele.nom, modele.fenetre
                ),
            )),
            Some(ancien) if ancien.fenetre == modele.fenetre => {}
            // Une correction perdue fait remonter la fenêtre à une valeur
            // qu'Albert a déjà refusée : c'est le seul écart qui alerte.
            Some(ancien) if corriges.contains(&modele.nom) => lignes.push((
                true,
                format!(
                    "📊 Correction de {} oubliée au rechargement : {} -> {} tokens, \
                     réapprise au prochain refus d'Albert.",
                    modele.nom, ancien.fenetre, modele.fenetre
                ),
            )),
            Some(ancien) => lignes.push((
                false,
                format!(
                    "📊 Fenêtre de {} : {} -> {} tokens",
                    modele.nom, ancien.fenetre, modele.fenetre
                ),
            )),
        }
    }

    for ancien in avant {
        if !apres.iter().any(|modele| modele.nom == ancien.nom) {
            lignes.push((false, format!("📊 Modèle disparu : {}", ancien.nom)));
        }
    }

    lignes
}

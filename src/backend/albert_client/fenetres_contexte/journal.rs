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

/// Les alias dont le modèle amont a changé.
///
/// La comparaison porte sur les autres noms, pas sur la fenêtre : Albert
/// réaffecte un alias sans changer ce qu'il déclare.
pub(super) fn reaffectes(avant: &[ModeleDeclare], apres: &[ModeleDeclare]) -> Vec<Reaffectation> {
    let mut changes = Vec::new();

    for modele in apres {
        let Some(ancien) = avant.iter().find(|ancien| ancien.nom == modele.nom) else {
            continue;
        };
        let (anciens, nouveaux) = (tries(&ancien.autres_noms), tries(&modele.autres_noms));
        if anciens != nouveaux {
            changes.push(Reaffectation {
                alias: modele.nom.clone(),
                anciens,
                nouveaux,
            });
        }
    }

    changes
}

/// Un alias stable passé d'un modèle amont à un autre.
pub(super) struct Reaffectation {
    pub alias: String,
    pub anciens: Vec<String>,
    pub nouveaux: Vec<String>,
}

/// Les noms d'un modèle, triés : `/v1/models` ne garantit pas leur ordre.
fn tries(noms: &[String]) -> Vec<String> {
    let mut tries = noms.to_vec();
    tries.sort();
    tries
}

/// Une fenêtre telle que le journal l'écrit, "aucune" quand Albert n'en
/// annonce pas.
fn en_texte(fenetre: Option<u32>) -> String {
    fenetre.map_or_else(|| "aucune".to_string(), |jetons| jetons.to_string())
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
                match modele.fenetre {
                    Some(fenetre) => {
                        format!("📊 Modèle apparu : {} ({fenetre} tokens)", modele.nom)
                    }
                    None => format!("📊 Modèle apparu : {}", modele.nom),
                },
            )),
            Some(ancien) if ancien.fenetre == modele.fenetre => {}
            // Une correction perdue fait remonter la fenêtre à une valeur
            // qu'Albert a déjà refusée : alerte.
            Some(ancien) if corriges.contains(&modele.nom) => lignes.push((
                true,
                format!(
                    "📊 Correction de {} oubliée au rechargement : {} -> {} tokens, \
                     réapprise au prochain refus d'Albert.",
                    modele.nom,
                    en_texte(ancien.fenetre),
                    en_texte(modele.fenetre)
                ),
            )),
            Some(ancien) => lignes.push((
                false,
                format!(
                    "📊 Fenêtre de {} : {} -> {} tokens",
                    modele.nom,
                    en_texte(ancien.fenetre),
                    en_texte(modele.fenetre)
                ),
            )),
        }
    }

    for ancien in avant {
        if !apres.iter().any(|modele| modele.nom == ancien.nom) {
            lignes.push((true, format!("📊 Modèle disparu : {}", ancien.nom)));
        }
    }

    lignes
}

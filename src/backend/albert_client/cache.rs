//! Cache disque des embeddings et du rerank : même route, même corps, même
//! réponse, sans rappeler Albert. Une entrée par fichier dans `cache-relais/`,
//! à côté du `.env`. Remise à zéro : supprimer le dossier.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

/// Au-delà, les entrées les plus anciennes sont effacées.
pub(super) const ENTREES_MAX: usize = 5_000;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Entree {
    route: String,
    requete: String,
    pub reponse: String,
    /// `usage.prompt_tokens` de la réponse, ce qu'un rappel aurait coûté.
    pub jetons: u32,
}

/// Le fichier d'une requête. Le nom n'est qu'un index : l'entrée garde route
/// et corps, comparés au moment de servir.
// ponytail: clé sur le corps exact, deux clients qui sérialisent le même JSON
// autrement font deux entrées. DefaultHasher peut changer avec Rust : le cache
// repart alors de zéro, sans jamais servir une mauvaise réponse.
fn fichier(dossier: &Path, route: &str, corps: &[u8]) -> PathBuf {
    let mut hacheur = DefaultHasher::new();
    (route, corps).hash(&mut hacheur);
    dossier.join(format!("{:016x}.json", hacheur.finish()))
}

/// L'entrée de cette requête, si elle existe et se lit. Une entrée illisible
/// est ignorée : l'appel à Albert qui suit la réécrit.
pub(super) async fn lire(dossier: &Path, route: &str, corps: &[u8]) -> Option<Entree> {
    let texte = tokio::fs::read(fichier(dossier, route, corps)).await.ok()?;
    let entree: Entree = serde_json::from_slice(&texte).ok()?;
    (entree.route == route && entree.requete.as_bytes() == corps).then_some(entree)
}

/// Un seul écrivain à la fois : le temporaire et l'élagage sont partagés.
static VERROU: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Écrit l'entrée par renommage, puis efface les plus anciennes au-delà du
/// plafond. Bloquant : à appeler hors des tâches asynchrones.
pub(super) fn ecrire(
    dossier: &Path,
    route: &str,
    corps: &[u8],
    reponse: &[u8],
    jetons: u32,
) -> std::io::Result<()> {
    // Albert et le client parlent JSON : un corps qui n'est pas UTF-8 ne se garde pas.
    let (Ok(requete), Ok(reponse)) = (std::str::from_utf8(corps), std::str::from_utf8(reponse))
    else {
        return Ok(());
    };
    let entree = Entree {
        route: route.to_string(),
        requete: requete.to_string(),
        reponse: reponse.to_string(),
        jetons,
    };
    let texte = serde_json::to_string(&entree).map_err(std::io::Error::other)?;

    let _garde = VERROU.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(dossier)?;
    let chemin = fichier(dossier, route, corps);
    let temporaire = chemin.with_extension("tmp");
    std::fs::write(&temporaire, texte)?;
    std::fs::rename(&temporaire, &chemin)?;
    elaguer(dossier, ENTREES_MAX)
}

/// Garde les `max` entrées les plus récentes, par date de modification.
// ponytail: parcours du dossier à chaque écriture, quelques millisecondes à
// 5 000 entrées ; un index en mémoire si le plafond monte.
fn elaguer(dossier: &Path, max: usize) -> std::io::Result<()> {
    let mut entrees: Vec<_> = std::fs::read_dir(dossier)?
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if entrees.len() <= max {
        return Ok(());
    }
    entrees.sort();
    let excedent = entrees.len() - max;
    for (_, chemin) in &entrees[..excedent] {
        std::fs::remove_file(chemin)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;

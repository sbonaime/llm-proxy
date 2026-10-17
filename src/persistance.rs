//! Les cumuls de la page d'état survivent au redémarrage sous
//! `ETAT_PERSISTANT=true` : `etat.json`, à côté du `.env` chargé. Sans cette
//! variable, rien n'est lu ni écrit et les compteurs repartent de zéro.
//! Remise à zéro : supprimer le fichier, proxy arrêté.
//! Le cache des embeddings et du rerank vit au même endroit, dans `cache-relais/`.
//!
//! `fenetre.json` y vit aussi, hors de cette variable : la minute de quota en
//! cours, écrite à l'arrêt et reprise si elle a moins de 60 s. Sans elle, un
//! proxy relancé en pleine rafale repart aveugle et récolte des 429.

use crate::backend::albert_client::AlbertBackend;
use crate::backend::sante::Incident;
use crate::metriques;
use crate::sluicer::{CompteursRetenues, FenetreExportee, FENETRE_QUOTA};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

const VERSION: u32 = 1;
const NOM_FICHIER: &str = "etat.json";
const NOM_FENETRE: &str = "fenetre.json";
const DOSSIER_CACHE: &str = "cache-relais";
const PERIODE_ECRITURE: Duration = Duration::from_secs(60);

/// La minute de quota en cours, telle qu'elle part sur le disque.
#[derive(serde::Serialize, serde::Deserialize)]
struct FenetrePersistante {
    ecrit_unix: u64,
    fenetres: Vec<FenetreExportee>,
}

/// Secondes depuis l'époque, 0 si l'horloge est antérieure.
fn maintenant_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |ecart| ecart.as_secs())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Persistant {
    version: u32,
    compte_depuis: String,
    fonctionnement_secs: u64,
    metriques: metriques::Etat,
    retenues: CompteursRetenues,
    /// `default` : un `etat.json` d'avant s'y relit.
    #[serde(default)]
    incidents: Vec<Incident>,
}

/// Ce que la lecture a trouvé.
enum Lecture {
    Absent,
    Lu(Box<Persistant>),
    Illisible(String),
}

/// Reprend les cumuls, puis les écrit toutes les minutes s'ils ont changé.
/// Rend le chemin du fichier, à écrire une dernière fois à l'arrêt.
pub fn demarrer(backend: &AlbertBackend) -> Option<PathBuf> {
    let Some(dossier) = crate::config::fichier_config().and_then(Path::parent) else {
        info!(
            "💾 Aucun .env chargé : compteurs remis à zéro au redémarrage, embeddings sans cache"
        );
        return None;
    };
    let chemin = dossier.join(NOM_FICHIER);
    let cache = dossier.join(DOSSIER_CACHE);
    info!("🧭 Cache des embeddings et du rerank : {}", cache.display());
    backend.activer_cache(cache);

    // Avant la garde : la fenêtre est un état d'exploitation qui vit une
    // minute, pas une statistique. Elle ne dépend pas d'ETAT_PERSISTANT.
    reprendre_fenetre(backend, &dossier.join(NOM_FENETRE));

    // Le cache reste actif : seuls les cumuls sont coupés. Un `etat.json` déjà
    // là n'est ni lu ni écrit, il attend un retour à `true`.
    if !backend.config.etat_persistant {
        info!(
            "💾 ETAT_PERSISTANT=false : compteurs remis à zéro au redémarrage, \
             etat.json laissé en place"
        );
        return None;
    }

    let lu = charger(&chemin);
    backend.reprendre_retenues(lu.retenues);
    backend.reprendre_incidents(lu.incidents);
    let anterieur = Duration::from_secs(lu.fonctionnement_secs);
    backend
        .metriques()
        .reprendre(lu.metriques, lu.compte_depuis, anterieur);

    let tache = backend.clone();
    let cible = chemin.clone();
    tokio::spawn(async move {
        let mut derniere = None;
        loop {
            tokio::time::sleep(PERIODE_ECRITURE).await;
            // Le temps de fonctionnement bouge toujours : seuls les cumuls décident.
            let cumuls = sauvegarde(&tache).and_then(|p| {
                serde_json::to_string(&(&p.metriques, &p.retenues, &p.incidents)).ok()
            });
            if cumuls.is_some() && cumuls != derniere {
                ecrire_ou_signaler(&tache, &cible);
                derniere = cumuls;
            }
        }
    });
    Some(chemin)
}

/// Reprend la minute de quota écrite au dernier arrêt, puis efface le fichier.
/// Relais à usage unique : effacé qu'il serve ou non.
fn reprendre_fenetre(backend: &AlbertBackend, chemin: &Path) {
    let Ok(texte) = std::fs::read_to_string(chemin) else {
        return;
    };
    let _ = std::fs::remove_file(chemin);

    let Ok(lu) = serde_json::from_str::<FenetrePersistante>(&texte) else {
        warn!("🪟 fenetre.json illisible, ignoré");
        return;
    };

    let ecrit_depuis = Duration::from_secs(maintenant_unix().saturating_sub(lu.ecrit_unix));
    if ecrit_depuis >= FENETRE_QUOTA {
        return;
    }

    let (jetons, modeles) = backend.reprendre_fenetres(lu.fenetres, ecrit_depuis);
    if modeles > 0 {
        info!(
            "🪟 Fenêtre de la minute reprise : {} jetons sur {} modèle(s), écrite il y a {} s",
            jetons,
            modeles,
            ecrit_depuis.as_secs()
        );
    }
}

/// Écrit la minute de quota en cours, à l'arrêt. Rien à écrire, rien n'est créé.
pub fn ecrire_fenetre(backend: &AlbertBackend) {
    let Some(dossier) =
        crate::config::fichier_config().and_then(|f| f.parent().map(Path::to_owned))
    else {
        return;
    };
    let fenetres = backend.exporter_fenetres();
    if fenetres.is_empty() {
        return;
    }

    let contenu = FenetrePersistante {
        ecrit_unix: maintenant_unix(),
        fenetres,
    };
    match serde_json::to_string(&contenu) {
        Ok(texte) => {
            if let Err(erreur) = std::fs::write(dossier.join(NOM_FENETRE), texte) {
                warn!("🪟 fenetre.json non écrit : {}", erreur);
            }
        }
        Err(erreur) => warn!("🪟 fenêtre non sérialisable : {}", erreur),
    }
}

/// Écrit les cumuls, en journalisant un échec. Appelée aussi à l'arrêt.
pub fn ecrire_ou_signaler(backend: &AlbertBackend, chemin: &Path) {
    let Some(persistant) = sauvegarde(backend) else {
        return;
    };
    if let Err(erreur) = ecrire(chemin, &persistant) {
        let chemin = chemin.display();
        warn!("💾 Écriture de {} impossible : {}", chemin, erreur);
    }
}

fn sauvegarde(backend: &AlbertBackend) -> Option<Persistant> {
    let metriques = backend.metriques();
    Some(Persistant {
        version: VERSION,
        compte_depuis: metriques.compte_depuis()?.to_string(),
        fonctionnement_secs: metriques.fonctionnement_cumule().as_secs(),
        metriques: metriques.sauvegarde()?,
        retenues: backend.compteurs_retenues(),
        incidents: backend.incidents(),
    })
}

/// Le compte à reprendre : celui du fichier, sinon un neuf s'il est absent ou
/// illisible. Un fichier illisible est gardé en `etat.json.corrompu`.
/// Un compte neuf est écrit aussitôt : sa date survit à un arrêt brutal.
fn charger(chemin: &Path) -> Persistant {
    match lire(chemin) {
        Lecture::Lu(lu) => {
            let (chemin, depuis) = (chemin.display(), &lu.compte_depuis);
            info!("💾 Compteurs repris de {chemin} (depuis {depuis})");
            return *lu;
        }
        Lecture::Absent => {
            info!("💾 Nouveau compte, conservé dans {}", chemin.display());
        }
        Lecture::Illisible(motif) => {
            let ecarte = chemin.with_extension("json.corrompu");
            warn!(
                "💾 {} illisible ({}), nouveau compte ; ancien fichier gardé en {}",
                chemin.display(),
                motif,
                ecarte.display()
            );
            if let Err(erreur) = std::fs::rename(chemin, &ecarte) {
                warn!("💾 Renommage impossible : {}", erreur);
            }
        }
    }

    let neuf = Persistant {
        version: VERSION,
        compte_depuis: maintenant_rfc3339(),
        fonctionnement_secs: 0,
        metriques: Default::default(),
        retenues: Default::default(),
        incidents: Vec::new(),
    };
    if let Err(erreur) = ecrire(chemin, &neuf) {
        let chemin = chemin.display();
        warn!("💾 Écriture de {chemin} impossible : {erreur}");
    }
    neuf
}

fn lire(chemin: &Path) -> Lecture {
    let texte = match std::fs::read_to_string(chemin) {
        Ok(texte) => texte,
        Err(erreur) if erreur.kind() == std::io::ErrorKind::NotFound => return Lecture::Absent,
        Err(erreur) => return Lecture::Illisible(erreur.to_string()),
    };
    // La version d'abord : un autre format ne se lit pas champ par champ.
    #[derive(serde::Deserialize)]
    struct Entete {
        version: u32,
    }
    match serde_json::from_str::<Entete>(&texte) {
        Ok(entete) if entete.version != VERSION => {
            return Lecture::Illisible(format!("version {}", entete.version))
        }
        Err(erreur) => return Lecture::Illisible(erreur.to_string()),
        Ok(_) => {}
    }
    match serde_json::from_str(&texte) {
        Ok(persistant) => Lecture::Lu(Box::new(persistant)),
        Err(erreur) => Lecture::Illisible(erreur.to_string()),
    }
}

/// Un seul écrivain à la fois : la tâche des 60 s et l'arrêt partagent le temporaire.
static VERROU: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Écriture atomique : un fichier temporaire à côté, puis renommage.
fn ecrire(chemin: &Path, persistant: &Persistant) -> std::io::Result<()> {
    let _garde = VERROU.lock().unwrap_or_else(|e| e.into_inner());
    let texte = serde_json::to_string_pretty(persistant).map_err(std::io::Error::other)?;
    let temporaire = chemin.with_extension("json.tmp");
    std::fs::write(&temporaire, texte)?;
    std::fs::rename(&temporaire, chemin)
}

/// L'heure courante en RFC 3339, avec le formateur du journal.
fn maintenant_rfc3339() -> String {
    use tracing_subscriber::fmt::{format::Writer, time::FormatTime};
    let mut texte = String::new();
    let _ = tracing_subscriber::fmt::time::SystemTime.format_time(&mut Writer::new(&mut texte));
    texte
}

#[cfg(test)]
mod tests;

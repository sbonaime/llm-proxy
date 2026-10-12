//! `etat.json` : aller-retour, fichier absent, illisible, écriture atomique.

use super::*;
use crate::metriques::Metriques;

/// Un dossier vide, propre au test.
fn dossier() -> PathBuf {
    let dossier = std::env::temp_dir().join(format!("llm-proxy-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dossier).expect("dossier temporaire");
    dossier
}

fn fichiers(dossier: &Path) -> Vec<String> {
    let mut noms: Vec<String> = std::fs::read_dir(dossier)
        .expect("lecture du dossier")
        .filter_map(|entree| entree.ok())
        .map(|entree| entree.file_name().to_string_lossy().into_owned())
        .collect();
    noms.sort();
    noms
}

#[test]
fn les_cumuls_font_l_aller_retour() {
    let chemin = dossier().join(NOM_FICHIER);
    let avant = Metriques::new();
    avant.enregistrer_endpoint("/v1/messages");
    avant.enregistrer_endpoint("/v1/messages");
    avant.enregistrer_empreinte(0.5, 0.1);
    avant.enregistrer_cache(7);
    let retenues: CompteursRetenues = serde_json::from_value(serde_json::json!({
        "portillon": 3, "portillon_rpm": 0, "portillon_tpm": 0, "reprise": 0, "panne": 0,
        "spreader": 0, "total_ms": 0, "ms_retenue": 0, "ms_reprise": 0,
        "refus_apres_retenue": 0, "occupe_ms": 0
    }))
    .expect("compteurs");
    let persistant = Persistant {
        version: VERSION,
        compte_depuis: "2026-09-13T10:00:00Z".to_string(),
        fonctionnement_secs: 120,
        metriques: avant.sauvegarde().expect("cumuls"),
        retenues,
        incidents: vec![Incident {
            modele: "openweight-large".to_string(),
            statut: 503,
            motif: "indisponible".to_string(),
            debut_unix: 1_760_000_000,
            duree_secs: 90,
            tentatives: 5,
        }],
    };
    ecrire(&chemin, &persistant).expect("écriture");

    let lu = charger(&chemin);
    assert_eq!(lu.incidents, persistant.incidents);
    let relues = serde_json::to_value(&lu.retenues).expect("compteurs");
    assert_eq!(relues["portillon"], 3);
    let apres = Metriques::new();
    let anterieur = Duration::from_secs(lu.fonctionnement_secs);
    apres.reprendre(lu.metriques, lu.compte_depuis, anterieur);

    let vue = apres.instantane();
    assert_eq!(vue.endpoints.first().map(|e| e.total), Some(2));
    assert_eq!(vue.appels_avec_empreinte, 1);
    assert_eq!((vue.cache_appels, vue.cache_jetons), (1, 7));
    assert_eq!(vue.compte_depuis.as_deref(), Some("2026-09-13T10:00:00Z"));
    assert!(vue.fonctionnement_cumule_secs >= 120);
}

/// Un `etat.json` écrit avant le cache se relit, cumuls du cache à zéro.
#[test]
fn un_fichier_sans_cumuls_du_cache_se_relit() {
    let chemin = dossier().join(NOM_FICHIER);
    let persistant = charger(&chemin);
    let mut texte = serde_json::to_value(&persistant).expect("JSON");
    let metriques = texte["metriques"].as_object_mut().expect("metriques");
    assert!(metriques.remove("cache_appels").is_some());
    assert!(metriques.remove("cache_jetons").is_some());
    std::fs::write(&chemin, texte.to_string()).expect("écriture");

    assert!(matches!(lire(&chemin), Lecture::Lu(_)));
}

/// Le compte neuf est écrit tout de suite : sa date survit à un arrêt brutal.
#[test]
fn un_fichier_absent_donne_un_compte_neuf_ecrit() {
    let dossier = dossier();
    let chemin = dossier.join(NOM_FICHIER);
    let lu = charger(&chemin);

    assert_eq!(lu.fonctionnement_secs, 0);
    assert!(lu.compte_depuis.starts_with("20"), "{}", lu.compte_depuis);
    assert_eq!(fichiers(&dossier), vec!["etat.json"]);
    let relu = charger(&chemin);
    assert_eq!(relu.compte_depuis, lu.compte_depuis);
}

#[test]
fn un_fichier_illisible_est_mis_de_cote() {
    let dossier = dossier();
    let chemin = dossier.join(NOM_FICHIER);
    std::fs::write(&chemin, "{ pas du json").expect("écriture");

    let lu = charger(&chemin);

    assert_eq!(lu.fonctionnement_secs, 0);
    assert_eq!(fichiers(&dossier), vec!["etat.json", "etat.json.corrompu"]);
}

#[test]
fn une_autre_version_est_mise_de_cote() {
    let dossier = dossier();
    let chemin = dossier.join(NOM_FICHIER);
    std::fs::write(&chemin, r#"{"version": 2}"#).expect("écriture");

    let lu = charger(&chemin);

    assert_eq!(lu.fonctionnement_secs, 0);
    assert_eq!(fichiers(&dossier), vec!["etat.json", "etat.json.corrompu"]);
}

#[test]
fn l_ecriture_ne_laisse_que_le_fichier() {
    let dossier = dossier();
    let chemin = dossier.join(NOM_FICHIER);
    let persistant = charger(&chemin);

    ecrire(&chemin, &persistant).expect("première écriture");
    ecrire(&chemin, &persistant).expect("seconde écriture");

    assert_eq!(fichiers(&dossier), vec!["etat.json"]);
}

//! Le cache sur disque : lecture, corps différent, entrée corrompue, plafond.

use super::*;

fn dossier() -> PathBuf {
    std::env::temp_dir().join(format!("llm-proxy-cache-{}", uuid::Uuid::new_v4()))
}

const CORPS: &[u8] = br#"{"model":"openweight-embeddings","input":"bonjour"}"#;

#[tokio::test]
async fn une_entree_ecrite_se_relit() {
    let dossier = dossier();
    assert!(lire(&dossier, "embeddings", CORPS).await.is_none());

    ecrire(&dossier, "embeddings", CORPS, b"{\"data\":[]}", 42).expect("écriture");

    let entree = lire(&dossier, "embeddings", CORPS).await.expect("entrée");
    assert_eq!(entree.reponse, "{\"data\":[]}");
    assert_eq!(entree.jetons, 42);
    assert!(lire(&dossier, "rerank", CORPS).await.is_none());
}

#[tokio::test]
async fn un_octet_de_difference_ne_sert_pas_l_entree() {
    let dossier = dossier();
    ecrire(&dossier, "embeddings", CORPS, b"{}", 1).expect("écriture");

    let espace = br#"{"model":"openweight-embeddings", "input":"bonjour"}"#;
    assert!(lire(&dossier, "embeddings", espace).await.is_none());
}

/// Même nom de fichier, autre corps : une collision de hachage ne sert rien.
#[tokio::test]
async fn le_corps_est_compare_pas_seulement_le_nom() {
    let dossier = dossier();
    ecrire(&dossier, "embeddings", b"{\"autre\":1}", b"{}", 1).expect("écriture");
    let autre = fichier(&dossier, "embeddings", b"{\"autre\":1}");
    std::fs::rename(autre, fichier(&dossier, "embeddings", CORPS)).expect("renommage");

    assert!(lire(&dossier, "embeddings", CORPS).await.is_none());
}

#[tokio::test]
async fn une_entree_corrompue_est_ignoree_puis_reecrite() {
    let dossier = dossier();
    std::fs::create_dir_all(&dossier).expect("dossier");
    std::fs::write(fichier(&dossier, "embeddings", CORPS), "{tronqué").expect("écriture");
    assert!(lire(&dossier, "embeddings", CORPS).await.is_none());

    ecrire(&dossier, "embeddings", CORPS, b"{}", 3).expect("réécriture");
    assert!(lire(&dossier, "embeddings", CORPS).await.is_some());
}

#[test]
fn le_plafond_efface_la_plus_ancienne() {
    let dossier = dossier();
    for (n, age) in [(1, 30), (2, 20), (3, 10)] {
        let corps = format!("{{\"n\":{n}}}");
        ecrire(&dossier, "embeddings", corps.as_bytes(), b"{}", 0).expect("écriture");
        let date = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
        std::fs::File::options()
            .write(true)
            .open(fichier(&dossier, "embeddings", corps.as_bytes()))
            .and_then(|f| f.set_modified(date))
            .expect("date");
    }

    elaguer(&dossier, 2).expect("élagage");

    assert!(!fichier(&dossier, "embeddings", b"{\"n\":1}").exists());
    assert!(fichier(&dossier, "embeddings", b"{\"n\":2}").exists());
    assert!(fichier(&dossier, "embeddings", b"{\"n\":3}").exists());
}

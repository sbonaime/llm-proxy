//! La retenue de fin de réponse s'inscrit sous le nom de la fenêtre, pas sous
//! celui que le client a écrit : la page d'état les rapproche par ce nom.

use super::config_vers;
use crate::backend::albert_client::AlbertBackend;
use std::time::Duration;

#[tokio::test]
async fn la_retenue_porte_le_nom_de_la_fenetre() {
    let backend =
        AlbertBackend::new(config_vers("http://127.0.0.1:1/v1")).expect("backend de test");
    let place = backend
        .sluicer
        .attendre_sa_place("deepseek-v4-flash", "test", 100, 1)
        .await;

    let _garde = backend.retenir_spreader(&place, "lissage", Duration::from_secs(40));

    let en_cours = backend.sluicer.instantane().en_cours;
    assert_eq!(en_cours.len(), 1);
    assert_eq!(en_cours[0].modele, "deepseek-v4-flash");
}

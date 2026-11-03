//! Le rythme de la reprise sur panne et ce que la page d'état en montre.

use super::super::*;
use super::*;
use crate::backend::retry::classify::MAX_RETRIES;
use crate::backend::sante::SanteBackend;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Les délais réellement demandés au registre pendant une panne.
///
/// L'horloge ne sert à rien ici : `start_paused` saute jusqu'au prochain
/// minuteur, ceux du pool de connexions compris. Ce que la reprise passe à
/// `retenir_panne` est la même valeur que celle qu'elle dort. Et elle, elle
/// est exacte.
async fn delais_de_reprise(pannes: u64, palier: u64) -> (Vec<std::time::Duration>, usize) {
    let server = serveur_en_panne(pannes, 502).await;
    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();

    let vus: std::sync::Arc<std::sync::Mutex<Vec<std::time::Duration>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let journal = std::sync::Arc::clone(&vus);
    let retenir_panne = move |prevue: std::time::Duration| {
        if let Ok(mut delais) = journal.lock() {
            delais.push(prevue);
        }
        retenir_panne_de_test(prevue)
    };

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &metriques,
            sante: &SanteBackend::new(),
            sur_refus: &sans_refus,
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne,
            renvoyer: &sans_renvoi,
            intervalle_panne: std::time::Duration::from_secs(palier),
        },
    )
    .await;

    assert!(result.is_ok(), "la requête aurait dû finir par passer");
    let appels = server.received_requests().await.unwrap().len();
    let delais = vus.lock().expect("registre des délais lisible").clone();
    (delais, appels)
}

fn secondes(valeurs: &[u64]) -> Vec<std::time::Duration> {
    valeurs
        .iter()
        .map(|s| std::time::Duration::from_secs(*s))
        .collect()
}

/// Le coeur de la reprise sur panne : elle ne s'arrête pas à `MAX_RETRIES`, et
/// son délai se stabilise au palier au lieu de doubler sans fin.
#[tokio::test(start_paused = true)]
async fn la_reprise_sur_panne_depasse_le_plafond_du_429_et_tient_le_palier() {
    let (delais, appels) = delais_de_reprise(6, 60).await;

    // Les marches, puis le palier deux fois de suite.
    assert_eq!(delais, secondes(&[6, 12, 24, 48, 60, 60]));

    // 7 appels, là où le 429 aurait abandonné après MAX_RETRIES + 1 = 5.
    assert_eq!(appels, 7);
    assert!(appels > (MAX_RETRIES + 1) as usize);
}

/// Le palier vient de la configuration, pas d'une constante.
#[tokio::test(start_paused = true)]
async fn le_palier_de_panne_est_celui_de_la_configuration() {
    let (delais, _) = delais_de_reprise(5, 10).await;

    assert_eq!(delais, secondes(&[6, 12, 24, 48, 10]));
}

/// La page d'état doit pouvoir dire "Albert est en panne" entre deux requêtes.
/// Le motif est celui du champ `detail`, pas le JSON brut.
#[tokio::test(start_paused = true)]
async fn la_sante_porte_la_panne_pendant_la_reprise_puis_s_efface() {
    let corps = r#"{"detail":"Model is temporarily unavailable, please try again later."}"#;
    let server = serveur_en_panne_avec_corps(2, 503, corps).await;
    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();
    let sante = SanteBackend::new();

    // La santé se lit pendant l'attente : après coup, elle est déjà effacée.
    let vues = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let journal = std::sync::Arc::clone(&vues);
    let observee = sante.clone();
    let retenir_panne = move |prevue: std::time::Duration| {
        if let (Ok(mut relevees), Some(vue)) = (journal.lock(), observee.pour_modele(MODELE)) {
            relevees.push((vue.statut, vue.motif, vue.tentatives));
        }
        retenir_panne_de_test(prevue)
    };

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &metriques,
            sante: &sante,
            sur_refus: &sans_refus,
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne,
            renvoyer: &sans_renvoi,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert!(result.is_ok());

    let relevees = vues.lock().expect("relevés lisibles").clone();
    assert_eq!(
        relevees,
        vec![
            (
                503,
                "Model is temporarily unavailable, please try again later.".to_string(),
                1
            ),
            (
                503,
                "Model is temporarily unavailable, please try again later.".to_string(),
                2
            ),
        ]
    );

    // Albert a fini par répondre : plus de panne à afficher.
    assert!(sante.instantane().is_empty());
}

/// N'importe quelle réponse d'Albert efface la panne, refus compris : un 429
/// vient de son application, donc il est debout.
#[tokio::test(start_paused = true)]
async fn un_429_efface_la_panne() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(502).set_body_string("<h1>502</h1>"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"1 requests per day exceeded."})),
        )
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();
    let sante = SanteBackend::new();

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &metriques,
            sante: &sante,
            sur_refus: &sans_refus,
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            renvoyer: &sans_renvoi,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    // Le 429 "per day" fait abandonner, mais Albert a répondu.
    assert!(result.is_err());
    assert!(sante.instantane().is_empty());
}

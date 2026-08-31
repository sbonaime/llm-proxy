//! Tests de la boucle d'envoi et de la gestion des 429.

use super::*;
use crate::backend::retry::classify::{LimitKind, Resource, MAX_RETRIES};
use crate::backend::sante::SanteBackend;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Modèle témoin des tests, et son voisin pour vérifier l'isolation des
/// cooldowns.
const MODELE: &str = "openweight-large";
const AUTRE_MODELE: &str = "DeepSeek-V4-Flash";

fn empty_body() -> Bytes {
    Bytes::from_static(b"{}")
}

fn url_for(server: &MockServer) -> String {
    format!("{}/v1/chat/completions", server.uri())
}

/// Fenêtre de quota libre : la reprise dort son backoff, sans rallonge.
fn sans_attente() -> Option<std::time::Duration> {
    None
}

/// Le registre d'un sluicer isolé : la reprise y inscrit son sommeil, personne
/// ne le relit ici.
fn retenir_de_test(prevue: std::time::Duration) -> crate::sluicer::GardeAttente {
    crate::sluicer::Sluicer::pour_test().retenir_reprise("test", prevue)
}

fn en_tetes() -> EnTetes<'static> {
    EnTetes {
        auth_token: "tok",
        user_agent: "test/1.0 llm-proxy/0.0.0",
    }
}

#[tokio::test]
async fn execute_with_retry_success_first_try() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert_eq!(result.unwrap().text().await.unwrap(), "OK");
}

#[tokio::test(start_paused = true)]
async fn execute_with_retry_retry_then_success() {
    let server = MockServer::start().await;
    // 1ère réponse : 429, 2e : 200
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"10 requests per minute exceeded (remaining: 0)."})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert_eq!(result.unwrap().text().await.unwrap(), "OK");
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

/// Le backoff double à l'aveugle, la fenêtre de quota sait quand la place se
/// libère. Repartir avant sa réouverture ne ramène qu'un autre 429 : la reprise
/// doit dormir la plus longue des deux durées.
#[tokio::test(start_paused = true)]
async fn la_reprise_dort_le_maximum_du_backoff_et_de_la_fenetre() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"10 requests per minute exceeded (remaining: 0)."})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let depart = tokio::time::Instant::now();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| {},
            attente: &|| Some(std::time::Duration::from_secs(45)),
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert!(result.is_ok());
    assert!(
        depart.elapsed() >= std::time::Duration::from_secs(45),
        "la fenêtre commande, reçu {:?}",
        depart.elapsed()
    );
}

/// Un 429 absorbé par la reprise doit quand même rendre son corps : c'est la
/// seule source qui nomme le plafond RPM du modèle. Sans ça, la reprise
/// réussissait et le plafond n'était jamais appris.
#[tokio::test(start_paused = true)]
async fn le_corps_du_429_est_rendu_meme_quand_la_reprise_reussit() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"50 requests per minute exceeded (remaining: 0)."})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let corps_vus = std::sync::Mutex::new(Vec::<String>::new());
    let client = Client::new();
    let throttle = ThrottleState::new();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|corps| corps_vus.lock().unwrap().push(corps.to_string()),
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert!(result.is_ok(), "la reprise devait aboutir");
    let vus = corps_vus.lock().unwrap();
    assert_eq!(vus.len(), 1, "un seul refus, donc un seul corps");
    assert!(
        vus[0].contains("50 requests per minute exceeded"),
        "corps rendu : {}",
        vus[0]
    );
}

#[tokio::test(start_paused = true)]
async fn execute_with_retry_exhausted() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"10 requests per minute exceeded (remaining: 0)."})),
        )
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert!(result.is_err());
    // 1 appel initial + MAX_RETRIES tentatives = MAX_RETRIES+1 appels
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        (MAX_RETRIES + 1) as usize
    );
}

#[tokio::test]
async fn execute_with_retry_immediate_abandon_on_perday() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .set_body_json(json!({"detail":"500 requests per day exceeded (remaining: 0)."})),
        )
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert!(result.is_err());
    // Un seul appel : abandon immédiat, pas de retry
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
    // Le cooldown doit être armé (TPD reset au prochain minuit UTC), et sur
    // le seul modèle qui a reçu le 429.
    assert!(throttle.cooldown_remaining(MODELE).is_some());
    assert!(throttle.cooldown_remaining(AUTRE_MODELE).is_none());
}

#[tokio::test]
async fn execute_with_retry_cooldown_pre_flight_blocks() {
    let server = MockServer::start().await;
    // Aucun mock posé : si la requête atteint le serveur, elle échouera
    // mais on ne veut même pas qu'elle parte.

    let client = Client::new();
    let throttle = ThrottleState::new();
    // Arme le cooldown manuellement
    throttle.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert!(result.is_err());
    let err = result.unwrap_err().to_string();
    assert!(
        err.contains("cooldown"),
        "le message d'erreur doit mentionner cooldown, reçu: {}",
        err
    );
    // Aucune requête ne doit avoir atteint le serveur
    assert_eq!(server.received_requests().await.unwrap().len(), 0);
}

/// Un cooldown armé sur un modèle ne doit pas refuser les requêtes vers un
/// autre : depuis le 27 juillet 2026, `DeepSeek-V4-Flash` n'a plus de limite
/// journalière alors que les autres modèles gardent la leur.
#[tokio::test]
async fn execute_with_retry_cooldown_ne_bloque_pas_un_autre_modele() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = Client::new();
    let throttle = ThrottleState::new();
    // Le modèle de repli a épuisé son quota journalier.
    throttle.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        SuiviModele {
            model: AUTRE_MODELE,
            throttle: &throttle,
            metriques: &crate::metriques::Metriques::new(),
            sante: &SanteBackend::new(),
            sur_refus: &|_| {},
            attente: &sans_attente,
            retenir: &retenir_de_test,
            retenir_panne: &retenir_panne_de_test,
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    assert_eq!(result.unwrap().text().await.unwrap(), "OK");
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn execute_simple_no_retry_on_429() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(429).set_body_string("nope"))
        .mount(&server)
        .await;

    let client = Client::new();
    let result = execute_simple(&client, &url_for(&server), en_tetes(), empty_body()).await;

    assert!(result.is_err());
    // Une seule tentative, pas de retry
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn execute_simple_success() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;

    let client = Client::new();
    let result = execute_simple(&client, &url_for(&server), en_tetes(), empty_body()).await;

    assert_eq!(result.unwrap().text().await.unwrap(), "OK");
}

// ===============================================================
//  Pannes amont (502 / 503)
// ===============================================================

/// Palier des tests qui ne s'intéressent pas aux pannes.
const PALIER_PANNE_TEST: std::time::Duration = std::time::Duration::from_secs(60);

/// Rien à faire d'un corps de panne : il ne cite aucun plafond.
fn sans_refus(_corps: &str) {}

fn retenir_panne_de_test(prevue: std::time::Duration) -> crate::sluicer::GardeAttente {
    crate::sluicer::Sluicer::pour_test().retenir_panne("test", prevue)
}

fn suivi_de_panne<'a>(
    throttle: &'a ThrottleState,
    metriques: &'a crate::metriques::Metriques,
    sante: &'a SanteBackend,
    palier: std::time::Duration,
) -> SuiviModele<'a> {
    SuiviModele {
        model: MODELE,
        throttle,
        metriques,
        sante,
        sur_refus: &sans_refus,
        attente: &sans_attente,
        retenir: &retenir_de_test,
        retenir_panne: &retenir_panne_de_test,
        intervalle_panne: palier,
    }
}

/// Pose `combien` réponses `statut` portant `corps`, puis un 200.
async fn serveur_en_panne_avec_corps(combien: u64, statut: u16, corps: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(statut).set_body_string(corps))
        .up_to_n_times(combien)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;
    server
}

/// Pose `combien` réponses `statut`, puis un 200.
async fn serveur_en_panne(combien: u64, statut: u16) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(statut).set_body_string("<h1>502 Bad Gateway</h1>"))
        .up_to_n_times(combien)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;
    server
}

/// Le cas courant : Albert hoquette, la requête passe au bout de quelques
/// tentatives sans que le client voie l'échec.
#[tokio::test(start_paused = true)]
async fn une_panne_502_est_reprise_jusqu_a_ce_qu_albert_reponde() {
    let server = serveur_en_panne(3, 502).await;
    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();
    let sante = SanteBackend::new();

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        suivi_de_panne(
            &throttle,
            &metriques,
            &sante,
            std::time::Duration::from_secs(60),
        ),
    )
    .await;

    assert!(result.is_ok());
    assert_eq!(server.received_requests().await.unwrap().len(), 4);
}

/// Les délais réellement demandés au registre pendant une panne.
///
/// L'horloge ne sert à rien ici : `start_paused` saute jusqu'au prochain
/// minuteur, ceux du pool de connexions compris. Ce que la reprise passe à
/// `retenir_panne` est la même valeur que celle qu'elle dort, et elle, elle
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

#[tokio::test(start_paused = true)]
async fn un_503_est_repris_comme_un_502() {
    let server = serveur_en_panne(2, 503).await;
    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();
    let sante = SanteBackend::new();

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        suivi_de_panne(
            &throttle,
            &metriques,
            &sante,
            std::time::Duration::from_secs(60),
        ),
    )
    .await;

    assert!(result.is_ok());
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

/// Un 504 dit que le backend a reçu la requête : la reprendre la ferait
/// générer, et facturer, deux fois. Elle remonte donc telle quelle.
#[tokio::test(start_paused = true)]
async fn un_504_n_est_pas_repris() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(504).set_body_string("timeout"))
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
        suivi_de_panne(
            &throttle,
            &metriques,
            &sante,
            std::time::Duration::from_secs(60),
        ),
    )
    .await;

    assert!(result.is_err());
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

/// Le cooldown est indexé par modèle parce qu'un quota l'est. Une panne
/// d'infrastructure ne l'est pas : l'armer ferait refuser localement, avec un
/// 429 mensonger, un modèle qui n'y est pour rien.
#[tokio::test(start_paused = true)]
async fn une_panne_n_arme_aucun_cooldown() {
    let server = serveur_en_panne(3, 502).await;
    let client = Client::new();
    let throttle = ThrottleState::new();
    let metriques = crate::metriques::Metriques::new();
    let sante = SanteBackend::new();

    let result = execute_with_retry(
        &client,
        &url_for(&server),
        en_tetes(),
        empty_body(),
        suivi_de_panne(
            &throttle,
            &metriques,
            &sante,
            std::time::Duration::from_secs(60),
        ),
    )
    .await;

    assert!(result.is_ok());
    assert!(throttle.cooldown_remaining(MODELE).is_none());
    assert!(!throttle.was_recently_throttled(MODELE));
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
            intervalle_panne: PALIER_PANNE_TEST,
        },
    )
    .await;

    // Le 429 "per day" fait abandonner, mais Albert a répondu.
    assert!(result.is_err());
    assert!(sante.instantane().is_empty());
}

/// `RETRY_ENABLED=false` reste le coupe-circuit : une seule tentative.
#[tokio::test]
async fn execute_simple_ne_reprend_pas_une_panne() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(502).set_body_string("<h1>502 Bad Gateway</h1>"))
        .mount(&server)
        .await;

    let client = Client::new();
    let result = execute_simple(&client, &url_for(&server), en_tetes(), empty_body()).await;

    assert!(result.is_err());
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

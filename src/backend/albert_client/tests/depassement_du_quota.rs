//! Refus local en 400 d'une requête plus grosse que le quota d'une minute.

use super::config_vers;
use crate::backend::albert_client::AlbertBackend;
use crate::backend::StatusHint;
use crate::config::Config;
use crate::models::openai::{ContentPart, ImageUrl, Message, MessageContent};
use bytes::Bytes;
use reqwest::Client;
use serde_json::json;
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Backend de test, adresse morte : un appel qui dépasse le refus local
/// échoue vite (connexion refusée), sans jamais atteindre le réseau.
fn backend_avec_tpm(tpm: u64) -> AlbertBackend {
    let backend =
        AlbertBackend::new(config_vers("http://127.0.0.1:1/v1")).expect("backend de test");
    backend
        .sluicer
        .apprendre_du_refus("m", &format!("{} input tokens per minute exceeded", tpm));
    backend
}

fn message_avec_image(url: String) -> Message {
    Message {
        role: "user".to_string(),
        content: Some(MessageContent::Parts(vec![ContentPart {
            part_type: "image_url".to_string(),
            text: None,
            image_url: Some(ImageUrl { url, detail: None }),
            file: None,
        }])),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    }
}

fn est_refus_local_400(erreur: &anyhow::Error) -> bool {
    erreur
        .downcast_ref::<StatusHint>()
        .is_some_and(|indice| indice.code == 400 && !indice.client_peut_reessayer)
}

#[tokio::test]
async fn une_image_base64_est_retranchee_du_plancher() {
    let backend = backend_avec_tpm(246_000);
    // 2 900 000 octets de data URI sur un corps de 3 000 000 : le plancher net
    // (100 000 / 6) reste sous le TPM.
    let image = message_avec_image(format!("data:image/png;base64,{}", "A".repeat(2_899_990)));
    let corps = Bytes::from(vec![b'x'; 3_000_000]);

    let resultat = backend
        .appeler_albert(
            &Client::new(),
            "http://127.0.0.1:1/v1",
            corps,
            "m",
            "test",
            &[image],
        )
        .await;

    let erreur = resultat
        .err()
        .expect("l'adresse morte doit faire échouer l'appel réseau");
    assert!(
        !est_refus_local_400(&erreur),
        "le retranchement de l'image aurait dû laisser passer le refus local, erreur : {:#}",
        erreur
    );
}

/// Albert ne compte pas l'image : la place réservée ne porte que sur le texte,
/// 100 000 octets nets et non les 3 000 000 du corps.
#[tokio::test]
async fn une_image_base64_ne_pese_pas_dans_la_place_reservee() {
    let backend = backend_avec_tpm(246_000);
    let image = message_avec_image(format!("data:image/png;base64,{}", "A".repeat(2_899_990)));
    let corps = Bytes::from(vec![b'x'; 3_000_000]);

    let _ = backend
        .appeler_albert(
            &Client::new(),
            "http://127.0.0.1:1/v1",
            corps,
            "m",
            "test",
            &[image],
        )
        .await;

    let instantane = backend.sluicer.instantane();
    let reserve = instantane
        .fenetres
        .iter()
        .find(|fenetre| fenetre.charge.modele == "m")
        .map(|fenetre| fenetre.charge.jetons);
    assert!(
        reserve.is_some_and(|jetons| jetons < 30_000),
        "attendu environ 26 000 jetons, reçu {:?}",
        reserve
    );
}

/// Estimée au-dessus du quota mais sous le plancher : elle part une fois et le
/// 429 d'Albert devient un 400, sans reprise.
#[tokio::test]
async fn une_requete_estimee_hors_quota_ne_part_qu_une_fois() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(ResponseTemplate::new(429).set_body_json(
            json!({ "detail": "2000 input tokens per minute exceeded (remaining: 0)." }),
        ))
        .mount(&server)
        .await;
    let url = crate::utils::joindre_url(&server.uri(), "v1");
    let config = Config {
        retry_enabled: true,
        ..config_vers(&url)
    };
    let backend = AlbertBackend::new(config).expect("backend de test");
    backend
        .sluicer
        .apprendre_du_refus("m", "2000 input tokens per minute exceeded");

    // 9 000 octets : plancher 1 500 jetons, estimation 2 362.
    let corps = Bytes::from(vec![b'x'; 9_000]);
    let resultat = backend
        .appeler_albert(
            &Client::new(),
            &format!("{url}/chat/completions"),
            corps,
            "m",
            "test",
            &[],
        )
        .await;

    let erreur = resultat.err().expect("Albert refuse la requête");
    assert!(est_refus_local_400(&erreur), "erreur reçue : {:#}", erreur);
    let envois = server
        .received_requests()
        .await
        .expect("requêtes reçues")
        .iter()
        .filter(|requete| requete.url.path() == "/v1/chat/completions")
        .count();
    assert_eq!(envois, 1, "la requête a été relancée");
}

#[tokio::test]
async fn le_meme_corps_sans_image_est_refuse() {
    let backend = backend_avec_tpm(246_000);
    let corps = Bytes::from(vec![b'x'; 3_000_000]);

    let resultat = backend
        .appeler_albert(
            &Client::new(),
            "http://127.0.0.1:1/v1",
            corps,
            "m",
            "test",
            &[],
        )
        .await;

    let erreur = resultat
        .err()
        .expect("3 000 000 / 6 dépasse largement 246 000");
    assert!(est_refus_local_400(&erreur), "erreur reçue : {:#}", erreur);
}

#[tokio::test]
async fn un_refus_local_ne_pose_aucune_reservation() {
    let backend = backend_avec_tpm(246_000);
    let corps = Bytes::from(vec![b'x'; 3_000_000]);

    let resultat = backend
        .appeler_albert(
            &Client::new(),
            "http://127.0.0.1:1/v1",
            corps,
            "m",
            "test",
            &[],
        )
        .await;

    assert!(resultat.is_err());
    let instantane = backend.sluicer.instantane();
    assert!(
        instantane.fenetres.iter().all(|f| f.charge.modele != "m"),
        "aucune fenêtre vivante attendue pour \"m\", reçu : {:?}",
        instantane
            .fenetres
            .iter()
            .map(|f| &f.charge.modele)
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn une_image_http_externe_ne_retranche_rien() {
    let backend = backend_avec_tpm(246_000);
    let image = message_avec_image(format!("http://exemple.test/{}.png", "A".repeat(2_899_990)));
    let corps = Bytes::from(vec![b'x'; 3_000_000]);

    let resultat = backend
        .appeler_albert(
            &Client::new(),
            "http://127.0.0.1:1/v1",
            corps,
            "m",
            "test",
            &[image],
        )
        .await;

    let erreur = resultat
        .err()
        .expect("une URL externe ne pèse rien, le refus doit tomber");
    assert!(est_refus_local_400(&erreur), "erreur reçue : {:#}", erreur);
}

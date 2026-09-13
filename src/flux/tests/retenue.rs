//! Ce qui tient la connexion pendant que le spreader retient la fin : le ping,
//! l'annonce au client et l'échéance du lissage.

use super::super::responses::EmetteurResponses;
use super::super::reste_retenue;
use super::{Emetteur, EmetteurAnthropic, EmetteurOpenAi, Evenement};
use crate::sluicer::{CAUSE_FENETRE_RPM, CAUSE_FENETRE_TPM, CAUSE_LISSAGE};
use std::time::Duration;

/// Le ping tient la connexion ouverte pendant que le spreader retient la fin de
/// la réponse. Il ne doit rien dire au client, mais rester lisible par son
/// parseur : un commentaire SSE côté OpenAI, l'événement prévu côté Anthropic.
#[test]
fn le_ping_est_rendu_dans_les_trois_protocoles() {
    assert_eq!(
        EmetteurOpenAi::default().rendre(Evenement::Ping),
        b": ping\n\n"
    );
    assert_eq!(
        EmetteurResponses::default().rendre(Evenement::Ping),
        b": ping\n\n"
    );

    let anthropic =
        EmetteurAnthropic::nouveau(crate::metriques::Metriques::new()).rendre(Evenement::Ping);
    let anthropic = String::from_utf8(anthropic).expect("SSE en UTF-8");
    assert!(anthropic.contains("event: ping"));
    assert!(anthropic.contains(r#"{"type":"ping"}"#));
}

/// L'annonce de retenue part comme du texte de l'assistant, avant les appels
/// d'outils que la clôture porte. Les trois protocoles l'émettent et le
/// premier morceau de texte ouvre le bloc là où il en faut un.
#[tokio::test]
async fn l_annonce_de_retenue_precede_les_appels_d_outils() {
    let ligne = crate::sluicer::annonce_visible(true, std::time::Duration::from_secs(20))
        .expect("annonce attendue");

    let openai = EmetteurOpenAi::default().rendre(Evenement::Texte(ligne));
    assert!(String::from_utf8(openai)
        .expect("SSE en UTF-8")
        .contains("quota Albert atteint"));

    let responses = EmetteurResponses::default().rendre(Evenement::Texte(ligne));
    assert!(String::from_utf8(responses)
        .expect("SSE en UTF-8")
        .contains("quota Albert atteint"));

    // Côté Anthropic, un bloc de contenu doit s'ouvrir avant le delta.
    let mut emetteur = EmetteurAnthropic::nouveau(crate::metriques::Metriques::new());
    let anthropic =
        String::from_utf8(emetteur.rendre(Evenement::Texte(ligne))).expect("SSE en UTF-8");
    assert!(anthropic.contains("content_block_start"));
    assert!(anthropic.contains("quota Albert atteint"));
}

/// Le sluicer propose une part neuve tant que la fenêtre est au-dessus du
/// seuil. Sans échéance, le décompte repartait à chaque tick et la retenue
/// durait jusqu'à la pause qu'elle devait éviter.
#[tokio::test(start_paused = true)]
async fn l_echeance_du_lissage_est_posee_une_fois() {
    let part = Some((Duration::from_secs(7), CAUSE_LISSAGE));
    let mut echeance = None;

    let (reste, cause) = reste_retenue(&mut echeance, part).expect("retenue ouverte");
    assert_eq!(cause, CAUSE_LISSAGE);
    assert_eq!(reste, Duration::from_secs(7));

    tokio::time::sleep(Duration::from_secs(3)).await;
    let (reste, _) = reste_retenue(&mut echeance, part).expect("retenue en cours");
    assert_eq!(reste, Duration::from_secs(4));

    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(reste_retenue(&mut echeance, part), None);
}

/// La fenêtre pleine est un refus à éviter : sa valeur du moment fait foi, même
/// si le lissage a déjà posé son échéance.
#[tokio::test(start_paused = true)]
async fn la_fenetre_pleine_prime_sur_l_echeance_du_lissage() {
    let mut echeance = None;
    reste_retenue(&mut echeance, Some((Duration::from_secs(7), CAUSE_LISSAGE)));

    for cause in [CAUSE_FENETRE_RPM, CAUSE_FENETRE_TPM] {
        let pleine = Some((Duration::from_secs(40), cause));
        assert_eq!(reste_retenue(&mut echeance, pleine), pleine);
    }

    // Échéance dépassée : la fenêtre libérée relâche sans attendre.
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(reste_retenue(&mut echeance, None), None);
}

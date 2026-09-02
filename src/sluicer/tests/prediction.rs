//! Le coût prédit d'un tour, et l'empreinte qui rattache les tours entre eux.

use super::super::prediction::Prediction;
use super::super::*;
use super::CLE;
use crate::models::openai::{Message, MessageContent};
use std::time::{Duration, Instant};

/// Message utilisateur de contenu donné, pour les empreintes.
pub(super) fn message(role: &str, texte: &str) -> Message {
    Message {
        role: role.to_string(),
        content: Some(MessageContent::Text(texte.to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    }
}

/// Le tour N+1 reprend le contexte du tour N, plus la réponse d'Albert, plus ce
/// que l'agent a ajouté. C'est tout l'intérêt de la prédiction sur une division
/// de la taille du corps.
#[test]
fn la_prediction_part_du_compte_du_tour_precedent() {
    let prediction = Prediction::default();

    // Tour N : 320 000 octets comptés 80 000 jetons d'entrée, ratio observé
    // 0,25 et 3 000 jetons de sortie.
    prediction.apprendre(CLE, "m", 320_000, 80_000, 3_000);

    // Tour N+1 : 10 000 octets de plus, soit 2 500 jetons au ratio.
    let predit = prediction.predire(CLE, "m", 330_000);
    assert_eq!(
        predit,
        ((80_000 + 3_000 + 2_500) as f32 * 1.05).ceil() as u32
    );
}

/// Un corps plus petit que le précédent n'est pas la suite de la conversation :
/// la prédiction incrémentale ne veut plus rien dire, le ratio reprend la main.
#[test]
fn un_corps_plus_petit_retombe_sur_le_ratio() {
    let prediction = Prediction::default();
    prediction.apprendre(CLE, "m", 320_000, 80_000, 3_000);

    let predit = prediction.predire(CLE, "m", 40_000);
    assert_eq!(predit, (0.25f32 * 40_000.0 * 1.05).ceil() as u32);
}

/// La moyenne mobile s'approche de la mesure sans jamais la dépasser d'un
/// coup : une requête atypique ne doit pas emporter la référence.
#[test]
fn le_ratio_se_deplace_vers_la_valeur_observee() {
    let prediction = Prediction::default();

    // Ratio observé 0,5, le double du ratio initial.
    prediction.apprendre(CLE, "m", 100_000, 50_000, 0);

    // Sur un corps neuf, le ratio seul commande : 0,25 + 0,3 x (0,5 - 0,25).
    let predit = prediction.predire(999, "m", 100_000) as f32 / 1.05;
    assert!(
        (32_400.0..33_000.0).contains(&predit),
        "ratio attendu vers 0,325 ; reçu {}",
        predit / 100_000.0
    );
}

/// Le ratio se tient par modèle : les tokeniseurs diffèrent et une mesure
/// faite sur l'un ne dit rien de l'autre.
#[test]
fn le_ratio_ne_deborde_pas_sur_un_autre_modele() {
    let prediction = Prediction::default();
    prediction.apprendre(CLE, "m", 100_000, 50_000, 0);

    assert_eq!(
        prediction.predire(999, "autre", 100_000),
        (0.25f32 * 100_000.0 * 1.05).ceil() as u32
    );
}

/// Un `usage` absent rend un compte nul : il ne dit rien du coût et ne doit
/// donc rien apprendre.
#[test]
fn un_compte_nul_n_apprend_rien() {
    let prediction = Prediction::default();
    prediction.apprendre(CLE, "m", 320_000, 0, 0);

    assert_eq!(
        prediction.predire(CLE, "m", 320_000),
        (0.25f32 * 320_000.0 * 1.05).ceil() as u32
    );
}

/// Passé l'heure, la conversation est réputée finie : son dernier tour ne
/// prédit plus rien et la table ne garde pas une entrée par session vue depuis
/// le démarrage.
#[test]
fn une_conversation_oubliee_sort_de_la_table() {
    let prediction = Prediction::default();
    let il_y_a_une_heure = Instant::now() - Duration::from_secs(3_601);
    prediction.apprendre_datee(CLE, "m", 320_000, 80_000, 3_000, il_y_a_une_heure);

    // Une autre conversation déclenche la purge, qui a lieu à l'insertion.
    prediction.apprendre(999, "m", 1_000, 250, 0);

    assert_eq!(
        prediction.predire(CLE, "m", 330_000),
        (0.25f32 * 330_000.0 * 1.05).ceil() as u32,
        "le tour d'il y a plus d'une heure ne doit plus servir"
    );
}

/// Deux clients sur le même modèle et le même premier message sont deux
/// conversations : leurs contextes divergent dès le tour suivant.
#[test]
fn deux_clients_ont_deux_conversations() {
    let messages = [message("user", "Corrige ce fichier.")];

    assert_ne!(
        empreinte_conversation("m", "claude-cli/2.0.1", &messages),
        empreinte_conversation("m", "Charm-Crush/0.88.0", &messages)
    );
}

/// L'empreinte doit être stable d'un tour à l'autre : c'est le début du premier
/// message qui est haché, pas la fin du contexte qui grossit à chaque échange.
#[test]
fn l_empreinte_est_stable_et_ignore_la_suite_de_la_conversation() {
    let premier = [message("user", "Corrige ce fichier.")];
    let suite = [
        message("user", "Corrige ce fichier."),
        message("assistant", "Voilà."),
        message("user", "Et celui-ci ?"),
    ];

    assert_eq!(
        empreinte_conversation("m", "cli", &premier),
        empreinte_conversation("m", "cli", &suite)
    );
    assert_ne!(
        empreinte_conversation("m", "cli", &premier),
        empreinte_conversation("m", "cli", &[message("user", "Autre chose.")])
    );
}

/// Sans message utilisateur, l'empreinte se fait sur le modèle et le client
/// seuls plutôt que d'échouer.
#[test]
fn une_requete_sans_message_utilisateur_a_quand_meme_une_empreinte() {
    let systeme = [message("system", "Tu es un agent.")];

    assert_eq!(
        empreinte_conversation("m", "cli", &systeme),
        empreinte_conversation("m", "cli", &[])
    );
}

//! Ce que le sens aller laisse de côté, et le compte des tours qu'il ajoute.

use super::super::super::*;
use super::super::requete_anthropic;
use crate::paliers::Raisonnement;

#[test]
fn une_traduction_ordinaire_ne_perd_rien() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{"role": "user", "content": "Bonjour"}]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();
    assert!(traduite.pertes.is_empty());
}

#[test]
fn les_renoncements_sont_nommes() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "stop_sequences": ["FIN"],
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "thinking", "thinking": "réflexion"},
                    {"type": "document", "source": {"type": "text"}},
                    {"type": "image", "source": {"type": "base64"}},
                    {"type": "text", "text": "Voici."}
                ]
            }]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();

    let mut pertes = traduite.pertes.clone();
    pertes.sort_unstable();
    assert_eq!(
        pertes,
        vec![
            "bloc_non_modelise",
            "image_inexploitable",
            "raisonnement_non_rejoue",
            "stop_sequences_ignorees",
        ]
    );
}

/// Une perte est comptée une fois par traduction, quel que soit le nombre de
/// blocs concernés : ce qui se suit est la proportion de requêtes touchées.
#[test]
fn une_perte_repetee_n_est_comptee_qu_une_fois() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "thinking", "thinking": "une"},
                    {"type": "thinking", "thinking": "deux"},
                    {"type": "thinking", "thinking": "trois"}
                ]
            }]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();
    assert_eq!(traduite.pertes, vec!["raisonnement_non_rejoue"]);
}

#[test]
fn l_expansion_compte_les_tours_ajoutes_par_la_traduction() {
    // Un message user portant deux tool_result devient deux messages `tool`
    // plus le message user restant : trois messages pour un.
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "tool_result", "tool_use_id": "a", "content": "un"},
                    {"type": "tool_result", "tool_use_id": "b", "content": "deux"},
                    {"type": "text", "text": "et ensuite ?"}
                ]
            }]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();
    assert_eq!(traduite.messages_entrants, 1);
    assert_eq!(traduite.messages_sortants, 3);
}

//! Tests de l'accumulateur de deltas : assemblage des chunks en réponse.

use super::*;
use crate::models::openai::PromptTokensDetails;

/// Construit un chunk portant un unique delta.
fn chunk(delta: serde_json::Value) -> ChatCompletionChunk {
    serde_json::from_value(serde_json::json!({
        "id": "chatcmpl-1",
        "object": "chat.completion.chunk",
        "created": 1785848033_u64,
        "model": "Qwen/Qwen3-Coder-30B",
        "choices": [{"index": 0, "delta": delta}]
    }))
    .expect("chunk de test valide")
}

#[test]
fn les_fragments_de_texte_sont_recolles_dans_l_ordre() {
    let mut acc = Accumulateur::default();
    acc.absorber(chunk(
        serde_json::json!({"role": "assistant", "content": ""}),
    ));
    acc.absorber(chunk(serde_json::json!({"content": "Bonjour"})));
    acc.absorber(chunk(serde_json::json!({"content": " les amis"})));

    assert_eq!(acc.texte(), "Bonjour les amis");

    let reponse = acc.en_reponse();
    assert_eq!(reponse.id, "chatcmpl-1");
    assert_eq!(
        reponse.choices[0].message.content,
        Some(MessageContent::Text("Bonjour les amis".to_string()))
    );
}

/// Le cas observé sur Albert : le premier fragment nomme l'outil, les
/// suivants n'apportent que des morceaux d'arguments.
#[test]
fn les_arguments_d_un_outil_sont_recolles_par_index() {
    let mut acc = Accumulateur::default();
    acc.absorber(chunk(serde_json::json!({
        "tool_calls": [{"id": "call_42", "type": "function", "index": 0,
                        "function": {"name": "lire_fichier", "arguments": ""}}]
    })));
    acc.absorber(chunk(serde_json::json!({
        "tool_calls": [{"index": 0, "function": {"arguments": "{\"chemin\":"}}]
    })));
    acc.absorber(chunk(serde_json::json!({
        "tool_calls": [{"index": 0, "function": {"arguments": " \"/etc/hostname\"}"}}]
    })));

    let reponse = acc.en_reponse();
    let appels = reponse.choices[0]
        .message
        .tool_calls
        .as_ref()
        .expect("un appel d'outil attendu");
    assert_eq!(appels.len(), 1);
    assert_eq!(appels[0].id, "call_42");
    assert_eq!(appels[0].function.name, "lire_fichier");
    assert_eq!(
        appels[0].function.arguments,
        "{\"chemin\": \"/etc/hostname\"}"
    );
}

#[test]
fn deux_outils_paralleles_ne_se_melangent_pas() {
    let mut acc = Accumulateur::default();
    acc.absorber(chunk(serde_json::json!({
        "tool_calls": [{"id": "a", "index": 0, "function": {"name": "un", "arguments": "{\"x\":1}"}}]
    })));
    acc.absorber(chunk(serde_json::json!({
        "tool_calls": [{"id": "b", "index": 1, "function": {"name": "deux", "arguments": "{\"y\":2}"}}]
    })));

    let reponse = acc.en_reponse();
    let appels = reponse.choices[0].message.tool_calls.clone().unwrap();
    assert_eq!(appels.len(), 2);
    assert_eq!(appels[0].function.name, "un");
    assert_eq!(appels[1].function.arguments, "{\"y\":2}");
}

/// Un index aberrant est ignoré au lieu de faire allouer des milliards d'appels.
#[test]
fn un_index_d_outil_aberrant_est_ignore() {
    let mut acc = Accumulateur::default();
    acc.absorber(chunk(serde_json::json!({
        "tool_calls": [{"id": "a", "index": 4000000000_u64, "function": {"name": "un", "arguments": "{}"}}]
    })));

    let reponse = acc.en_reponse();
    assert!(reponse.choices[0].message.tool_calls.is_none());
}

/// Deux chunks d'usage, celui de vLLM puis celui d'Albert, dont le compte
/// d'entrée est `entree_albert`. Rend l'usage relayé et les jetons facturés.
fn usage_apres_deux_chunks(entree_albert: u32) -> (Usage, Option<u32>) {
    let mut acc = Accumulateur::default();
    let mut premier = chunk(serde_json::json!({"content": "x"}));
    premier.usage = Some(Usage {
        prompt_tokens: 15,
        completion_tokens: 5,
        total_tokens: 20,
        cost: None,
        carbon: None,
        impacts: None,
        requests: None,
        prompt_tokens_details: None,
    });
    let mut second = chunk(serde_json::json!({}));
    second.choices.clear();
    second.usage = Some(Usage {
        prompt_tokens: entree_albert,
        completion_tokens: 4,
        total_tokens: entree_albert + 4,
        cost: Some(0.0),
        carbon: None,
        impacts: None,
        requests: Some(1),
        prompt_tokens_details: None,
    });

    acc.absorber(premier);
    acc.absorber(second);
    let factures = acc.jetons_factures();
    (acc.en_reponse().usage.expect("usage attendu"), factures)
}

/// Albert envoie deux chunks d'usage aux comptes différents (mesuré le
/// 2026-10-08). Le client reçoit celui de vLLM, ce que le modèle a lu ; le
/// régulateur prend celui d'Albert, que son limiteur TPM applique.
#[test]
fn les_deux_comptes_d_entree_sont_gardes() {
    let (usage, factures) = usage_apres_deux_chunks(7);
    assert_eq!(usage.prompt_tokens, 15);
    assert_eq!(usage.completion_tokens, 4);
    assert_eq!(usage.total_tokens, 19);
    assert_eq!(usage.requests, Some(1));
    assert_eq!(usage.cost, Some(0.0));
    assert_eq!(factures, Some(7));
}

/// Une passerelle qui clôt le flux par un usage à zéro n'efface l'entrée
/// d'aucun des deux comptes.
#[test]
fn un_usage_final_a_zero_garde_les_jetons_d_entree() {
    let (usage, factures) = usage_apres_deux_chunks(0);
    assert_eq!(usage.prompt_tokens, 15);
    assert_eq!(usage.total_tokens, 19);
    assert_eq!(factures, Some(15));
}

/// Sans aucun usage dans le flux, rien n'est facturé.
#[test]
fn un_flux_sans_usage_n_a_pas_de_jetons_factures() {
    assert_eq!(Accumulateur::default().jetons_factures(), None);
}

/// Le chunk de vLLM porte le détail du cache, celui d'Albert non : on garde
/// celui de vLLM.
#[test]
fn le_detail_du_cache_survit_au_dernier_chunk() {
    let mut acc = Accumulateur::default();
    let mut premier = chunk(serde_json::json!({"content": "x"}));
    premier.usage = Some(Usage {
        prompt_tokens: 15,
        completion_tokens: 5,
        total_tokens: 20,
        cost: None,
        carbon: None,
        impacts: None,
        requests: None,
        prompt_tokens_details: Some(PromptTokensDetails {
            cached_tokens: Some(10),
        }),
    });
    let mut second = chunk(serde_json::json!({}));
    second.choices.clear();
    second.usage = Some(Usage {
        prompt_tokens: 15,
        completion_tokens: 5,
        total_tokens: 20,
        cost: Some(0.0),
        carbon: None,
        impacts: None,
        requests: Some(1),
        prompt_tokens_details: None,
    });

    acc.absorber(premier);
    acc.absorber(second);

    let usage = acc.en_reponse().usage.expect("usage attendu");
    assert_eq!(usage.jetons_caches(), 10);
    assert_eq!(usage.cost, Some(0.0));
}

/// Cas nominal, celui de la passerelle publique : rien n'est réécrit.
#[test]
fn un_dernier_usage_complet_passe_intact() {
    let mut acc = Accumulateur::default();
    let mut premier = chunk(serde_json::json!({"content": "x"}));
    premier.usage = Some(Usage {
        prompt_tokens: 16,
        completion_tokens: 12,
        total_tokens: 28,
        cost: None,
        carbon: None,
        impacts: None,
        requests: None,
        prompt_tokens_details: None,
    });
    let mut second = chunk(serde_json::json!({}));
    second.choices.clear();
    second.usage = Some(Usage {
        prompt_tokens: 16,
        completion_tokens: 31,
        total_tokens: 47,
        cost: Some(0.0),
        carbon: None,
        impacts: None,
        requests: Some(1),
        prompt_tokens_details: None,
    });

    acc.absorber(premier);
    acc.absorber(second);

    let usage = acc.en_reponse().usage.expect("usage attendu");
    assert_eq!(usage.prompt_tokens, 16);
    assert_eq!(usage.total_tokens, 47);
}

/// Le nom du champ de raisonnement reçu doit être conservé, sans quoi un
/// client qui ne lit que le sien ne verrait rien.
#[test]
fn le_raisonnement_garde_le_nom_de_champ_recu() {
    let mut acc = Accumulateur::default();
    acc.absorber(chunk(serde_json::json!({"reasoning": "Deux plus"})));
    acc.absorber(chunk(
        serde_json::json!({"reasoning": " deux font quatre."}),
    ));

    let message = acc.en_reponse().choices[0].message.clone();
    assert_eq!(
        message.reasoning.as_deref(),
        Some("Deux plus deux font quatre.")
    );
    assert!(message.reasoning_content.is_none());
}

#[test]
fn le_motif_d_arret_est_retenu() {
    let mut acc = Accumulateur::default();
    acc.absorber(chunk(serde_json::json!({"content": "x"})));
    let mut dernier = chunk(serde_json::json!({"content": ""}));
    dernier.choices[0].finish_reason = Some("tool_calls".to_string());
    acc.absorber(dernier);

    assert_eq!(
        acc.en_reponse().choices[0].finish_reason.as_deref(),
        Some("tool_calls")
    );
}

/// Un logprob ne sort qu'avec le texte de son chunk : tant que le portillon
/// retient ce texte, il attend.
#[test]
fn un_logprob_attend_que_son_texte_soit_emis() {
    let mut acc = Accumulateur::default();
    for texte in ["Bon", "jour"] {
        let mut morceau = chunk(serde_json::json!({"content": texte}));
        morceau.choices[0].logprobs =
            Some(serde_json::json!({"content": [{"token": texte, "logprob": -0.5}]}));
        acc.absorber(morceau);
    }

    let sortis = acc.prendre_logprobs("Bon".len());
    assert_eq!(sortis.len(), 1);
    assert_eq!(sortis[0]["token"], "Bon");
    // Déjà sorti, il ne ressort pas ; le second attend la fin de son texte.
    assert!(acc.prendre_logprobs("Bonjo".len()).is_empty());
    assert_eq!(acc.prendre_logprobs("Bonjour".len()).len(), 1);
}

/// Un flux vide (Albert coupe avant tout contenu) ne doit pas paniquer.
#[test]
fn un_flux_vide_produit_une_reponse_vide_exploitable() {
    let reponse = Accumulateur::default().en_reponse();
    assert_eq!(reponse.choices.len(), 1);
    assert!(reponse.choices[0].message.content.is_none());
    assert!(reponse.choices[0].message.tool_calls.is_none());
}

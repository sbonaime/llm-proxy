//! Champs de requête que le proxy ne nomme pas, transmis tels quels à Albert.

use crate::models::openai::*;

/// Corps de requête minimal, agrémenté des champs indiqués.
fn corps_requete(champs_supplementaires: &str) -> String {
    format!(
        r#"{{
            "model": "openweight-code",
            "messages": [{{"role": "user", "content": "salut"}}],
            "max_tokens": 50
            {}
        }}"#,
        champs_supplementaires
    )
}

/// Un champ que le proxy ne nomme pas doit survivre à l'aller-retour
/// désérialisation puis sérialisation, sinon il n'atteint jamais Albert.
#[test]
fn les_champs_inconnus_traversent_la_requete() {
    let corps = corps_requete(r#", "top_p": 0.9, "chat_template_kwargs": {"thinking": true}"#);

    let requete: ChatCompletionRequest =
        serde_json::from_str(&corps).expect("désérialisation de la requête");
    assert_eq!(requete.extra.len(), 2);

    let renvoye: serde_json::Value =
        serde_json::to_value(&requete).expect("sérialisation de la requête");
    assert_eq!(renvoye["top_p"], 0.9);
    assert_eq!(renvoye["chat_template_kwargs"]["thinking"], true);
    // Les champs nommés restent à leur place.
    assert_eq!(renvoye["model"], "openweight-code");
    assert_eq!(renvoye["max_tokens"], 50);
}

/// Un champ nommé par le proxy ne doit pas se retrouver aussi dans le
/// fourre-tout : il serait alors sérialisé deux fois.
#[test]
fn les_champs_nommes_ne_vont_pas_dans_le_fourre_tout() {
    let corps = corps_requete(r#", "temperature": 0.2, "stream": true"#);

    let requete: ChatCompletionRequest =
        serde_json::from_str(&corps).expect("désérialisation de la requête");
    assert_eq!(requete.temperature, Some(0.2));
    assert_eq!(requete.stream, Some(true));
    assert!(
        requete.extra.is_empty(),
        "fourre-tout non vide : {:?}",
        requete.extra
    );
}

/// Un outil sans arguments peut omettre `parameters` et `description` (spec
/// OpenAI, cas VSCode/Copilot) : la désérialisation ne doit pas échouer.
#[test]
fn un_outil_sans_parametres_ni_description_se_deserialise() {
    let corps = corps_requete(
        r#", "tools": [{"type": "function", "function": {"name": "sans_arguments"}}]"#,
    );

    let requete: ChatCompletionRequest =
        serde_json::from_str(&corps).expect("désérialisation de la requête");
    let outil = &requete.tools.expect("outils présents")[0];
    assert_eq!(outil.function.description, "");
    assert_eq!(
        outil.function.parameters,
        serde_json::json!({"type": "object", "properties": {}})
    );
}

/// Une requête sans champ inconnu doit partir exactement comme avant l'ajout
/// du fourre-tout : une carte vide ne sérialise rien.
#[test]
fn un_fourre_tout_vide_ne_serialise_rien() {
    let requete: ChatCompletionRequest =
        serde_json::from_str(&corps_requete("")).expect("désérialisation de la requête");

    let renvoye = serde_json::to_value(&requete).expect("sérialisation de la requête");
    let objet = renvoye.as_object().expect("objet JSON");
    let mut cles: Vec<&str> = objet.keys().map(String::as_str).collect();
    cles.sort();
    assert_eq!(cles, vec!["max_tokens", "messages", "model"]);
}

/// Un appel forcé remplit les champs dans l'ordre du schéma : trié, il mettait
/// en tête un champ facultatif que le modèle sautait (trail, 2026-10-26).
#[test]
fn le_schema_d_un_outil_garde_l_ordre_de_ses_champs() {
    let corps = corps_requete(
        r#", "tools": [{"type": "function", "function": {"name": "graphe",
            "parameters": {"type": "object", "properties": {"name": {}, "links": {}}}}}]"#,
    );

    let requete: ChatCompletionRequest =
        serde_json::from_str(&corps).expect("désérialisation de la requête");
    let renvoye = serde_json::to_string(&requete).expect("sérialisation de la requête");
    let nom = renvoye.find(r#""name":{}"#).expect("champ name");
    let liens = renvoye.find(r#""links":{}"#).expect("champ links");
    assert!(nom < liens, "ordre du schéma perdu : {renvoye}");
}

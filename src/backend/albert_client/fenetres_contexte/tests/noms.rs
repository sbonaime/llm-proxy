//! Le choix du nom canonique et la liste des noms.

use super::super::*;

/// Le cas vu sur la page d'état : deux noms d'un même modèle faisaient
/// deux lignes dans les compteurs.
#[test]
fn tous_les_noms_d_un_modele_ramenent_a_son_alias() {
    let fenetres = TableFenetres::default();
    fenetres.remplir(vec![crate::models::openai::ModelEntry {
        id: "qwen3-coder-30b-A3b-instruct".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec![
            "openweight-code".to_string(),
            "Qwen/Qwen3-Coder-30B-A3B-Instruct".to_string(),
        ],
        max_context_length: Some(393216),
    }]);

    for demande in [
        "qwen3-coder-30b-A3b-instruct",
        "Qwen/Qwen3-Coder-30B-A3B-Instruct",
        "openweight-code",
    ] {
        assert_eq!(
            fenetres.nom_canonique(demande).as_deref(),
            Some("openweight-code"),
            "nom demandé : {demande}"
        );
    }

    // Un modèle inconnu de la table n'est pas renommé d'office.
    assert_eq!(fenetres.nom_canonique("modele-inconnu"), None);
}

#[test]
fn l_alias_openweight_prime_sur_les_autres_noms() {
    let noms = vec![
        "qwen3-coder-30b-A3b-instruct".to_string(),
        "openweight-code".to_string(),
        "Qwen/Qwen3-Coder-30B-A3B-Instruct".to_string(),
    ];
    assert_eq!(noms[choisir_nom(&noms)], "openweight-code");
}

/// Sans alias `openweight-*`, le nom le plus court reste le plus lisible :
/// l'identifiant complet porte le dépôt d'origine, qui ne parle à personne.
#[test]
fn a_defaut_le_nom_le_plus_court_est_retenu() {
    let noms = vec![
        "Qwen/Qwen3-VL-Embedding-8B".to_string(),
        "qwen3-vl-embedding-8b".to_string(),
    ];
    assert_eq!(noms[choisir_nom(&noms)], "qwen3-vl-embedding-8b");
}

/// Un modèle sans fenêtre garde sa place dans la liste : il a des quotas.
#[test]
fn tous_les_modeles_sont_nommes_meme_sans_fenetre() {
    let modeles = vec![
        ModelEntry {
            id: "openai/gpt-oss-120b".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec!["openweight-large".to_string()],
            max_context_length: Some(128_000),
        },
        ModelEntry {
            id: "whisper-large-v3".to_string(),
            model_type: "automatic-speech-recognition".to_string(),
            aliases: vec![],
            max_context_length: None,
        },
    ];

    let noms = noms_des_modeles(&modeles);
    let canoniques: Vec<&str> = noms.iter().map(|(nom, _)| nom.as_str()).collect();
    assert_eq!(canoniques, vec!["openweight-large", "whisper-large-v3"]);
    // L'identifiant complet accompagne le nom court : Albert s'en sert dans
    // `/v1/limits`.
    assert_eq!(noms[0].1, vec!["openai/gpt-oss-120b".to_string()]);
}

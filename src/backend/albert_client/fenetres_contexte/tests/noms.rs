//! Le choix du nom canonique et l'ordre dans lequel les modèles sont rendus.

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
        created: 0,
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

/// L'ordre de création porte le rattachement des quotas du compte. La liste
/// garde les modèles sans fenêtre, qui occupent leur rang sans être servis.
#[test]
fn les_noms_suivent_l_ordre_de_creation() {
    let modeles = vec![
        ModelEntry {
            id: "openai/gpt-oss-120b".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec!["openweight-large".to_string()],
            max_context_length: Some(128_000),
            created: 300,
        },
        ModelEntry {
            id: "whisper-large-v3".to_string(),
            model_type: "automatic-speech-recognition".to_string(),
            aliases: vec![],
            max_context_length: None,
            created: 100,
        },
        ModelEntry {
            id: "bge-m3".to_string(),
            model_type: "text-embeddings-inference".to_string(),
            aliases: vec![],
            max_context_length: None,
            created: 200,
        },
    ];

    let noms = noms_par_creation(&modeles);
    let canoniques: Vec<&str> = noms.iter().map(|(nom, _)| nom.as_str()).collect();
    assert_eq!(
        canoniques,
        vec!["whisper-large-v3", "bge-m3", "openweight-large"]
    );
    // L'identifiant complet accompagne le nom court : le compteur du jour en a
    // besoin pour ramener ce qu'Albert lui rend.
    assert_eq!(noms[2].1, vec!["openai/gpt-oss-120b".to_string()]);
}

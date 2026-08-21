//! Tests de la table des fenêtres de contexte : choix du nom canonique,
//! cadence des tentatives de rechargement, résolution des alias.

use super::*;

/// Délai arbitraire, assez long pour qu'aucune tentative consécutive ne
/// passe pendant l'exécution du test.
const DELAI_TEST: Duration = Duration::from_secs(60);

/// Construit un état dont la dernière tentative remonte à `anciennete`.
fn etat_avec_tentative(anciennete: Duration) -> Etat {
    Etat {
        derniere_tentative: Instant::now().checked_sub(anciennete),
        ..Default::default()
    }
}

#[test]
fn la_premiere_tentative_est_autorisee() {
    let mut etat = Etat::default();
    assert!(etat.reclamer(DELAI_TEST));
    // La tentative accordée doit être notée, sinon le délai ne s'appliquerait
    // jamais et Albert serait interrogé à chaque requête.
    assert!(etat.derniere_tentative.is_some());
}

#[test]
fn une_reprise_trop_rapprochee_est_refusee() {
    let mut etat = Etat::default();
    assert!(etat.reclamer(DELAI_TEST));
    assert!(!etat.reclamer(DELAI_TEST));
}

#[test]
fn une_reprise_est_autorisee_apres_le_delai() {
    let mut etat = etat_avec_tentative(DELAI_TEST + Duration::from_secs(1));
    assert!(etat.reclamer(DELAI_TEST));
}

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

/// Cas des modèles sans fenêtre déclarée (audio) : leur absence de la table
/// est définitive, la recharger n'y changerait rien.
#[test]
fn aucune_reprise_une_fois_la_table_chargee() {
    let mut etat = etat_avec_tentative(DELAI_TEST + Duration::from_secs(1));
    etat.chargee = true;
    assert!(!etat.reclamer(DELAI_TEST));
}

/// C'est `chargee` qui arrête la reprise périodique de fond : elle doit
/// rester fausse tant qu'aucun chargement n'a abouti, y compris après une
/// tentative infructueuse.
#[test]
fn chargee_ne_devient_vraie_qu_apres_un_remplissage() {
    let table = TableFenetres::default();
    assert!(!table.chargee());
    assert!(table.reclamer_chargement());
    assert!(!table.chargee());

    // Un Albert qui redémarre derrière une passerelle peut répondre 200
    // avec zéro modèle : ce n'est pas un chargement abouti.
    table.remplir(Vec::new());
    assert!(!table.chargee());

    table.remplir(vec![ModelEntry {
        id: "texte".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec![],
        max_context_length: Some(1024),
    }]);
    assert!(table.chargee());
}

/// Une réponse vide ne doit pas non plus effacer une table déjà remplie :
/// mieux vaut le dernier bon instantané qu'aucune information.
#[test]
fn une_liste_vide_ne_vide_pas_la_table() {
    let table = TableFenetres::default();
    table.remplir(vec![ModelEntry {
        id: "texte".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec![],
        max_context_length: Some(1024),
    }]);

    table.remplir(Vec::new());
    assert_eq!(table.fenetre_de("texte"), Some(1024));
}

#[test]
fn les_alias_et_l_identifiant_donnent_la_meme_fenetre() {
    let table = TableFenetres::default();
    table.remplir(vec![ModelEntry {
        id: "qwen3-coder-30b-A3b-instruct".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec!["openweight-code".to_string()],
        max_context_length: Some(393_216),
    }]);

    assert_eq!(
        table.fenetre_de("qwen3-coder-30b-A3b-instruct"),
        Some(393_216)
    );
    assert_eq!(table.fenetre_de("openweight-code"), Some(393_216));
    assert_eq!(table.fenetre_de("inconnu"), None);
}

/// Un modèle sans fenêtre annoncée ne doit pas entrer dans la table, mais il
/// ne doit pas empêcher les autres d'y entrer.
#[test]
fn un_modele_sans_fenetre_est_ignore() {
    let table = TableFenetres::default();
    table.remplir(vec![
        ModelEntry {
            id: "audio".to_string(),
            model_type: "automatic-speech-recognition".to_string(),
            aliases: vec![],
            max_context_length: None,
        },
        ModelEntry {
            id: "texte".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec![],
            max_context_length: Some(1024),
        },
    ]);

    assert_eq!(table.fenetre_de("audio"), None);
    assert_eq!(table.fenetre_de("texte"), Some(1024));
}

/// La table est partagée entre les clones du backend : un remplissage fait
/// par l'un doit être visible par l'autre.
#[test]
fn la_table_est_partagee_entre_les_clones() {
    let table = TableFenetres::default();
    let clone = table.clone();
    clone.remplir(vec![ModelEntry {
        id: "m".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec![],
        max_context_length: Some(42),
    }]);

    assert_eq!(table.fenetre_de("m"), Some(42));
}

/// La page d'état atténue les modèles qu'Albert déclare mais que le proxy ne
/// sert pas : le drapeau doit suivre le type annoncé, pas le nom.
#[test]
fn seuls_les_modeles_de_conversation_sont_marques_comme_tels() {
    let table = TableFenetres::default();
    table.remplir(vec![
        ModelEntry {
            id: "openweight-large".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec![],
            max_context_length: Some(131072),
        },
        ModelEntry {
            id: "openweight-ocr".to_string(),
            model_type: "image-text-to-text".to_string(),
            aliases: vec![],
            max_context_length: Some(16384),
        },
        ModelEntry {
            id: "openweight-embeddings".to_string(),
            model_type: "text-embeddings-inference".to_string(),
            aliases: vec![],
            max_context_length: Some(8192),
        },
    ]);

    let marques: Vec<(String, bool)> = table
        .instantane()
        .into_iter()
        .map(|m| (m.nom, m.conversation))
        .collect();

    assert!(marques.contains(&("openweight-large".to_string(), true)));
    assert!(marques.contains(&("openweight-ocr".to_string(), true)));
    assert!(marques.contains(&("openweight-embeddings".to_string(), false)));
}

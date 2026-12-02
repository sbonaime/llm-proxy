//! Quand une tentative de chargement est permise et ce que le remplissage
//! laisse dans la table.

use super::super::*;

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

/// Cas des modèles sans fenêtre déclarée (audio) : tant que la table est
/// récente, leur absence est définitive et la recharger n'y changerait rien.
#[test]
fn aucune_reprise_tant_que_la_table_est_recente() {
    let mut etat = etat_avec_tentative(DELAI_TEST + Duration::from_secs(1));
    etat.charge_le = Some(Instant::now());
    assert!(!etat.reclamer(DELAI_TEST));
}

/// Passé la péremption, la table se recharge : c'est le seul moyen d'apprendre
/// une fenêtre élargie, qu'aucun refus ne signale.
#[test]
fn la_table_perimee_se_recharge() {
    let mut etat = etat_avec_tentative(DELAI_TEST + Duration::from_secs(1));
    etat.charge_le = Instant::now().checked_sub(PEREMPTION + Duration::from_secs(1));
    assert!(etat.reclamer(DELAI_TEST));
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
        created: 0,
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
        created: 0,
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
        created: 0,
    }]);

    assert_eq!(
        table.fenetre_de("qwen3-coder-30b-A3b-instruct"),
        Some(393_216)
    );
    assert_eq!(table.fenetre_de("openweight-code"), Some(393_216));
    assert_eq!(table.fenetre_de("inconnu"), None);
}

/// Un modèle sans fenêtre annoncée n'a rien dans la table des fenêtres, mais il
/// reste listé, en dernier.
#[test]
fn un_modele_sans_fenetre_reste_liste_sans_fenetre() {
    let table = TableFenetres::default();
    table.remplir(vec![
        ModelEntry {
            id: "audio".to_string(),
            model_type: "automatic-speech-recognition".to_string(),
            aliases: vec![],
            max_context_length: None,
            created: 1,
        },
        ModelEntry {
            id: "texte".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec![],
            max_context_length: Some(1024),
            created: 2,
        },
    ]);

    assert_eq!(table.fenetre_de("audio"), None);
    assert_eq!(table.fenetre_de("texte"), Some(1024));
    let listes: Vec<(String, Option<u32>)> = table
        .instantane()
        .into_iter()
        .map(|modele| (modele.nom, modele.fenetre))
        .collect();
    assert_eq!(
        listes,
        [
            ("texte".to_string(), Some(1024)),
            ("audio".to_string(), None)
        ]
    );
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
        created: 0,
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
            created: 1,
        },
        ModelEntry {
            id: "openweight-ocr".to_string(),
            model_type: "image-text-to-text".to_string(),
            aliases: vec![],
            max_context_length: Some(16384),
            created: 2,
        },
        ModelEntry {
            id: "openweight-embeddings".to_string(),
            model_type: "text-embeddings-inference".to_string(),
            aliases: vec![],
            max_context_length: Some(8192),
            created: 3,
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

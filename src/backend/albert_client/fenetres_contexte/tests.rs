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

/// Cas des modèles sans fenêtre déclarée (audio) : tant que la table est
/// fraîche, leur absence est définitive et la recharger n'y changerait rien.
#[test]
fn aucune_reprise_tant_que_la_table_est_fraiche() {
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

/// Le refus reçu d'Albert le 2026-08-22 sur `deepseek-v4-flash`, tel que la
/// couche de reprise l'enveloppe, corps tronqué compris.
const REFUS_ALBERT: &str = "Erreur HTTP 400 Bad Request depuis Albert API: \
     {\"detail\":{\"error\":{\"message\":\"This model's maximum context length is \
     131072 tokens. However, you requested 1 output tokens and your prompt \
     contains at least 131072 input tokens\"}}}";

#[test]
fn la_fenetre_reelle_se_lit_dans_le_refus() {
    assert_eq!(fenetre_citee(REFUS_ALBERT), Some(131_072));
    // Un refus qui ne cite aucune fenêtre ne doit rien corriger.
    assert_eq!(fenetre_citee("Erreur HTTP 503 depuis Albert API: {}"), None);
    assert_eq!(fenetre_citee("maximum context length is zéro"), None);
}

/// Les libellés relevés le 22 août 2026 en sondant les cinq modèles de
/// conversation. Le troisième ne cite aucune fenêtre : rien à en tirer.
#[test]
fn les_trois_libelles_de_refus_d_albert() {
    let ocr = "This model's maximum context length is 16384 tokens. However, you \
               requested 1 output tokens and your prompt contains at least 16384 \
               input tokens";
    let medium = "You passed 139117 input tokens and requested 1 output tokens. \
                  However, the model's context length is only 128000 tokens, \
                  resulting in a maximum input length of 127999 tokens.";
    let large = "max_tokens must be at least 1, got -3830. \
                 (parameter=max_tokens, value=-3830)";

    assert_eq!(fenetre_citee(ocr), Some(16_384));
    assert_eq!(fenetre_citee(medium), Some(128_000));
    assert_eq!(fenetre_citee(large), None);

    // Le verbe est ce qui distingue la limite du dépassement : sans lui, le
    // nombre qui suit peut être la taille refusée, pas la fenêtre.
    assert_eq!(
        fenetre_citee("context length exceeded: 139117 tokens"),
        None
    );
}

/// La correction doit valoir pour tous les noms du modèle : le pourcentage de
/// contexte ne peut pas dépendre de l'alias écrit par le client.
#[test]
fn le_refus_corrige_la_fenetre_sous_tous_les_noms() {
    let table = TableFenetres::default();
    table.remplir(vec![ModelEntry {
        id: "deepseek-v4-flash".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec!["deepseek-ai/DeepSeek-V4-Flash-0731".to_string()],
        max_context_length: Some(524_288),
        created: 0,
    }]);

    let citee = fenetre_citee(REFUS_ALBERT).expect("fenêtre citée");
    assert_eq!(
        table.corriger("deepseek-v4-flash", refus_minime(citee)),
        Some(131_072)
    );

    assert_eq!(table.fenetre_de("deepseek-v4-flash"), Some(131_072));
    assert_eq!(
        table.fenetre_de("deepseek-ai/DeepSeek-V4-Flash-0731"),
        Some(131_072)
    );
    // La page d'état lit `instantane`, pas la table plate.
    assert_eq!(table.instantane()[0].fenetre, 131_072);

    // Refus suivant : la table tient déjà la valeur, rien à signaler.
    assert_eq!(
        table.corriger("deepseek-v4-flash", refus_minime(131_072)),
        None
    );
}

/// Construit un modèle déclaré, sans alias.
fn declare(nom: &str, fenetre: u32) -> ModeleDeclare {
    ModeleDeclare {
        nom: nom.to_string(),
        autres_noms: Vec::new(),
        fenetre,
        declaree: fenetre,
        conversation: true,
        vision: false,
    }
}

/// Le journal doit dire ce qu'un rechargement change, sans quoi une fenêtre
/// bouge en silence.
#[test]
fn le_rechargement_enumere_ses_ecarts() {
    let avant = vec![
        declare("deepseek-v4-flash", 131_072),
        declare("parti", 1024),
    ];
    let apres = vec![
        declare("deepseek-v4-flash", 524_288),
        declare("openweight-code", 262_144),
    ];
    let corriges = HashSet::from(["deepseek-v4-flash".to_string()]);

    let lignes = ecarts(&avant, &corriges, &apres);
    assert_eq!(lignes.len(), 3);

    // Une correction perdue est le seul écart qui alerte.
    assert!(lignes[0].0);
    assert!(lignes[0].1.contains("131072 -> 524288"));
    assert!(lignes[1].1.contains("Modèle apparu : openweight-code"));
    assert!(lignes[2].1.contains("Modèle disparu : parti"));
    assert!(!lignes[1].0 && !lignes[2].0);
}

/// Un rechargement à l'identique ne doit rien écrire.
#[test]
fn un_rechargement_sans_changement_ne_dit_rien() {
    let table = vec![declare("openweight-code", 262_144)];
    assert!(ecarts(&table, &HashSet::new(), &table).is_empty());
}

/// Une fenêtre qui bouge sans correction préalable reste une information,
/// pas une alerte.
#[test]
fn une_fenetre_deplacee_par_albert_ne_declenche_pas_d_alerte() {
    let avant = vec![declare("openweight-code", 262_144)];
    let apres = vec![declare("openweight-code", 524_288)];

    let lignes = ecarts(&avant, &HashSet::new(), &apres);
    assert_eq!(lignes.len(), 1);
    assert!(!lignes[0].0);
    assert!(lignes[0].1.contains("262144 -> 524288"));
}

/// Le mécanisme ne connaît aucun modèle en particulier : il lit le nom refusé
/// et la valeur citée, quels qu'ils soient.
#[test]
fn n_importe_quel_modele_est_corrige_par_son_refus() {
    let table = TableFenetres::default();
    table.remplir(vec![
        ModelEntry {
            id: "mistral-small-3-2-24b-instruct-2506".to_string(),
            model_type: "image-text-to-text".to_string(),
            aliases: vec!["openweight-medium".to_string()],
            max_context_length: Some(128_000),
            created: 1,
        },
        ModelEntry {
            id: "openai/gpt-oss-120b".to_string(),
            model_type: "text-generation".to_string(),
            aliases: vec!["openweight-large".to_string()],
            max_context_length: Some(131_072),
            created: 2,
        },
    ]);

    let refus = "Erreur HTTP 400 Bad Request depuis Albert API: \
                 This model's maximum context length is 32768 tokens.";
    let citee = fenetre_citee(refus).expect("fenêtre citée");
    assert_eq!(
        table.corriger("openweight-medium", refus_minime(citee)),
        Some(32_768)
    );

    // Le modèle visé est corrigé sous tous ses noms.
    assert_eq!(table.fenetre_de("openweight-medium"), Some(32_768));
    assert_eq!(
        table.fenetre_de("mistral-small-3-2-24b-instruct-2506"),
        Some(32_768)
    );
    // Les autres modèles ne bougent pas.
    assert_eq!(table.fenetre_de("openweight-large"), Some(131_072));

    // La valeur annoncée par Albert reste lisible à côté de celle qui fait foi.
    let medium = table
        .instantane()
        .into_iter()
        .find(|m| m.nom == "openweight-medium")
        .expect("modèle présent");
    assert_eq!(medium.fenetre, 32_768);
    assert_eq!(medium.declaree, 128_000);
}

/// Un refus sur un modèle absent de la table reste exploitable : sa valeur
/// vaut mieux qu'une fenêtre inconnue.
#[test]
fn un_modele_absent_de_la_table_prend_quand_meme_la_fenetre_du_refus() {
    let table = TableFenetres::default();
    assert_eq!(
        table.corriger("modele-inconnu", refus_minime(131_072)),
        Some(131_072)
    );
    assert_eq!(table.fenetre_de("modele-inconnu"), Some(131_072));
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

/// L'entrée `openweight-code` telle qu'Albert la déclare, qwen3-coder derrière.
fn entree_qwen() -> ModelEntry {
    ModelEntry {
        id: "Qwen/Qwen3-Coder-30B-A3B-Instruct".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec!["openweight-code".to_string()],
        max_context_length: Some(262_144),
        created: 0,
    }
}

/// Construit une table avec ce seul modèle.
fn table_qwen() -> TableFenetres {
    let table = TableFenetres::default();
    table.remplir(vec![entree_qwen()]);
    table
}

/// Un refus dont la sortie demandée est trop petite pour l'expliquer.
fn refus_minime(citee: u32) -> Refus {
    Refus {
        citee,
        max_tokens: Some(1),
        entree: None,
    }
}

/// Les trois valeurs telles qu'un vrai message d'Albert les donne.
fn refus_lu(message: &str) -> Refus {
    Refus {
        citee: fenetre_citee(message).expect("fenêtre citée"),
        max_tokens: max_tokens_cite(message),
        entree: entree_citee(message),
    }
}

/// Le plancher est une observation : un rechargement de la déclaration ne
/// l'efface pas, contrairement aux rabattements.
#[test]
fn le_plancher_survit_au_rechargement() {
    let table = table_qwen();
    table.observer("openweight-code", 126_098);

    // Rechargement : la déclaration revient telle quelle.
    table.remplir(vec![entree_qwen()]);
    assert_eq!(table.fenetre_de("openweight-code"), Some(262_144));

    // Le plancher, lui, est toujours là : le refus suivant le retrouve.
    assert_eq!(
        table.corriger("openweight-code", refus_minime(262_144)),
        Some(126_098),
        "le plancher doit primer sur la valeur citée"
    );
}

/// Une requête acceptée plus grande que la fenêtre courante la relève, sinon
/// l'occupation dépasserait 100 %.
#[test]
fn observer_releve_une_fenetre_rabattue() {
    let table = table_qwen();
    table.observer("openweight-code", 126_098);
    table.corriger("openweight-code", refus_minime(262_144));
    assert_eq!(table.fenetre_de("openweight-code"), Some(126_098));

    assert!(table.observer("openweight-code", 130_000));
    assert_eq!(table.fenetre_de("openweight-code"), Some(130_000));
    // Sous tous les noms, comme un rabattement.
    assert_eq!(
        table.fenetre_de("Qwen/Qwen3-Coder-30B-A3B-Instruct"),
        Some(130_000)
    );
}

/// Un compte plus petit que la fenêtre ne change rien.
#[test]
fn observer_ne_rabat_jamais_la_fenetre() {
    let table = table_qwen();
    assert!(!table.observer("openweight-code", 1_000));
    assert_eq!(table.fenetre_de("openweight-code"), Some(262_144));
}

/// Le cas mesuré le 2026-08-26 : qwen3-coder cite sa fenêtre déclarée dans son
/// refus. Sans le plancher, la correction ne changerait rien.
#[test]
fn le_refus_qui_cite_la_declaration_retombe_sur_le_plancher() {
    let table = table_qwen();
    table.observer("openweight-code", 126_098);

    let refus = "Erreur HTTP 400 Bad Request depuis Albert API: This model's \
                 maximum context length is 262144 tokens. However, you \
                 requested 16384 output tokens and your prompt contains at \
                 least 262144 input tokens";
    let citee = fenetre_citee(refus).expect("fenêtre citée");
    let sortie = max_tokens_cite(refus);
    assert_eq!(citee, 262_144);
    assert_eq!(sortie, Some(16_384));

    // 126 098 + 16 384 reste sous 262 144 : le refus n'est pas explicable.
    assert_eq!(
        table.corriger("openweight-code", refus_lu(refus)),
        Some(126_098)
    );
    assert_eq!(table.fenetre_de("openweight-code"), Some(126_098));

    // Second refus : la table tient déjà la bonne valeur, elle ne remonte pas.
    assert_eq!(table.corriger("openweight-code", refus_lu(refus)), None);
    assert_eq!(table.fenetre_de("openweight-code"), Some(126_098));
}

/// Un modèle honnêtement déclaré refuse aussi quand l'entrée plus la sortie
/// demandée dépassent sa fenêtre. Ce refus ne prouve rien et ne doit rien
/// rabattre : c'est le cas de Claude Code, qui demande 32 000 jetons de sortie.
#[test]
fn un_refus_explicable_par_la_sortie_demandee_ne_rabat_rien() {
    let table = TableFenetres::default();
    table.remplir(vec![ModelEntry {
        id: "mistral-small-3-2-24b-instruct-2506".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec!["openweight-medium".to_string()],
        max_context_length: Some(128_000),
        created: 0,
    }]);
    table.observer("openweight-medium", 90_000);

    let refus = "Erreur HTTP 400 Bad Request depuis Albert API: You passed \
                 100000 input tokens and requested 32000 output tokens. \
                 However, the model's context length is only 128000 tokens.";
    let lu = refus_lu(refus);
    assert_eq!(lu.entree, Some(100_000));
    assert_eq!(lu.max_tokens, Some(32_000));

    // 100 000 + 32 000 dépasse 128 000 : un modèle honnête refuserait pareil.
    // C'est l'entrée citée qui le dit, le plancher de 90 000 ne suffirait pas.
    assert_eq!(table.corriger("openweight-medium", lu), None);
    assert_eq!(table.fenetre_de("openweight-medium"), Some(128_000));
}

/// Même libellé, entrée assez petite pour que le refus ne s'explique pas : le
/// modèle cite alors une fenêtre qu'il ne sert pas et elle est rabattue.
#[test]
fn une_entree_petite_prouve_que_la_fenetre_citee_est_fausse() {
    let table = TableFenetres::default();
    table.remplir(vec![ModelEntry {
        id: "mistral-small-3-2-24b-instruct-2506".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec!["openweight-medium".to_string()],
        max_context_length: Some(128_000),
        created: 0,
    }]);
    table.observer("openweight-medium", 90_000);

    let refus = "Erreur HTTP 400 Bad Request depuis Albert API: You passed \
                 60000 input tokens and requested 32000 output tokens. \
                 However, the model's context length is only 128000 tokens.";

    // 60 000 + 32 000 tient dans 128 000 : le refus contredit la déclaration.
    assert_eq!(
        table.corriger("openweight-medium", refus_lu(refus)),
        Some(90_000)
    );
    assert_eq!(table.fenetre_de("openweight-medium"), Some(90_000));
}

/// L'entrée ne se lit que dans le libellé Mistral. Celui de vLLM annonce une
/// borne calculée, pas une mesure : la lire ferait juger tout refus explicable.
#[test]
fn l_entree_ne_se_lit_pas_dans_le_libelle_vllm() {
    let vllm = "This model's maximum context length is 16384 tokens. However, you \
                requested 1 output tokens and your prompt contains at least 16384 \
                input tokens";
    let mistral = "You passed 139117 input tokens and requested 1 output tokens. \
                   However, the model's context length is only 128000 tokens.";

    assert_eq!(entree_citee(vllm), None);
    assert_eq!(entree_citee(mistral), Some(139_117));
}

/// Un alias réaffecté à un modèle plus petit ne doit pas garder l'ancien
/// plancher : c'est le minimum des deux valeurs qui est retenu.
#[test]
fn la_valeur_citee_l_emporte_quand_elle_est_sous_le_plancher() {
    let table = table_qwen();
    table.observer("openweight-code", 126_098);

    // Albert réaffecte l'alias : le modèle suivant sert 32 768 et le cite.
    assert_eq!(
        table.corriger("openweight-code", refus_minime(32_768)),
        Some(32_768)
    );
    assert_eq!(table.fenetre_de("openweight-code"), Some(32_768));
}

/// Un plancher appris avant le premier chargement est indexé sous le nom que
/// le client a écrit. Le chargement doit le recaler sur le nom canonique.
#[test]
fn un_plancher_appris_table_vide_est_recale_au_chargement() {
    let table = TableFenetres::default();
    table.observer("Qwen/Qwen3-Coder-30B-A3B-Instruct", 126_098);

    table.remplir(vec![entree_qwen()]);

    // Le refus vise l'alias court : le plancher doit s'y retrouver.
    assert_eq!(
        table.corriger("openweight-code", refus_minime(262_144)),
        Some(126_098)
    );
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

/// Les deux libellés qui citent une fenêtre citent aussi la sortie demandée.
#[test]
fn la_sortie_demandee_se_lit_dans_les_deux_libelles() {
    let ocr = "This model's maximum context length is 16384 tokens. However, you \
               requested 1 output tokens and your prompt contains at least 16384 \
               input tokens";
    let medium = "You passed 139117 input tokens and requested 4096 output tokens. \
                  However, the model's context length is only 128000 tokens.";

    assert_eq!(max_tokens_cite(ocr), Some(1));
    assert_eq!(max_tokens_cite(medium), Some(4_096));
    // Un refus sans ce nombre ne permet pas de juger.
    assert_eq!(
        max_tokens_cite("max_tokens must be at least 1, got -3830"),
        None
    );
}

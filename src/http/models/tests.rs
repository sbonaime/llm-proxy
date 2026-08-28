//! Tests de la liste de modèles servie aux clients : filtrage, préfixe.

use super::*;

#[test]
fn entree_modele_expose_la_fenetre_de_contexte() {
    let entree = entree_modele(ALIAS_MODELE_ALBERT, "openweight-code", &[], Some(393_216));
    assert_eq!(entree["id"], "anthropic-albert/openweight-code");
    assert_eq!(entree["display_name"], "openweight-code");
    assert_eq!(entree["max_context_length"], 393_216);
}

/// `aliases` porte la forme nue de l'id, `type` reste au mot Anthropic.
#[test]
fn entree_modele_annonce_l_alias_nu() {
    let entree = entree_modele(ALIAS_MODELE_ALBERT, "openweight-large", &[], None);
    assert_eq!(entree["aliases"], json!(["openweight-large"]));
    assert_eq!(entree["type"], "model");
}

/// `aliases` porte aussi l'identifiant amont d'Albert : c'est lui que portent
/// les événements de `/v1/me/usage`, et sans lui aucun client ne peut apparier
/// sa consommation au modèle qu'il a choisi ici.
#[test]
fn entree_modele_annonce_l_identifiant_amont() {
    let amont = [
        "Qwen/Qwen3-Coder-30B-A3B-Instruct".to_string(),
        "openweight-code".to_string(),
    ];
    let entree = entree_modele(ALIAS_MODELE_ALBERT, "openweight-code", &amont, None);

    // L'alias reste en tête, et la casse ne crée pas de doublon.
    assert_eq!(
        entree["aliases"],
        json!(["openweight-code", "Qwen/Qwen3-Coder-30B-A3B-Instruct"])
    );
}

#[test]
fn entree_modele_omet_la_fenetre_inconnue() {
    let entree = entree_modele(ALIAS_MODELE_ALBERT, "openweight-large", &[], None);
    assert!(
        entree.get("max_context_length").is_none(),
        "la fenêtre inconnue doit être absente, pas nulle : {}",
        entree
    );
}

/// La clé doit porter le préfixe, sinon l'enrichisseur de Crush n'apparie
/// rien et la fenêtre reste nulle, ce qui coupe sa compaction.
#[test]
fn entree_lmstudio_reprend_l_identifiant_de_v1_models() {
    let entree = entree_lmstudio(
        ALIAS_MODELE_ALBERT,
        &ModeleExpose {
            alias: "openweight-code".to_string(),
            fenetre: Some(393_216),
            vision: false,
            noms_amont: Vec::new(),
        },
    );
    assert_eq!(entree["key"], "anthropic-albert/openweight-code");
    assert_eq!(entree["display_name"], "openweight-code");
    assert_eq!(entree["max_context_length"], 393_216);
    assert_eq!(entree["capabilities"]["vision"], false);
}

#[test]
fn entree_lmstudio_omet_la_fenetre_inconnue() {
    let entree = entree_lmstudio(
        ALIAS_MODELE_ALBERT,
        &ModeleExpose {
            alias: "openweight-large".to_string(),
            fenetre: None,
            vision: true,
            noms_amont: Vec::new(),
        },
    );
    assert!(entree.get("max_context_length").is_none());
    assert_eq!(entree["capabilities"]["vision"], true);
}

/// Préfixe coupé : les deux endpoints servent les alias Albert nus.
#[test]
fn sans_prefixe_les_identifiants_sont_les_alias_albert() {
    let modele = ModeleExpose {
        alias: "openweight-code".to_string(),
        fenetre: Some(393_216),
        vision: false,
        noms_amont: Vec::new(),
    };
    assert_eq!(
        entree_modele("", &modele.alias, &modele.noms_amont, modele.fenetre)["id"],
        "openweight-code"
    );
    assert_eq!(entree_lmstudio("", &modele)["key"], "openweight-code");
}

/// Ce qu'on annonce au client ne doit jamais dépasser ce qu'Albert sert :
/// sinon il se configure sur une limite qui le refusera.
#[test]
fn la_fenetre_annoncee_ne_depasse_pas_celle_que_la_table_tient_pour_vraie() {
    let connues = fenetres_connues(vec![ModeleDeclare {
        nom: "deepseek-v4-flash".to_string(),
        autres_noms: vec!["deepseek-ai/DeepSeek-V4-Flash-0731".to_string()],
        fenetre: 131_072,
        declaree: 524_288,
        conversation: true,
        vision: false,
    }]);

    // Tous les noms du modèle mènent à la valeur corrigée.
    assert_eq!(connues.get("deepseek-v4-flash"), Some(&131_072));
    assert_eq!(
        connues.get("deepseek-ai/DeepSeek-V4-Flash-0731"),
        Some(&131_072)
    );

    // Déclaration trop large : la table plafonne.
    assert_eq!(plafonner(Some(524_288), Some(131_072)), Some(131_072));
    // Déclaration plus étroite que la table : c'est elle qui prime.
    assert_eq!(plafonner(Some(65_536), Some(131_072)), Some(65_536));
    // Modèle absent de la table, ou sans fenêtre déclarée : rien à croiser.
    assert_eq!(plafonner(Some(524_288), None), Some(524_288));
    assert_eq!(plafonner(None, Some(131_072)), Some(131_072));
    assert_eq!(plafonner(None, None), None);
}

/// Le repli doit porter les fenêtres du dernier chargement réussi. Sans
/// elles, un client qui découvre pendant une coupure enregistre des
/// fenêtres nulles et coupe sa compaction.
#[test]
fn repli_depuis_table_conserve_les_fenetres() {
    let connus = vec![
        ModeleDeclare {
            nom: "openweight-code".to_string(),
            autres_noms: vec!["openai/gpt-oss-120b".to_string()],
            fenetre: 262_144,
            declaree: 262_144,
            conversation: true,
            vision: false,
        },
        ModeleDeclare {
            nom: "openweight-small".to_string(),
            autres_noms: Vec::new(),
            fenetre: 128_000,
            declaree: 128_000,
            conversation: true,
            vision: false,
        },
    ];

    let exposes = repli_depuis_table(connus);

    assert_eq!(exposes.len(), 2);
    assert_eq!(exposes[0].alias, "openweight-code");
    assert_eq!(exposes[0].fenetre, Some(262_144));
    assert_eq!(exposes[1].fenetre, Some(128_000));
}

/// Table vide : rien à servir. Inventer des noms ferait démarrer une
/// session qui échouerait au premier message.
#[test]
fn repli_depuis_table_vide_n_invente_rien() {
    assert!(repli_depuis_table(Vec::new()).is_empty());
}

#[test]
fn alias_prefere_retient_l_alias_court() {
    let modele = ModelEntry {
        id: "deepseek-ai/DeepSeek-V4-Flash".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec![
            "deepseek-v4-flash".to_string(),
            "openweight-code".to_string(),
        ],
        max_context_length: Some(393_216),
    };
    assert_eq!(alias_prefere(&modele), "openweight-code");
}

#[test]
fn alias_prefere_retombe_sur_l_id() {
    let modele = ModelEntry {
        id: "albert-large".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec![],
        max_context_length: None,
    };
    assert_eq!(alias_prefere(&modele), "albert-large");
}

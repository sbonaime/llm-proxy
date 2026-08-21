//! Tests de la liste de modèles servie aux clients : filtrage, préfixe.

use super::*;

#[test]
fn entree_modele_expose_la_fenetre_de_contexte() {
    let entree = entree_modele(ALIAS_MODELE_ALBERT, "openweight-code", Some(393_216));
    assert_eq!(entree["id"], "anthropic-albert/openweight-code");
    assert_eq!(entree["display_name"], "openweight-code");
    assert_eq!(entree["max_context_length"], 393_216);
}

#[test]
fn entree_modele_omet_la_fenetre_inconnue() {
    let entree = entree_modele(ALIAS_MODELE_ALBERT, "openweight-large", None);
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
    };
    assert_eq!(
        entree_modele("", &modele.alias, modele.fenetre)["id"],
        "openweight-code"
    );
    assert_eq!(entree_lmstudio("", &modele)["key"], "openweight-code");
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
            conversation: true,
        },
        ModeleDeclare {
            nom: "openweight-small".to_string(),
            autres_noms: Vec::new(),
            fenetre: 128_000,
            conversation: true,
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

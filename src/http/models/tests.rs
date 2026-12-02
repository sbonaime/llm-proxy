//! Tests de la liste de modèles servie aux clients : filtrage, préfixe.

use super::*;

/// Un modèle de conversation, tel que `modeles_exposes` le construit.
fn expose(alias: &str, fenetre: Option<u32>) -> ModeleExpose {
    ModeleExpose {
        alias: alias.to_string(),
        fenetre,
        model_type: "text-generation".to_string(),
        noms_amont: Vec::new(),
    }
}

#[test]
fn entree_modele_expose_la_fenetre_de_contexte() {
    let entree = entree_modele(
        ALIAS_MODELE_ALBERT,
        &expose("openweight-code", Some(393_216)),
    );
    assert_eq!(entree["id"], "anthropic-albert/openweight-code");
    assert_eq!(entree["display_name"], "openweight-code");
    assert_eq!(entree["max_context_length"], 393_216);
}

/// `aliases` porte la forme nue de l'id, `type` reste au mot Anthropic et le
/// type Albert part dans `model_type`.
#[test]
fn entree_modele_annonce_l_alias_nu() {
    let entree = entree_modele(ALIAS_MODELE_ALBERT, &expose("openweight-large", None));
    assert_eq!(entree["aliases"], json!(["openweight-large"]));
    assert_eq!(entree["type"], "model");
    assert_eq!(entree["model_type"], "text-generation");
}

/// `aliases` porte aussi les noms d'Albert : `/v1/usage` ne filtre que sur le
/// nom de routeur et sans lui aucun client ne retrouve la consommation du
/// modèle qu'il a choisi ici.
#[test]
fn entree_modele_annonce_l_identifiant_amont() {
    let mut modele = expose("openweight-code", None);
    modele.noms_amont = vec![
        "Qwen/Qwen3-Coder-30B-A3B-Instruct".to_string(),
        "openweight-code".to_string(),
    ];
    let entree = entree_modele(ALIAS_MODELE_ALBERT, &modele);

    // L'alias reste en tête et la casse ne crée pas de doublon.
    assert_eq!(
        entree["aliases"],
        json!(["openweight-code", "Qwen/Qwen3-Coder-30B-A3B-Instruct"])
    );
}

#[test]
fn entree_modele_omet_la_fenetre_inconnue() {
    let entree = entree_modele(ALIAS_MODELE_ALBERT, &expose("openweight-large", None));
    assert!(
        entree.get("max_context_length").is_none(),
        "la fenêtre inconnue doit être absente, pas nulle : {}",
        entree
    );
}

/// Sur le repli, le type est inconnu : mieux vaut pas de champ qu'un type
/// inventé, sur lequel un client choisirait son modèle.
#[test]
fn entree_modele_omet_le_type_inconnu() {
    let mut modele = expose("openweight-large", None);
    modele.model_type = String::new();
    let entree = entree_modele(ALIAS_MODELE_ALBERT, &modele);
    assert!(entree.get("model_type").is_none());
}

/// Un modèle de transcription est servi sous son id nu : le préfixe le ferait
/// entrer dans le sélecteur de Claude Code, où il n'a rien à faire.
#[test]
fn un_modele_de_transcription_est_servi_sans_prefixe() {
    let mut whisper = expose("whisper-large-v3", None);
    whisper.model_type = "automatic-speech-recognition".to_string();

    let prefixe = prefixe_du_modele(ALIAS_MODELE_ALBERT, &whisper);
    let entree = entree_modele(prefixe, &whisper);

    assert_eq!(entree["id"], "whisper-large-v3");
    assert_eq!(entree["model_type"], "automatic-speech-recognition");
}

/// Un modèle de conversation, lui, garde le préfixe.
#[test]
fn un_modele_de_conversation_garde_le_prefixe() {
    let modele = expose("openweight-code", None);
    assert_eq!(
        prefixe_du_modele(ALIAS_MODELE_ALBERT, &modele),
        ALIAS_MODELE_ALBERT
    );
}

/// Transcription, embeddings et reclassement ont leur route : listés sur
/// `/v1/models`, jamais dans la liste LM Studio qui remplit des sélecteurs de chat.
#[test]
fn seuls_les_modeles_de_conversation_vont_dans_la_liste_lmstudio() {
    for type_modele in [
        "automatic-speech-recognition",
        "text-embeddings-inference",
        "text-classification",
    ] {
        assert!(est_modele_servi(type_modele), "{type_modele}");
        assert!(!est_modele_conversationnel(type_modele), "{type_modele}");
    }
    assert!(!est_modele_servi("image-to-text"));
}

/// La clé doit porter le préfixe, sinon l'enrichisseur de Crush n'apparie
/// rien et la fenêtre reste nulle, ce qui coupe sa compaction.
#[test]
fn entree_lmstudio_reprend_l_identifiant_de_v1_models() {
    let entree = entree_lmstudio(
        ALIAS_MODELE_ALBERT,
        &expose("openweight-code", Some(393_216)),
    );
    assert_eq!(entree["key"], "anthropic-albert/openweight-code");
    assert_eq!(entree["display_name"], "openweight-code");
    assert_eq!(entree["max_context_length"], 393_216);
    assert_eq!(entree["capabilities"]["vision"], false);
}

#[test]
fn entree_lmstudio_omet_la_fenetre_inconnue() {
    let mut modele = expose("openweight-large", None);
    modele.model_type = "image-text-to-text".to_string();

    let entree = entree_lmstudio(ALIAS_MODELE_ALBERT, &modele);
    assert!(entree.get("max_context_length").is_none());
    assert_eq!(entree["capabilities"]["vision"], true);
}

/// Albert déclare gemma `text-generation` : seule la table la dit vision.
#[test]
fn entree_lmstudio_reconnait_un_modele_vision_par_son_nom() {
    let mut modele = expose("gemma-4-31b-it", None);
    modele.model_type = "text-generation".to_string();
    modele.noms_amont = vec![
        "gemma-4-31b-it".to_string(),
        "google/gemma-4-31B-it".to_string(),
    ];

    let entree = entree_lmstudio(ALIAS_MODELE_ALBERT, &modele);
    assert_eq!(entree["capabilities"]["vision"], true);
}

/// Préfixe coupé : les deux endpoints servent les alias Albert nus.
#[test]
fn sans_prefixe_les_identifiants_sont_les_alias_albert() {
    let modele = expose("openweight-code", Some(393_216));
    assert_eq!(entree_modele("", &modele)["id"], "openweight-code");
    assert_eq!(entree_lmstudio("", &modele)["key"], "openweight-code");
}

/// Ce qu'on annonce au client ne doit jamais dépasser ce qu'Albert sert :
/// sinon il se configure sur une limite qui le refusera.
#[test]
fn la_fenetre_annoncee_ne_depasse_pas_celle_que_la_table_tient_pour_vraie() {
    let connues = fenetres_connues(vec![ModeleDeclare {
        nom: "deepseek-v4-flash".to_string(),
        autres_noms: vec!["deepseek-ai/DeepSeek-V4-Flash-0731".to_string()],
        fenetre: Some(131_072),
        declaree: Some(524_288),
        model_type: "text-generation".to_string(),
        conversation: true,
        vision: false,
        vision_table: false,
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
    // Modèle absent de la table ou sans fenêtre déclarée : rien à croiser.
    assert_eq!(plafonner(Some(524_288), None), Some(524_288));
    assert_eq!(plafonner(None, Some(131_072)), Some(131_072));
    assert_eq!(plafonner(None, None), None);
}

/// Le repli doit porter les fenêtres et les types du dernier chargement
/// réussi. Sans fenêtre, un client qui découvre pendant une coupure coupe sa
/// compaction ; sans type, il propose les embeddings dans son menu.
#[test]
fn repli_depuis_table_conserve_les_fenetres_et_les_types() {
    let connus = vec![
        ModeleDeclare {
            nom: "openweight-code".to_string(),
            autres_noms: vec!["openai/gpt-oss-120b".to_string()],
            fenetre: Some(262_144),
            declaree: Some(262_144),
            model_type: "text-generation".to_string(),
            conversation: true,
            vision: false,
            vision_table: false,
        },
        ModeleDeclare {
            nom: "openweight-embeddings".to_string(),
            autres_noms: Vec::new(),
            fenetre: Some(8192),
            declaree: Some(8192),
            model_type: "text-embeddings-inference".to_string(),
            conversation: false,
            vision: false,
            vision_table: false,
        },
    ];

    let exposes = repli_depuis_table(connus);

    assert_eq!(exposes.len(), 2);
    assert_eq!(exposes[0].alias, "openweight-code");
    assert_eq!(exposes[0].fenetre, Some(262_144));
    assert_eq!(exposes[0].model_type, "text-generation");
    assert_eq!(exposes[1].fenetre, Some(8192));
    assert_eq!(exposes[1].model_type, "text-embeddings-inference");
}

/// Table vide : rien à servir. Inventer des noms ferait démarrer une
/// session qui échouerait au premier message.
#[test]
fn repli_depuis_table_vide_n_invente_rien() {
    assert!(repli_depuis_table(Vec::new()).is_empty());
}

/// `/v1/models` nomme un modèle comme la page d'état : l'alias `openweight-*`,
/// sinon son nom le plus court. deepseek s'appelait `deepseek-v4-flash-0731`
/// ici et `deepseek-v4-flash` partout ailleurs.
#[test]
fn le_nom_expose_est_celui_de_la_page_d_etat() {
    let modele = |id: &str, aliases: &[&str]| ModelEntry {
        id: id.to_string(),
        model_type: "text-generation".to_string(),
        aliases: aliases.iter().map(|alias| alias.to_string()).collect(),
        max_context_length: Some(131_072),
        created: 0,
    };
    let liste = exposer(
        vec![
            modele(
                "deepseek-v4-flash-0731",
                &["deepseek-ai/DeepSeek-V4-Flash-0731", "deepseek-v4-flash"],
            ),
            modele("gpt-oss-120b", &["openweight-large", "openai/gpt-oss-120b"]),
            modele("albert-large", &[]),
        ],
        &HashMap::new(),
    );

    let noms: Vec<&str> = liste.iter().map(|expose| expose.alias.as_str()).collect();
    assert_eq!(
        noms,
        ["deepseek-v4-flash", "openweight-large", "albert-large"]
    );
}

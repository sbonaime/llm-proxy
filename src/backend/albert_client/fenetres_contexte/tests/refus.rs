//! Lecture des libellés de refus et correction de la fenêtre qui en découle.

use super::super::*;
use super::refus_minime;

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
    assert_eq!(table.instantane()[0].fenetre, Some(131_072));

    // Refus suivant : la table tient déjà la valeur, rien à signaler.
    assert_eq!(
        table.corriger("deepseek-v4-flash", refus_minime(131_072)),
        None
    );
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
    assert_eq!(medium.fenetre, Some(32_768));
    assert_eq!(medium.declaree, Some(128_000));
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

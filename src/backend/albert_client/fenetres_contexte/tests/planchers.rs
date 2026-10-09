//! Le plancher observé et l'arbitrage entre lui et la valeur qu'un refus cite.

use super::super::*;
use super::refus_minime;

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

/// Albert réaffecte un alias stable à un autre modèle amont, en gardant son
/// nom et sa fenêtre déclarée. Le plancher mesuré sur le précédent ne prouve
/// plus rien et doit disparaître, sans quoi il primerait sur le refus du
/// nouveau et laisserait annoncer une fenêtre qu'il ne sert pas.
#[test]
fn un_alias_qui_change_de_modele_perd_son_plancher() {
    let table = table_qwen();
    table.observer("openweight-code", 126_098);

    let oublis = table.remplir(vec![ModelEntry {
        id: "deepseek-ai/DeepSeek-V4-Flash-0731".to_string(),
        model_type: "text-generation".to_string(),
        aliases: vec!["openweight-code".to_string()],
        max_context_length: Some(262_144),
        created: 0,
    }]);

    assert_eq!(
        oublis,
        vec![
            "openweight-code".to_string(),
            "Qwen/Qwen3-Coder-30B-A3B-Instruct".to_string()
        ],
        "l'alias et l'ancien identifiant sont à oublier"
    );
    assert_eq!(
        table.corriger("openweight-code", refus_minime(131_072)),
        Some(131_072),
        "sans plancher, le refus du nouveau modèle fait seul la fenêtre"
    );
}

/// Un rechargement à l'identique ne doit rien faire oublier : c'est le cas
/// courant, toutes les heures.
#[test]
fn un_rechargement_a_l_identique_n_oublie_rien() {
    let table = table_qwen();
    table.observer("openweight-code", 126_098);

    assert!(table.remplir(vec![entree_qwen()]).is_empty());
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

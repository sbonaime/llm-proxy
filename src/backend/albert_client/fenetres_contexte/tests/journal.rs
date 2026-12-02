//! Ce qu'un rechargement écrit dans le journal quand il change quelque chose.

use super::super::*;

/// Construit un modèle déclaré, sans alias.
fn declare(nom: &str, fenetre: u32) -> ModeleDeclare {
    ModeleDeclare {
        nom: nom.to_string(),
        autres_noms: Vec::new(),
        fenetre: Some(fenetre),
        declaree: Some(fenetre),
        model_type: "text-generation".to_string(),
        conversation: true,
        vision: false,
        vision_table: false,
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

    // Une correction perdue et un modèle disparu alertent, pas un modèle apparu.
    assert!(lignes[0].0);
    assert!(lignes[0].1.contains("131072 -> 524288"));
    assert!(lignes[1].1.contains("Modèle apparu : openweight-code"));
    assert!(lignes[2].1.contains("Modèle disparu : parti"));
    assert!(!lignes[1].0 && lignes[2].0);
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

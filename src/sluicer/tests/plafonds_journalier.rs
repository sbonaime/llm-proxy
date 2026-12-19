//! Les quotas du jour : lecture sur le compte et préséance du refus.

use super::super::plafonds::{quotas_par_routeur, SOURCE_COMPTE, SOURCE_REFUS};
use super::{routeur_jour, sluicer_de_test};

/// Le compte déclare quatre types de quota. Les journaliers étaient ignorés :
/// la page ne les connaissait qu'après un refus, trop tard pour avertir.
/// Valeurs mesurées sur le compte le 2026-09-04.
#[test]
fn les_quotas_du_jour_sont_lus_avec_ceux_de_la_minute() {
    let corps = r#"{"data":[
        {"model":"gpt-oss-120b","limits":[
            {"type":"rpm","value":50},
            {"type":"rpd","value":5000},
            {"type":"tpd","value":null}]},
        {"model":"deepseek-v4-flash","limits":[{"type":"rpm","value":50}]}
    ]}"#;

    let routeurs = quotas_par_routeur(corps).expect("corps lisible");
    assert_eq!(routeurs[0].rpd, Some(5000));
    assert_eq!(routeurs[0].rpm, Some(50));
    // `value` nul veut dire quota non appliqué, pas quota inconnu.
    assert_eq!(routeurs[0].tpd, None);
    assert_eq!(routeurs[1].rpd, None);
}

#[test]
fn le_quota_du_jour_se_range_par_modele() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        routeur_jour("openweight-large", Some(50), Some(5000)),
        routeur_jour("openweight-medium", Some(100), Some(50_000)),
    ]);

    let vue = sluicer.instantane();
    assert_eq!(vue.plafonds.rpd.len(), 2);
    assert_eq!(vue.plafonds.rpd[0].modele, "openweight-large");
    assert_eq!(vue.plafonds.rpd[0].valeur, 5000);
    assert_eq!(vue.plafonds.rpd[0].source, SOURCE_COMPTE);
    // Aucun modèle n'a de quota de jetons par jour : la table reste vide.
    assert!(vue.plafonds.tpd.is_empty());
}

/// Un refus dit ce qu'Albert applique vraiment : il l'emporte sur le compte.
#[test]
fn un_refus_journalier_prime_sur_le_compte() {
    let sluicer = sluicer_de_test();
    sluicer
        .plafonds
        .retenir_routeurs(vec![routeur_jour("m", Some(50), Some(5000))]);

    sluicer.apprendre_du_refus(
        "m",
        r#"{"detail":"500 requests per day exceeded (remaining: 0)."}"#,
    );

    // Un nouveau relevé du compte ne reprend pas la main sur le refus.
    sluicer
        .plafonds
        .retenir_routeurs(vec![routeur_jour("m", Some(50), Some(5000))]);

    let vue = sluicer.instantane();
    assert_eq!(vue.plafonds.rpd[0].valeur, 500);
    assert_eq!(vue.plafonds.rpd[0].source, SOURCE_REFUS);

    // Un refus qui cite la valeur déjà connue n'apprend rien : pas de ligne de
    // journal pour la répéter. Un refus qui la contredit, si.
    assert!(!sluicer.plafonds.retenir_rpd("m", 500));
    assert!(sluicer.plafonds.retenir_rpd("m", 400));
}

/// Un quota retiré du compte disparaît de la page au relevé suivant : le
/// contraire laisserait un chiffre périmé sans le dire.
#[test]
fn un_quota_du_jour_retire_du_compte_disparait() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        routeur_jour("m", Some(50), Some(5000)),
        routeur_jour("autre", Some(100), Some(50_000)),
    ]);
    assert_eq!(sluicer.instantane().plafonds.rpd.len(), 2);

    sluicer.plafonds.retenir_routeurs(vec![
        routeur_jour("m", Some(50), Some(5000)),
        routeur_jour("autre", Some(100), None),
    ]);

    let vue = sluicer.instantane();
    assert_eq!(vue.plafonds.rpd.len(), 1);
    assert_eq!(vue.plafonds.rpd[0].modele, "m");
}

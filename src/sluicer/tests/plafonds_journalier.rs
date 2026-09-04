//! Les quotas du jour : lecture sur le compte, rattachement par rang et
//! préséance du refus.

use super::super::plafonds::{quotas_par_routeur, SOURCE_COMPTE, SOURCE_REFUS};
use super::{routeur_jour, sluicer_de_test};

/// Le compte déclare quatre types de quota. Les journaliers étaient ignorés :
/// la page ne les connaissait qu'après un refus, trop tard pour avertir.
/// Valeurs mesurées sur le compte le 2026-09-04.
#[test]
fn les_quotas_du_jour_sont_lus_avec_ceux_de_la_minute() {
    let corps = r#"{"limits":[
        {"router_id":337,"type":"rpm","value":50},
        {"router_id":337,"type":"rpd","value":5000},
        {"router_id":337,"type":"tpd","value":null},
        {"router_id":1090,"type":"rpm","value":50}
    ]}"#;

    let routeurs = quotas_par_routeur(corps).expect("corps lisible");
    assert_eq!(routeurs[0].rpd, Some(5000));
    assert_eq!(routeurs[0].rpm, Some(50));
    // `value` nul veut dire quota non appliqué, pas quota inconnu.
    assert_eq!(routeurs[0].tpd, None);
    assert_eq!(routeurs[1].rpd, None);
}

/// Le quota du jour se rattache par le rang comme celui de la minute.
#[test]
fn le_quota_du_jour_se_rattache_par_le_rang() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        routeur_jour(337, Some(50), Some(5000)),
        routeur_jour(338, Some(100), Some(50_000)),
    ]);
    sluicer.declarer_modeles(vec![
        ("openweight-large".to_string(), Vec::new()),
        ("openweight-medium".to_string(), Vec::new()),
    ]);

    let vue = sluicer.instantane();
    assert_eq!(vue.plafonds.rpd.len(), 2);
    assert_eq!(vue.plafonds.rpd[0].modele, "openweight-large");
    assert_eq!(vue.plafonds.rpd[0].valeur, 5000);
    assert_eq!(vue.plafonds.rpd[0].source, SOURCE_COMPTE);
    // Aucun routeur ne déclare de quota de jetons par jour : la table reste vide.
    assert!(vue.plafonds.tpd.is_empty());
}

/// Rangs et modèles en désaccord : pas de quota du jour non plus. Un décalage
/// donnerait à chaque modèle le quota du voisin.
#[test]
fn un_ecart_de_longueur_ne_pose_aucun_quota_du_jour() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        routeur_jour(1, Some(50), Some(5000)),
        routeur_jour(2, Some(100), Some(50_000)),
        routeur_jour(3, Some(100), Some(50_000)),
    ]);
    sluicer.declarer_modeles(vec![
        ("m".to_string(), Vec::new()),
        ("autre".to_string(), Vec::new()),
    ]);

    assert!(sluicer.instantane().plafonds.rpd.is_empty());
}

/// Un refus dit ce qu'Albert applique vraiment, la valeur du compte dépend d'un
/// rang qui peut être faux : le refus reste.
#[test]
fn un_refus_journalier_prime_sur_le_compte() {
    let sluicer = sluicer_de_test();
    sluicer
        .plafonds
        .retenir_routeurs(vec![routeur_jour(1, Some(50), Some(5000))]);
    sluicer.declarer_modeles(vec![("m".to_string(), Vec::new())]);

    sluicer.apprendre_du_refus(
        "m",
        r#"{"detail":"500 requests per day exceeded (remaining: 0)."}"#,
    );

    // Un nouveau relevé du compte ne reprend pas la main sur le refus.
    sluicer
        .plafonds
        .retenir_routeurs(vec![routeur_jour(1, Some(50), Some(5000))]);
    sluicer.declarer_modeles(vec![("m".to_string(), Vec::new())]);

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
    let modeles = vec![
        ("m".to_string(), Vec::new()),
        ("autre".to_string(), Vec::new()),
    ];
    sluicer.plafonds.retenir_routeurs(vec![
        routeur_jour(1, Some(50), Some(5000)),
        routeur_jour(2, Some(100), Some(50_000)),
    ]);
    sluicer.declarer_modeles(modeles.clone());
    assert_eq!(sluicer.instantane().plafonds.rpd.len(), 2);

    sluicer.plafonds.retenir_routeurs(vec![
        routeur_jour(1, Some(50), Some(5000)),
        routeur_jour(2, Some(100), None),
    ]);
    sluicer.declarer_modeles(modeles);

    let vue = sluicer.instantane();
    assert_eq!(vue.plafonds.rpd.len(), 1);
    assert_eq!(vue.plafonds.rpd[0].modele, "m");
}

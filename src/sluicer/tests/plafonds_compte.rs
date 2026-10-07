//! Ce que `/v1/me/info` apprend : lecture des quotas, rattachement par rang et
//! repli prudent quand la déduction est impossible.

use super::super::plafonds::{
    aligner, plafond_applicable, quotas_par_routeur, QuotaRouteur, SOURCE_COMPTE, SOURCE_PRUDENT,
};
use super::super::*;
use super::{routeur, sluicer_avec_rpm, sluicer_de_test};

/// Le compte rend une limite par routeur et par type, `value` nul quand la
/// limite ne s'applique pas.
#[test]
fn les_plafonds_tpm_du_compte_se_lisent_par_routeur() {
    let corps = r#"{
        "object": "userInfo",
        "limits": [
            {"router_id": 337, "type": "rpm", "value": 50},
            {"router_id": 337, "type": "tpm", "value": 246000},
            {"router_id": 339, "type": "tpm", "value": 246000},
            {"router_id": 342, "type": "tpm", "value": null},
            {"router_id": 420, "type": "tpm", "value": 128000}
        ]
    }"#;

    let routeurs = quotas_par_routeur(corps).expect("corps lisible");
    let declares: Vec<Option<u64>> = routeurs.iter().map(|r| r.tpm).collect();
    assert_eq!(
        declares,
        vec![Some(246000), Some(246000), None, Some(128000)]
    );
}

#[test]
fn un_corps_illisible_ne_donne_pas_de_plafond() {
    assert!(quotas_par_routeur("pas du json").is_err());
}

/// Le compte donne ses quotas par routeur sans nommer le modèle. Chez Albert un
/// modèle est un routeur et les identifiants suivent l'ordre de création : le
/// rang suffit à les rattacher. Valeurs mesurées sur le compte le 2026-09-02.
#[test]
fn les_plafonds_du_compte_se_rattachent_par_le_rang() {
    let routeurs = vec![
        routeur(337, Some(10), Some(128_000)),
        routeur(338, Some(50), Some(128_000)),
        routeur(342, Some(500), None),
        routeur(420, Some(50), Some(246_000)),
    ];
    let modeles = vec![
        "openweight-large".to_string(),
        "openweight-code".to_string(),
        "bge-m3".to_string(),
        "openweight-medium".to_string(),
    ];

    let rpm =
        aligner(&routeurs, &modeles, |r| r.rpm).expect("les deux listes ont la même longueur");
    assert_eq!(rpm.get("openweight-large"), Some(&10));
    assert_eq!(rpm.get("bge-m3"), Some(&500));
    assert_eq!(rpm.get("openweight-medium"), Some(&50));

    // La même mécanique sert les jetons : c'est le rang qui rattache, pas la
    // grandeur.
    let tpm = aligner(&routeurs, &modeles, |r| r.tpm).expect("même longueur");
    assert_eq!(tpm.get("openweight-medium"), Some(&246_000));
    // Le routeur d'embeddings ne déclare pas de TPM : pas de plafond, non un
    // plafond inconnu.
    assert_eq!(tpm.get("bge-m3"), None);
}

/// Le compte hétérogène ne bride plus les modèles mieux dotés : chacun prend le
/// plafond de son routeur. Valeurs du compte d'Olivier, mesurées le 2026-09-02.
#[test]
fn chaque_modele_prend_le_plafond_de_jetons_de_son_routeur() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        routeur(1, Some(50), Some(128_000)),
        routeur(2, Some(50), Some(246_000)),
        routeur(3, Some(500), None),
    ]);
    sluicer.declarer_modeles(vec![
        ("openweight-medium".to_string(), Vec::new()),
        ("deepseek-v4-flash".to_string(), Vec::new()),
        ("openweight-embeddings".to_string(), Vec::new()),
    ]);

    assert_eq!(sluicer.plafonds.tpm_de("openweight-medium"), Some(128_000));
    assert_eq!(sluicer.plafonds.tpm_de("deepseek-v4-flash"), Some(246_000));
    // Routeur sans plafond de jetons : aucune retenue, non le plus bas des
    // autres, qui aurait bridé les embeddings sans raison.
    assert_eq!(sluicer.plafonds.tpm_de("openweight-embeddings"), None);
}

/// Routeur sans plafond de jetons et compte rattaché : aucune retenue pour ce
/// modèle. Le repli global lui imposerait celui des modèles de conversation.
#[test]
fn un_routeur_sans_jetons_ne_retombe_pas_sur_le_plafond_commun() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_tpm(128_000, SOURCE_PRUDENT);
    sluicer.plafonds.retenir_routeurs(vec![
        routeur(1, Some(50), Some(128_000)),
        routeur(2, Some(500), None),
    ]);
    sluicer.declarer_modeles(vec![
        ("openweight-medium".to_string(), Vec::new()),
        ("openweight-embeddings".to_string(), Vec::new()),
    ]);

    assert!(sluicer.plafonds.aligne());
    assert_eq!(sluicer.plafonds.tpm_de("openweight-embeddings"), None);
    assert_eq!(sluicer.plafonds.tpm_de("openweight-medium"), Some(128_000));
}

/// Déduction impossible : le plus bas plafond du compte revient, pour tous.
/// C'est prudent et faux, mais c'est tout ce que le compte permet de dire.
#[test]
fn sans_alignement_le_plus_bas_plafond_sert_a_tous() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_tpm(128_000, SOURCE_PRUDENT);
    // Douze routeurs pour deux modèles servis : le garde-fou refuse.
    sluicer
        .plafonds
        .retenir_routeurs(vec![routeur(1, Some(50), Some(128_000)); 12]);
    sluicer.declarer_modeles(vec![
        ("openweight-medium".to_string(), Vec::new()),
        ("deepseek-v4-flash".to_string(), Vec::new()),
    ]);

    assert!(!sluicer.plafonds.aligne());
    assert_eq!(sluicer.plafonds.tpm_de("deepseek-v4-flash"), Some(128_000));
    assert_eq!(sluicer.plafonds.tpm_de("inconnu"), Some(128_000));
}

/// Un routeur sans backend garde son quota mais disparaît de `/v1/models` :
/// aligner sur des listes inégales attribuerait tous les plafonds au mauvais
/// modèle. Mieux vaut ne rien déduire.
#[test]
fn un_ecart_de_longueur_annule_la_deduction() {
    let routeurs = vec![routeur(337, Some(10), None), routeur(338, Some(50), None)];
    let rpm = |r: &QuotaRouteur| r.rpm;
    assert_eq!(aligner(&routeurs, &["seul".to_string()], rpm), None);
    assert_eq!(aligner(&routeurs, &[], rpm), None);
    assert_eq!(aligner(&Vec::new(), &["seul".to_string()], rpm), None);
}

/// Un routeur retiré du compte est nommé avec son modèle. Vu le 2026-10-07.
#[test]
fn un_routeur_retire_du_compte_est_nomme_par_son_modele() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        routeur(1086, Some(100), Some(246_000)),
        routeur(1090, Some(50), Some(246_000)),
    ]);
    sluicer.declarer_modeles(vec![
        ("openweight-ocr".to_string(), Vec::new()),
        ("deepseek-v4-flash".to_string(), Vec::new()),
    ]);
    assert!(sluicer.plafonds.routeurs_absents().is_empty());

    sluicer
        .plafonds
        .retenir_routeurs(vec![routeur(1086, Some(100), Some(246_000))]);

    assert!(!sluicer.plafonds.aligne());
    assert_eq!(
        sluicer.plafonds.routeurs_absents(),
        vec!["routeur 1090 (deepseek-v4-flash)"]
    );
}

/// Un routeur sans plafond RPM garde sa place : c'est le rang qui porte le
/// rattachement, un trou décalerait tout le reste.
#[test]
fn un_routeur_sans_plafond_garde_son_rang() {
    let corps = r#"{"limits":[
        {"router_id":1085,"type":"rpm","value":null},
        {"router_id":337,"type":"rpm","value":10},
        {"router_id":337,"type":"tpm","value":128000},
        {"router_id":420,"type":"rpm","value":50}
    ]}"#;

    let routeurs = quotas_par_routeur(corps).expect("corps lisible");
    assert_eq!(
        routeurs,
        vec![
            routeur(337, Some(10), Some(128_000)),
            routeur(420, Some(50), None),
            routeur(1085, None, None)
        ]
    );

    let modeles = vec!["a".to_string(), "b".to_string(), "c".to_string()];
    let deduits = aligner(&routeurs, &modeles, |r| r.rpm).expect("trois pour trois");
    assert_eq!(deduits.get("a"), Some(&10));
    assert_eq!(deduits.get("b"), Some(&50));
    // Le troisième n'a pas de plafond, mais il a occupé son rang.
    assert_eq!(deduits.get("c"), None);
}

/// Les deux moitiés du calcul n'arrivent pas ensemble : le compte d'un côté, la
/// liste des modèles de l'autre. La déduction attend la seconde ; `ALBERT_RPM`
/// l'emporte sur elle, une valeur écrite à la main étant délibérée.
#[test]
fn la_deduction_attend_les_deux_moities_et_cede_a_la_configuration() {
    let sluicer = sluicer_avec_rpm(true, 0, HashMap::from([("m".to_string(), 7)]));

    sluicer
        .plafonds
        .retenir_routeurs(vec![routeur(1, Some(10), None), routeur(2, Some(50), None)]);
    // Sans les modèles, rien à rattacher.
    assert_eq!(sluicer.plafonds.rpm_connu("autre"), None);

    sluicer.declarer_modeles(vec![
        ("m".to_string(), Vec::new()),
        ("autre".to_string(), Vec::new()),
    ]);
    assert_eq!(sluicer.plafonds.rpm_connu("autre"), Some(50));
    // "m" est nommé par ALBERT_RPM : la configuration prime sur la déduction.
    assert_eq!(sluicer.plafonds.rpm_connu("m"), Some(7));

    let poses = sluicer.plafonds.rpm_poses();
    assert_eq!(poses.len(), 2);
    let sources: Vec<&str> = poses.iter().map(|(_, pose)| pose.source).collect();
    assert!(sources.contains(&plafonds::SOURCE_COMPTE));
    assert!(sources.contains(&plafonds::SOURCE_CONFIG));
}

/// Depuis que le compte est hétérogène, abandonner tout contrôle laissait
/// partir les requêtes vers un 429 TPM. Le plus bas plafond est prudent : il ne
/// dépasse jamais le vrai, quel que soit le modèle visé.
#[test]
fn plusieurs_plafonds_donnent_le_plus_bas() {
    assert_eq!(
        plafond_applicable(&[128000, 246000]),
        (Some(128000), SOURCE_PRUDENT)
    );
    // Valeur unique : elle vaut pour tous, sans réserve à afficher.
    assert_eq!(plafond_applicable(&[246000]), (Some(246000), SOURCE_COMPTE));
    // Compte muet : rien à appliquer et la page doit le dire.
    assert_eq!(plafond_applicable(&[]), (None, SOURCE_PRUDENT));
}

/// Un relevé raté au démarrage (réseau pas prêt) attendait six heures.
#[tokio::test]
async fn un_releve_manque_se_retente_dans_la_minute() {
    let sluicer = sluicer_de_test();
    let delai = sluicer.plafonds.resoudre_tpm().await;
    assert!(delai <= std::time::Duration::from_secs(60));
}

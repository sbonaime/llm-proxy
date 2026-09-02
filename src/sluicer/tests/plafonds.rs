//! Ce que le compte, la configuration et les refus disent des plafonds.

use super::super::plafonds::{
    aligner, plafond_applicable, plafond_unique, quotas_par_routeur, rpd_cite, rpm_cite, tpd_cite,
    tpm_declares, SOURCE_COMPTE, SOURCE_PRUDENT,
};
use super::super::plafonds::{ATTENTE_RPM_MAX, ATTENTE_TPM_MAX};
use super::super::*;
use super::{sluicer_avec_rpm, sluicer_de_test};

/// Le compte rend une limite par routeur et par type, `value` nul quand la
/// limite ne s'applique pas. Seuls les plafonds TPM réels nous intéressent.
#[test]
fn les_plafonds_tpm_du_compte_sont_dedupliques() {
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

    assert_eq!(tpm_declares(corps).unwrap(), vec![128000, 246000]);
}

#[test]
fn un_corps_illisible_ne_donne_pas_de_plafond() {
    assert!(tpm_declares("pas du json").is_err());
}

/// Le compte n'associe pas ses plafonds aux modèles. Une valeur unique
/// s'applique donc à tous ; plusieurs, et c'est la plus basse qui sert, faute
/// de savoir à qui vont les autres.
#[test]
fn le_plafond_ne_s_applique_que_s_il_est_unique() {
    assert_eq!(plafond_unique(&[246000]), Some(246000));
    assert_eq!(plafond_unique(&[]), None);
    assert_eq!(plafond_unique(&[128000, 246000]), None);
}

/// Le plafond posé par `TPM_LIMITES=<nombre>` s'affiche avec sa source, et un
/// refus d'Albert l'écrase : lui seul mesure la vérité.
#[test]
fn un_plafond_configure_cede_devant_un_refus() {
    let sluicer = sluicer_de_test();
    sluicer
        .plafonds
        .retenir_tpm(246_000, plafonds::SOURCE_CONFIG);

    let pose = sluicer.plafonds.tpm_pose().expect("plafond posé");
    assert_eq!(pose.valeur, 246_000);
    assert_eq!(pose.source, plafonds::SOURCE_CONFIG);

    sluicer.apprendre_du_refus(
        "m",
        r#"{"detail":"128000 input tokens per minute exceeded (remaining: 0)."}"#,
    );
    // Le refus range sous son modèle, la valeur posée à la main reste globale.
    assert_eq!(sluicer.plafonds.tpm_de("m"), Some(128_000));
    assert_eq!(
        sluicer.plafonds.tpm_pose().expect("plafond posé").source,
        plafonds::SOURCE_CONFIG
    );
    // Un autre modèle garde la valeur posée à la main.
    assert_eq!(sluicer.plafonds.tpm_de("autre"), Some(246_000));
}

/// Le compte donne ses quotas par routeur sans nommer le modèle. Chez Albert un
/// modèle est un routeur et les identifiants suivent l'ordre de création : le
/// rang suffit à les rattacher. Valeurs mesurées sur le compte le 2026-09-02.
#[test]
fn les_plafonds_du_compte_se_rattachent_par_le_rang() {
    let routeurs = vec![
        (337, Some(10), Some(128_000)),
        (338, Some(50), Some(128_000)),
        (342, Some(500), None),
        (420, Some(50), Some(246_000)),
    ];
    let modeles = vec![
        "openweight-large".to_string(),
        "openweight-code".to_string(),
        "bge-m3".to_string(),
        "openweight-medium".to_string(),
    ];

    let rpm = aligner(&routeurs, &modeles, |(_, rpm, _)| *rpm)
        .expect("les deux listes ont la même longueur");
    assert_eq!(rpm.get("openweight-large"), Some(&10));
    assert_eq!(rpm.get("bge-m3"), Some(&500));
    assert_eq!(rpm.get("openweight-medium"), Some(&50));

    // La même mécanique sert les jetons : c'est le rang qui rattache, pas la
    // grandeur.
    let tpm = aligner(&routeurs, &modeles, |(_, _, tpm)| *tpm).expect("même longueur");
    assert_eq!(tpm.get("openweight-medium"), Some(&246_000));
    // Le routeur d'embeddings ne déclare pas de TPM : pas de plafond, et non un
    // plafond inconnu.
    assert_eq!(tpm.get("bge-m3"), None);
}

/// Le compte hétérogène ne bride plus les modèles mieux dotés : chacun prend le
/// plafond de son routeur. Valeurs du compte d'Olivier, mesurées le 2026-09-02.
#[test]
fn chaque_modele_prend_le_plafond_de_jetons_de_son_routeur() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        (1, Some(50), Some(128_000)),
        (2, Some(50), Some(246_000)),
        (3, Some(500), None),
    ]);
    sluicer.declarer_modeles(vec![
        ("openweight-medium".to_string(), Vec::new()),
        ("deepseek-v4-flash".to_string(), Vec::new()),
        ("openweight-embeddings".to_string(), Vec::new()),
    ]);

    assert_eq!(sluicer.plafonds.tpm_de("openweight-medium"), Some(128_000));
    assert_eq!(sluicer.plafonds.tpm_de("deepseek-v4-flash"), Some(246_000));
    // Routeur sans plafond de jetons : aucune retenue, et non le plus bas des
    // autres, qui aurait bridé les embeddings sans raison.
    assert_eq!(sluicer.plafonds.tpm_de("openweight-embeddings"), None);
}

/// Un refus ne parle que du modèle refusé. Rangé globalement, il bridait tous
/// les autres jusqu'à sa péremption.
#[test]
fn un_refus_de_jetons_ne_bride_que_son_modele() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        (1, Some(50), Some(128_000)),
        (2, Some(50), Some(246_000)),
    ]);
    sluicer.declarer_modeles(vec![
        ("openweight-medium".to_string(), Vec::new()),
        ("deepseek-v4-flash".to_string(), Vec::new()),
    ]);

    sluicer.apprendre_du_refus(
        "openweight-medium",
        r#"{"detail":"100000 input tokens per minute exceeded (remaining: 0)."}"#,
    );
    assert_eq!(sluicer.plafonds.tpm_de("openweight-medium"), Some(100_000));
    assert_eq!(sluicer.plafonds.tpm_de("deepseek-v4-flash"), Some(246_000));

    // Le refus périmé, la déduction du compte reprend la main.
    sluicer.plafonds.perimer_tpm("openweight-medium");
    assert_eq!(sluicer.plafonds.tpm_de("openweight-medium"), Some(128_000));
    // Le voisin n'a jamais bougé.
    assert_eq!(sluicer.plafonds.tpm_de("deepseek-v4-flash"), Some(246_000));
}

/// Routeur sans plafond de jetons et compte rattaché : aucune retenue pour ce
/// modèle. Le repli global lui imposerait celui des modèles de conversation.
#[test]
fn un_routeur_sans_jetons_ne_retombe_pas_sur_le_plafond_commun() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_tpm(128_000, SOURCE_PRUDENT);
    sluicer
        .plafonds
        .retenir_routeurs(vec![(1, Some(50), Some(128_000)), (2, Some(500), None)]);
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
        .retenir_routeurs(vec![(1, Some(50), Some(128_000)); 12]);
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
    let routeurs = vec![(337, Some(10), None), (338, Some(50), None)];
    let rpm = |r: &(u64, Option<u32>, Option<u64>)| r.1;
    assert_eq!(aligner(&routeurs, &["seul".to_string()], rpm), None);
    assert_eq!(aligner(&routeurs, &[], rpm), None);
    assert_eq!(aligner(&Vec::new(), &["seul".to_string()], rpm), None);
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
            (337, Some(10), Some(128_000)),
            (420, Some(50), None),
            (1085, None, None)
        ]
    );

    let modeles = vec!["a".to_string(), "b".to_string(), "c".to_string()];
    let deduits = aligner(&routeurs, &modeles, |(_, rpm, _)| *rpm).expect("trois pour trois");
    assert_eq!(deduits.get("a"), Some(&10));
    assert_eq!(deduits.get("b"), Some(&50));
    // Le troisième n'a pas de plafond, mais il a occupé son rang.
    assert_eq!(deduits.get("c"), None);
}

/// Les deux moitiés du calcul n'arrivent pas ensemble : le compte d'un côté, la
/// liste des modèles de l'autre. La déduction attend la seconde, et `ALBERT_RPM`
/// l'emporte sur elle, une valeur écrite à la main étant délibérée.
#[test]
fn la_deduction_attend_les_deux_moities_et_cede_a_la_configuration() {
    let sluicer = sluicer_avec_rpm(true, 0, HashMap::from([("m".to_string(), 7)]));

    sluicer
        .plafonds
        .retenir_routeurs(vec![(1, Some(10), None), (2, Some(50), None)]);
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

/// Le plafond de `ALBERT_RPM` sert de repli : un refus l'emporte tant qu'il est
/// frais, et à sa péremption on y retombe au lieu de repartir en rafale de 429.
#[test]
fn un_rpm_configure_reprend_la_main_a_la_peremption() {
    let sluicer = sluicer_avec_rpm(true, 0, HashMap::from([("m".to_string(), 20)]));
    assert_eq!(sluicer.plafonds.rpm_connu("m"), Some(20));

    // Un refus qui cite la valeur configurée n'annonce pas un nouveau plafond.
    assert!(!sluicer.plafonds.retenir_rpm("m", 20));

    assert!(sluicer.plafonds.retenir_rpm("m", 5));
    assert_eq!(sluicer.plafonds.rpm_connu("m"), Some(5));
    let poses = sluicer.plafonds.rpm_poses();
    assert_eq!(poses.len(), 1);
    assert_eq!(poses[0].1.source, plafonds::SOURCE_REFUS);

    sluicer.plafonds.perimer_rpm("m");
    assert_eq!(sluicer.plafonds.rpm_connu("m"), Some(20));
    let poses = sluicer.plafonds.rpm_poses();
    assert_eq!(poses.len(), 1);
    assert_eq!(poses[0].1.valeur, 20);
    assert_eq!(poses[0].1.source, plafonds::SOURCE_CONFIG);

    // Un modèle absent de la configuration reste sans plafond connu.
    assert_eq!(sluicer.plafonds.rpm_connu("autre"), None);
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
    // Compte muet : rien à appliquer, et la page doit le dire.
    assert_eq!(plafond_applicable(&[]), (None, SOURCE_PRUDENT));
}

/// En deçà de la fenêtre, l'attente est tronquée et la requête part vers un
/// 429 certain.
#[test]
fn les_seuils_d_attente_couvrent_la_fenetre_glissante() {
    assert!(ATTENTE_TPM_MAX >= FENETRE_QUOTA);
    assert!(ATTENTE_RPM_MAX >= FENETRE_QUOTA);
}

/// Le corps réel d'un refus RPM d'Albert.
#[test]
fn le_plafond_est_lu_dans_le_refus() {
    let corps = r#"{"detail":"10 requests per minute exceeded (remaining: 0)."}"#;
    assert_eq!(rpm_cite(corps), Some(10));
}

/// Un refus de jetons ne doit pas être pris pour un refus de requêtes : le
/// motif est différent et le chiffre n'a pas le même sens.
#[test]
fn un_refus_de_jetons_n_est_pas_un_plafond_de_requetes() {
    let corps = r#"{"detail":"128000 input tokens per minute exceeded."}"#;
    assert_eq!(rpm_cite(corps), None);
}

/// Une limite journalière porte un autre motif et ne doit rien apprendre ici :
/// la temporisation à la minute n'y répondrait pas.
#[test]
fn un_refus_journalier_n_apprend_rien() {
    let corps = r#"{"detail":"500 requests per day exceeded (remaining: 0)."}"#;
    assert_eq!(rpm_cite(corps), None);
}

/// Le même refus lu par le bon motif donne le quota du jour. C'est la seule
/// source qui nomme le modèle : /v1/me/info ne parle qu'en numéros de routeur.
#[test]
fn un_refus_journalier_donne_le_quota_du_jour() {
    let corps = r#"{"detail":"500 requests per day exceeded (remaining: 0)."}"#;
    assert_eq!(rpd_cite(corps), Some(500));
    assert_eq!(tpd_cite(corps), None);
}

/// Le libellé du TPD n'a pas encore été observé : les deux formes plausibles
/// sont acceptées, celle du TPM d'abord.
#[test]
fn les_deux_libelles_de_tpd_sont_acceptes() {
    let avec_entree = r#"{"detail":"1280000 input tokens per day exceeded."}"#;
    let sans_entree = r#"{"detail":"1280000 tokens per day exceeded."}"#;
    assert_eq!(tpd_cite(avec_entree), Some(1_280_000));
    assert_eq!(tpd_cite(sans_entree), Some(1_280_000));
    // Et un refus à la minute ne doit pas passer pour un quota du jour.
    assert_eq!(
        tpd_cite(r#"{"detail":"246000 input tokens per minute exceeded."}"#),
        None
    );
}

/// Le quota du jour ne périme pas au bout d'une heure, contrairement au RPM :
/// il ne bouge qu'avec le compte, et un refus journalier est rare.
#[test]
fn le_quota_du_jour_remonte_dans_l_instantane() {
    let sluicer = sluicer_de_test();
    sluicer.apprendre_du_refus(
        "m",
        r#"{"detail":"1000 requests per day exceeded (remaining: 0)."}"#,
    );

    let vue = sluicer.instantane();
    assert_eq!(vue.plafonds.rpd.len(), 1);
    assert_eq!(vue.plafonds.rpd[0].modele, "m");
    assert_eq!(vue.plafonds.rpd[0].valeur, 1000);
    assert!(vue.plafonds.tpd.is_empty());
    // Le refus journalier n'a pas touché au plafond à la minute.
    assert!(vue.plafonds.rpm.is_empty());
}

/// Libellé sans chiffre : rien à retenir plutôt qu'un zéro qui bloquerait le
/// modèle.
#[test]
fn un_libelle_sans_chiffre_ne_rend_rien() {
    assert_eq!(
        rpm_cite(r#"{"detail":"requests per minute exceeded."}"#),
        None
    );
}

#[test]
fn un_plafond_appris_se_relit() {
    let sluicer = sluicer_de_test();
    assert_eq!(sluicer.plafonds.rpm_connu("m"), None);

    assert!(
        sluicer.plafonds.retenir_rpm("m", 50),
        "première valeur, donc nouvelle"
    );
    assert_eq!(sluicer.plafonds.rpm_connu("m"), Some(50));

    assert!(
        !sluicer.plafonds.retenir_rpm("m", 50),
        "même valeur, rien de nouveau"
    );
    assert!(sluicer.plafonds.retenir_rpm("m", 100), "valeur changée");
    assert_eq!(sluicer.plafonds.rpm_connu("m"), Some(100));
}

/// Un plafond appris pour un modèle ne s'applique pas aux autres : c'est toute
/// la raison de l'apprendre du refus plutôt que du compte.
#[test]
fn un_plafond_ne_deborde_pas_sur_un_autre_modele() {
    let sluicer = sluicer_de_test();
    sluicer.apprendre_du_refus(
        "openweight-code",
        r#"{"detail":"50 requests per minute exceeded (remaining: 0)."}"#,
    );
    assert_eq!(sluicer.plafonds.rpm_connu("openweight-code"), Some(50));
    assert_eq!(sluicer.plafonds.rpm_connu("openweight-large"), None);
}

//! Ce qu'un 429 apprend : lecture des libellés, portée du plafond appris et
//! retour à la configuration à la péremption. Les en-têtes d'une réponse
//! apprennent la même chose depuis Albert 0.9.1.

use super::super::plafonds::{rpd_cite, rpm_cite, tpd_cite};
use super::super::plafonds::{ATTENTE_RPM_MAX, ATTENTE_TPM_MAX};
use super::super::*;
use super::{routeur, sluicer_avec_rpm, sluicer_de_test};

/// Un refus ne parle que du modèle refusé. Rangé globalement, il bridait tous
/// les autres jusqu'à sa péremption.
#[test]
fn un_refus_de_jetons_ne_bride_que_son_modele() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_routeurs(vec![
        routeur(1, Some(50), Some(128_000)),
        routeur(2, Some(50), Some(246_000)),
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

/// Le plafond de `ALBERT_RPM` sert de repli : un refus l'emporte tant qu'il est
/// frais ; à sa péremption on y retombe au lieu de repartir en rafale de 429.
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

/// Les en-têtes d'Albert 0.9.1 l'emportent sur la configuration, pour le
/// modèle qui a répondu seulement.
#[test]
fn les_en_tetes_posent_les_plafonds_du_modele() {
    let sluicer = sluicer_avec_rpm(true, 0, HashMap::from([("m".to_string(), 20)]));
    let mut en_tetes = reqwest::header::HeaderMap::new();
    for (nom, valeur) in [
        ("x-ratelimit-limit-requests", "50"),
        ("x-ratelimit-reset-requests", "1m0s"),
        ("x-ratelimit-limit-tokens", "246000"),
        ("x-ratelimit-reset-tokens", "41s"),
    ] {
        en_tetes.insert(nom, valeur.parse().expect("valeur d'en-tête"));
    }

    sluicer.apprendre_des_entetes("m", &en_tetes);

    assert_eq!(sluicer.plafonds.rpm_connu("m"), Some(50));
    assert_eq!(sluicer.plafonds.tpm_de("m"), Some(246_000));
    assert_eq!(
        sluicer.plafonds.rpm_poses()[0].1.source,
        plafonds::SOURCE_ENTETES
    );
    assert_eq!(sluicer.plafonds.tpm_de("autre"), None);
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
/// il ne bouge qu'avec le compte et un refus journalier est rare.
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

    // Un refus qui cite la valeur déjà connue n'a rien appris : pas de ligne
    // de journal pour le répéter.
    assert!(!sluicer.plafonds.retenir_rpd("m", 1000));
    assert!(sluicer.plafonds.retenir_rpd("m", 800));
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

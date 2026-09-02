//! Tests du portillon : plafonds, fenêtre glissante, attentes, prédiction.

use super::fenetre::FenetreModele;
use super::plafonds::{
    aligner, plafond_applicable, plafond_unique, quotas_par_routeur, rpd_cite, rpm_cite, tpd_cite,
    tpm_declares, SOURCE_COMPTE, SOURCE_PRUDENT,
};
use super::plafonds::{ATTENTE_RPM_MAX, ATTENTE_TPM_MAX};
use super::prediction::Prediction;
use super::spreader::{CAUSE_FENETRE, CAUSE_LISSAGE};
use super::*;
use crate::models::openai::{Message, MessageContent};
use std::time::{Duration, Instant};

/// Conversation témoin, quand le test ne s'intéresse pas à la prédiction.
const CLE: u64 = 7;

/// Sluicer autonome, sans backend ni compte joignable : les tests posent les
/// plafonds à la main.
fn sluicer_de_test() -> Sluicer {
    sluicer_avec_spreader(true)
}

/// Idem, en choisissant l'état de l'interrupteur du spreader.
fn sluicer_avec_spreader(spreader: bool) -> Sluicer {
    sluicer_avec_lissage(spreader, 0)
}

fn sluicer_avec_lissage(spreader: bool, lissage: u8) -> Sluicer {
    sluicer_avec_rpm(spreader, lissage, HashMap::new())
}

fn sluicer_avec_rpm(spreader: bool, lissage: u8, rpm_config: HashMap<String, u32>) -> Sluicer {
    Sluicer::depuis(
        Client::new(),
        "http://127.0.0.1:1/v1".to_string(),
        "cle_de_test".to_string(),
        false,
        spreader,
        lissage,
        rpm_config,
    )
}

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

/// Le cas relevé en charge : la fenêtre est sous le plafond, mais la requête
/// qui part le dépasserait. Sans déduire sa propre place, elle partait vers un
/// 429 qui arrivait en 100 ms.
#[tokio::test(start_paused = true)]
async fn la_requete_deduit_sa_propre_place_du_plafond() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(246_000);
    sluicer.fenetres.compte("m", 191_000);

    // 220 000 octets, soit 55 000 jetons estimés : 191 000 + 55 000 passe le
    // plafond, la requête doit attendre.
    let depart = tokio::time::Instant::now();
    let _place = sluicer.attendre_sa_place("m", 220_000, CLE).await;
    assert!(depart.elapsed() > Duration::from_secs(1));
}

/// Une requête pèse exactement 1 : contrairement aux jetons, sa place est
/// couverte par le `total < limite` du calcul d'attente, rien à déduire.
#[tokio::test(start_paused = true)]
async fn la_fenetre_rpm_pleine_retient_la_requete() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_rpm("m", 2);
    for _ in 0..2 {
        sluicer.fenetres.compte("m", 1);
    }

    let depart = tokio::time::Instant::now();
    let _place = sluicer.attendre_sa_place("m", 0, CLE).await;
    assert!(depart.elapsed() > Duration::from_secs(1));
}

/// Une place libre ne retient rien : sans ça le portillon ajouterait une
/// attente à chaque requête.
#[tokio::test(start_paused = true)]
async fn une_fenetre_rpm_libre_laisse_passer() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_rpm("m", 2);
    sluicer.fenetres.compte("m", 1);

    let depart = tokio::time::Instant::now();
    let _place = sluicer.attendre_sa_place("m", 0, CLE).await;
    assert_eq!(depart.elapsed(), Duration::ZERO);
}

/// Un 429 a coûté son volume à Albert, qui compte à l'admission. Sans cette
/// entrée, la requête suivante repartait en croyant la fenêtre libre.
#[tokio::test(start_paused = true)]
async fn un_refus_remplit_la_fenetre_et_retient_la_suite() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(300_000);

    // 800 000 octets refusés, soit 200 000 jetons prédits au ratio par défaut.
    // Sa place seule laisse de la marge sous 300 000 ; le refus la comble.
    let refusee = sluicer.fenetres.reserver("m", 200_000, 800_000, CLE);
    sluicer.noter_refus(&refusee);

    let depart = tokio::time::Instant::now();
    let _place = sluicer.attendre_sa_place("m", 0, CLE).await;
    assert!(depart.elapsed() > Duration::from_secs(1));
}

/// La reprise interroge les deux fenêtres et doit obtenir la plus longue :
/// repartir sur la plus courte ramène l'autre refus.
#[test]
fn l_attente_retient_la_plus_longue_des_deux_fenetres() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(1_000);
    sluicer.plafonds.retenir_rpm("m", 2);

    // La fenêtre des requêtes rouvre dans 20 s, celle des jetons dans 55 s.
    sluicer
        .fenetres
        .compte_a("m", 10, Instant::now() - Duration::from_secs(40));
    sluicer
        .fenetres
        .compte_a("m", 2_000, Instant::now() - Duration::from_secs(5));

    let place = sluicer.fenetres.reserver("m", 0, 0, CLE);
    let attente = sluicer
        .attente_reprise(&place)
        .expect("les deux fenêtres sont pleines");
    assert!(
        attente.as_secs() >= 54,
        "la fenêtre des jetons commande, reçu {} s",
        attente.as_secs()
    );
}

/// La requête que la reprise s'apprête à renvoyer est déjà dans la fenêtre.
/// Compter son volume et le retirer du plafond le comptait deux fois : la
/// reprise attendait le drainage d'un bloc entier de trop.
#[test]
fn l_attente_de_reprise_exclut_la_place_de_la_requete() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(246_000);

    // 160 000 jetons vieux de 30 s, puis le refus de la requête elle-même.
    sluicer
        .fenetres
        .compte_a("m", 160_000, Instant::now() - Duration::from_secs(30));
    sluicer
        .fenetres
        .compte_a("m", 80_000, Instant::now() - Duration::from_secs(10));
    let place = sluicer.fenetres.reserver("m", 80_000, 320_000, CLE);

    // Plafond utile 166 000. Hors sa propre place, la fenêtre pèse 240 000 :
    // la sortie des 160 000 suffit, soit 30 s, plus la marge. En comptant sa
    // place, elle pèserait 320 000 et il faudrait attendre les 80 000 suivants,
    // soit 50 s.
    let attente = sluicer
        .attente_reprise(&place)
        .expect("la fenêtre est encore pleine");
    assert!(
        (32..=33).contains(&attente.as_secs()),
        "attendu 30 s plus la marge, 50 en comptant deux fois sa place ; reçu {} s",
        attente.as_secs()
    );
}

/// Un plafond cité par un refus s'applique, à la baisse comme à la hausse : le
/// compte peut changer de quota sans préavis.
#[test]
fn un_tpm_cite_remplace_le_plafond_dans_les_deux_sens() {
    let sluicer = sluicer_de_test();
    assert_eq!(sluicer.plafonds.tpm_de("m"), None);

    sluicer.apprendre_du_refus(
        "m",
        r#"{"detail":"246000 input tokens per minute exceeded (remaining: 0)."}"#,
    );
    assert_eq!(sluicer.plafonds.tpm_de("m"), Some(246_000));

    sluicer.apprendre_du_refus(
        "m",
        r#"{"detail":"128000 input tokens per minute exceeded (remaining: 0)."}"#,
    );
    assert_eq!(sluicer.plafonds.tpm_de("m"), Some(128_000));
}

/// Un chiffre hors de toute vraisemblance vient d'une phrase mal découpée :
/// le retenir bloquerait le modèle ou désarmerait le contrôle.
#[test]
fn un_plafond_cite_invraisemblable_est_ignore() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(246_000);

    sluicer.apprendre_du_refus("m", r#"{"detail":"12 input tokens per minute exceeded."}"#);
    assert_eq!(sluicer.plafonds.tpm_de("m"), Some(246_000));
}

/// Albert a accepté plus que le plafond connu : c'est le plafond qui est faux.
/// Le garder retiendrait les requêtes suivantes pour rien.
#[test]
fn un_total_accepte_au_dessus_du_plafond_le_releve() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(100_000);

    let place = sluicer.fenetres.reserver("m", 0, 0, CLE);
    sluicer.confirmer(&place, 150_000, 0);

    // Relevé sous le modèle servi : un autre modèle n'a rien à voir avec ce
    // qu'Albert vient d'accepter ici.
    assert_eq!(sluicer.plafonds.tpm_de("m"), Some(150_000));
    assert_eq!(sluicer.tpm_plafond(), Some(100_000));
}

#[test]
fn la_fenetre_pleine_donne_le_temps_a_attendre() {
    let mut fenetre = FenetreModele::default();
    let maintenant = Instant::now();

    // Deux appels de 600 jetons, le premier vieux de 50 s, le second de 10 s.
    fenetre.compte(600, maintenant - Duration::from_secs(50));
    fenetre.compte(600, maintenant - Duration::from_secs(10));

    // Sous la limite : rien à attendre.
    assert_eq!(fenetre.attente_jetons(2000, maintenant, None), None);

    // Au-dessus : la sortie du premier appel de la fenêtre suffit à repasser
    // sous la limite, soit 10 s d'attente.
    let attente = fenetre.attente_jetons(1000, maintenant, None).unwrap();
    assert_eq!(attente.as_secs(), 10);

    // Limite plus basse que le seul appel restant : il faut attendre la sortie
    // des deux, soit 50 s.
    let attente = fenetre.attente_jetons(500, maintenant, None).unwrap();
    assert_eq!(attente.as_secs(), 50);

    // La fenêtre est sous le plafond de 2000, mais une requête de 900 jetons le
    // dépasserait. L'appelant retire sa place du plafond : 2000 - 900. Sans ça,
    // la requête partait vers un 429 certain.
    assert!(fenetre.attente_jetons(1100, maintenant, None).is_some());
}

/// La course que la réservation existe pour fermer : sans elle, deux requêtes
/// concurrentes voient la même place libre et partent ensemble.
#[test]
fn une_requete_en_vol_occupe_la_fenetre() {
    let mut fenetre = FenetreModele::default();
    let maintenant = Instant::now();

    fenetre.compte(600, maintenant);

    // Sous une limite de 1000, il reste de la place pour une requête.
    assert_eq!(fenetre.attente_jetons(1000, maintenant, None), None);

    // La première part et prend sa place. La seconde ne doit plus la voir.
    fenetre.reserver(600, 1, maintenant);
    assert!(
        fenetre.attente_jetons(1000, maintenant, None).is_some(),
        "la requête en vol doit occuper la fenêtre"
    );
}

/// L'autre moitié de la même course : occuper la fenêtre ne suffit pas si le
/// calcul et la réservation se font en deux prises de verrou. Les attendants
/// d'une fenêtre pleine visent tous le même instant de libération, se
/// réveillent ensemble et prennent la même place ; Albert refuse le surnombre.
/// `tenter` les enchaîne sous un seul verrou, la seconde repart donc en attente.
#[test]
fn deux_tentatives_ne_prennent_pas_la_meme_place() {
    let fenetres = Fenetres::default();
    fenetres.compte("m", 1);

    // Plafond de 2 requêtes et une entrée : il reste une place, la première la
    // prend.
    assert!(fenetres.tenter("m", Some(2), None, 0, 0, CLE).is_ok());

    // La fenêtre est pleine depuis la ligne précédente : la seconde attend la
    // sortie de la plus ancienne des deux entrées, arrivée à l'instant.
    let Err((requetes, jetons)) = fenetres.tenter("m", Some(2), None, 0, 0, CLE) else {
        panic!("la seconde tentative devait rendre une attente");
    };
    assert!(jetons.is_none(), "aucun plafond de jetons n'a été posé");
    let attente = requetes.expect("l'attente des requêtes");
    assert!(attente <= FENETRE_QUOTA);
    assert!(attente > FENETRE_QUOTA - Duration::from_secs(1));
}

/// La place ne se rend pas : une requête perdue en route a pu arriver chez
/// Albert, qui compte à l'admission. Elle sort par la purge, pas avant.
#[test]
fn une_reservation_lachee_reste_comptee() {
    let fenetres = Fenetres::default();

    drop(fenetres.reserver("m", 600, 2_400, CLE));

    assert!(
        fenetres.attente_jetons("m", 500, None).is_some(),
        "la place doit tenir la minute même sans confirmation"
    );
}

/// Une réservation jamais confirmée ne bloque pas le modèle plus longtemps que
/// la fenêtre.
#[test]
fn une_reservation_oubliee_s_ecoule_avec_la_fenetre() {
    let mut fenetre = FenetreModele::default();
    let maintenant = Instant::now();

    fenetre.reserver(5000, 1, maintenant - Duration::from_secs(61));

    assert_eq!(fenetre.attente_jetons(1000, maintenant, None), None);
}

/// La confirmation corrige l'estimation sans rendre la place : l'estimation
/// vaut la taille du corps divisée par quatre, Albert compte autrement.
#[test]
fn confirmer_remplace_l_estimation_par_le_compte_reel() {
    let mut fenetre = FenetreModele::default();
    let maintenant = Instant::now();

    fenetre.reserver(600, 1, maintenant);
    assert!(fenetre.attente_jetons(500, maintenant, None).is_some());

    // Albert n'a compté que 100 jetons : la place se rétrécit d'autant.
    fenetre.confirmer(1, 100);
    assert_eq!(fenetre.attente_jetons(500, maintenant, None), None);
    assert!(
        fenetre.attente_jetons(100, maintenant, None).is_some(),
        "l'appel compté pèse toujours sur la fenêtre"
    );
}

/// Message utilisateur de contenu donné, pour les empreintes.
fn message(role: &str, texte: &str) -> Message {
    Message {
        role: role.to_string(),
        content: Some(MessageContent::Text(texte.to_string())),
        tool_calls: None,
        tool_call_id: None,
        name: None,
        reasoning: None,
        reasoning_content: None,
    }
}

/// Le tour N+1 reprend le contexte du tour N, plus la réponse d'Albert, plus ce
/// que l'agent a ajouté. C'est tout l'intérêt de la prédiction sur une division
/// de la taille du corps.
#[test]
fn la_prediction_part_du_compte_du_tour_precedent() {
    let prediction = Prediction::default();

    // Tour N : 320 000 octets comptés 80 000 jetons d'entrée, ratio observé
    // 0,25 et 3 000 jetons de sortie.
    prediction.apprendre(CLE, "m", 320_000, 80_000, 3_000);

    // Tour N+1 : 10 000 octets de plus, soit 2 500 jetons au ratio.
    let predit = prediction.predire(CLE, "m", 330_000);
    assert_eq!(
        predit,
        ((80_000 + 3_000 + 2_500) as f32 * 1.05).ceil() as u32
    );
}

/// Un corps plus petit que le précédent n'est pas la suite de la conversation :
/// la prédiction incrémentale ne veut plus rien dire, le ratio reprend la main.
#[test]
fn un_corps_plus_petit_retombe_sur_le_ratio() {
    let prediction = Prediction::default();
    prediction.apprendre(CLE, "m", 320_000, 80_000, 3_000);

    let predit = prediction.predire(CLE, "m", 40_000);
    assert_eq!(predit, (0.25f32 * 40_000.0 * 1.05).ceil() as u32);
}

/// La moyenne mobile s'approche de la mesure sans jamais la dépasser d'un
/// coup : une requête atypique ne doit pas emporter la référence.
#[test]
fn le_ratio_se_deplace_vers_la_valeur_observee() {
    let prediction = Prediction::default();

    // Ratio observé 0,5, le double du ratio initial.
    prediction.apprendre(CLE, "m", 100_000, 50_000, 0);

    // Sur un corps neuf, le ratio seul commande : 0,25 + 0,3 x (0,5 - 0,25).
    let predit = prediction.predire(999, "m", 100_000) as f32 / 1.05;
    assert!(
        (32_400.0..33_000.0).contains(&predit),
        "ratio attendu vers 0,325 ; reçu {}",
        predit / 100_000.0
    );
}

/// Le ratio se tient par modèle : les tokeniseurs diffèrent et une mesure
/// faite sur l'un ne dit rien de l'autre.
#[test]
fn le_ratio_ne_deborde_pas_sur_un_autre_modele() {
    let prediction = Prediction::default();
    prediction.apprendre(CLE, "m", 100_000, 50_000, 0);

    assert_eq!(
        prediction.predire(999, "autre", 100_000),
        (0.25f32 * 100_000.0 * 1.05).ceil() as u32
    );
}

/// Un `usage` absent rend un compte nul : il ne dit rien du coût et ne doit
/// donc rien apprendre.
#[test]
fn un_compte_nul_n_apprend_rien() {
    let prediction = Prediction::default();
    prediction.apprendre(CLE, "m", 320_000, 0, 0);

    assert_eq!(
        prediction.predire(CLE, "m", 320_000),
        (0.25f32 * 320_000.0 * 1.05).ceil() as u32
    );
}

/// Passé l'heure, la conversation est réputée finie : son dernier tour ne
/// prédit plus rien et la table ne garde pas une entrée par session vue depuis
/// le démarrage.
#[test]
fn une_conversation_oubliee_sort_de_la_table() {
    let prediction = Prediction::default();
    let il_y_a_une_heure = Instant::now() - Duration::from_secs(3_601);
    prediction.apprendre_datee(CLE, "m", 320_000, 80_000, 3_000, il_y_a_une_heure);

    // Une autre conversation déclenche la purge, qui a lieu à l'insertion.
    prediction.apprendre(999, "m", 1_000, 250, 0);

    assert_eq!(
        prediction.predire(CLE, "m", 330_000),
        (0.25f32 * 330_000.0 * 1.05).ceil() as u32,
        "le tour d'il y a plus d'une heure ne doit plus servir"
    );
}

/// Deux clients sur le même modèle et le même premier message sont deux
/// conversations : leurs contextes divergent dès le tour suivant.
#[test]
fn deux_clients_ont_deux_conversations() {
    let messages = [message("user", "Corrige ce fichier.")];

    assert_ne!(
        empreinte_conversation("m", "claude-cli/2.0.1", &messages),
        empreinte_conversation("m", "Charm-Crush/0.88.0", &messages)
    );
}

/// L'empreinte doit être stable d'un tour à l'autre : c'est le début du premier
/// message qui est haché, pas la fin du contexte qui grossit à chaque échange.
#[test]
fn l_empreinte_est_stable_et_ignore_la_suite_de_la_conversation() {
    let premier = [message("user", "Corrige ce fichier.")];
    let suite = [
        message("user", "Corrige ce fichier."),
        message("assistant", "Voilà."),
        message("user", "Et celui-ci ?"),
    ];

    assert_eq!(
        empreinte_conversation("m", "cli", &premier),
        empreinte_conversation("m", "cli", &suite)
    );
    assert_ne!(
        empreinte_conversation("m", "cli", &premier),
        empreinte_conversation("m", "cli", &[message("user", "Autre chose.")])
    );
}

/// Sans message utilisateur, l'empreinte se fait sur le modèle et le client
/// seuls plutôt que d'échouer.
#[test]
fn une_requete_sans_message_utilisateur_a_quand_meme_une_empreinte() {
    let systeme = [message("system", "Tu es un agent.")];

    assert_eq!(
        empreinte_conversation("m", "cli", &systeme),
        empreinte_conversation("m", "cli", &[])
    );
}

/// Conversation de `tours` tours confirmés, dont le dernier a coûté ce qui est
/// donné, et la place de ce dernier tour.
fn conversation(
    sluicer: &Sluicer,
    tours: u32,
    octets: usize,
    entree: u32,
    sortie: u32,
) -> Reservation {
    let mut derniere = None;
    for _ in 0..tours {
        let place = sluicer.fenetres.reserver("m", entree, octets, CLE);
        sluicer.confirmer(&place, entree, sortie);
        derniere = Some(place);
    }
    derniere.expect("au moins un tour")
}

/// Un client qui n'a envoyé qu'une requête n'enchaînera peut-être jamais : le
/// retenir serait une attente pour rien.
#[test]
fn rien_n_est_retenu_sur_une_conversation_d_un_seul_tour() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(100_000);

    let place = conversation(&sluicer, 1, 400_000, 100_000, 5_000);
    assert_eq!(sluicer.retenue(&place), None);
}

/// Deux tours et une fenêtre pleine : la requête suivante attendrait, autant
/// prendre cette attente sur la connexion ouverte.
#[test]
fn une_fenetre_pleine_retient_la_fin_de_la_reponse() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(100_000);

    let place = conversation(&sluicer, 2, 400_000, 100_000, 5_000);
    assert!(sluicer.retenue(&place).is_some());
}

/// De la place pour le tour suivant : rien à retenir, le portillon ne doit
/// jamais ajouter d'attente gratuite.
#[test]
fn une_fenetre_libre_ne_retient_rien() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(10_000_000);

    let place = conversation(&sluicer, 2, 400_000, 100_000, 5_000);
    assert_eq!(sluicer.retenue(&place), None);
}

/// L'interrupteur coupe le spreader sans rien changer d'autre.
#[test]
fn le_spreader_coupe_ne_retient_rien() {
    let sluicer = sluicer_avec_spreader(false);
    sluicer.plafonds.poser_tpm(100_000);

    let place = conversation(&sluicer, 2, 400_000, 100_000, 5_000);
    assert_eq!(sluicer.retenue(&place), None);
}

/// Le lissage ne s'arme qu'au-dessus du seuil : en dessous, la conduite reste
/// celle du spreader seul.
#[test]
fn sous_le_seuil_le_lissage_ne_retient_rien() {
    let sluicer = sluicer_avec_lissage(true, 50);
    sluicer.plafonds.poser_tpm(1_000_000);

    // 200 000 jetons dans la fenêtre, soit 20 % du plafond.
    let place = conversation(&sluicer, 2, 400_000, 100_000, 5_000);
    assert_eq!(sluicer.retenue(&place), None);
}

/// Au-dessus du seuil, un tour qui tiendrait encore est retenu quand même : la
/// rafale s'étale au lieu de saturer la fenêtre d'un coup.
#[test]
fn au_dessus_du_seuil_le_lissage_retient_la_part_du_tour_suivant() {
    let sluicer = sluicer_avec_lissage(true, 15);
    sluicer.plafonds.poser_tpm(1_000_000);

    let place = conversation(&sluicer, 2, 400_000, 100_000, 5_000);
    let (retenue, cause) = sluicer.retenue(&place).expect("lissage armé");
    assert_eq!(cause, CAUSE_LISSAGE);

    // Tour suivant prédit vers 115 000 jetons, pour 800 000 de budget restant
    // et une minute entière devant : environ 9 secondes.
    assert!(
        retenue > Duration::from_secs(7) && retenue < Duration::from_secs(11),
        "retenue de {:?}",
        retenue
    );
}

/// Le cas mesuré le 2026-08-29 : la rafale a rempli la fenêtre, le rythme se
/// calcule sur ce qu'il en reste et non sur le plafond entier.
#[test]
fn la_part_de_lissage_se_calcule_sur_le_budget_restant() {
    let sluicer = sluicer_avec_lissage(true, 25);
    sluicer.plafonds.poser_tpm(246_000);
    for (jetons, age) in [(50_000, 8), (50_000, 5), (50_000, 2)] {
        sluicer
            .fenetres
            .compte_a("m", jetons, Instant::now() - Duration::from_secs(age));
    }

    // Budget 96 000, la plus ancienne entrée sort dans 52 s :
    // 52 x 30 000 / 96 000 vaut environ 16 s.
    let part = sluicer.lissage("m", 30_000).expect("lissage armé");
    assert!(
        part > Duration::from_secs(15) && part < Duration::from_secs(17),
        "part de {:?}",
        part
    );
}

/// Moins la fenêtre est chargée, plus le budget est large et plus le rythme
/// est rapide.
#[test]
fn une_fenetre_moins_chargee_donne_une_part_plus_courte() {
    let sluicer = sluicer_avec_lissage(true, 25);
    sluicer.plafonds.poser_tpm(246_000);
    sluicer
        .fenetres
        .compte_a("m", 70_000, Instant::now() - Duration::from_secs(8));

    let legere = sluicer.lissage("m", 30_000).expect("lissage armé");

    let charge = sluicer_avec_lissage(true, 25);
    charge.plafonds.poser_tpm(246_000);
    charge
        .fenetres
        .compte_a("m", 150_000, Instant::now() - Duration::from_secs(8));
    let lourde = charge.lissage("m", 30_000).expect("lissage armé");

    assert!(legere < lourde, "{:?} contre {:?}", legere, lourde);
}

/// Le tour suivant ne tient plus dans le budget : le lissage n'a rien de mieux
/// à proposer que la fenêtre, qui prendra la main.
#[test]
fn un_budget_plus_petit_que_le_tour_suivant_coupe_le_lissage() {
    let sluicer = sluicer_avec_lissage(true, 25);
    sluicer.plafonds.poser_tpm(246_000);
    sluicer
        .fenetres
        .compte_a("m", 230_000, Instant::now() - Duration::from_secs(8));

    assert_eq!(sluicer.lissage("m", 30_000), None);
}

/// Le lissage n'attend jamais au-delà de la place qui se libère : retenir plus
/// longtemps ne servirait à rien.
#[test]
fn le_lissage_ne_depasse_pas_la_sortie_de_la_plus_ancienne_entree() {
    let sluicer = sluicer_avec_lissage(true, 20);
    sluicer.plafonds.poser_tpm(100_000);

    // La plus ancienne entrée sort dans deux secondes.
    sluicer
        .fenetres
        .compte_a("m", 60_000, Instant::now() - Duration::from_secs(58));
    let place = conversation(&sluicer, 2, 20_000, 5_000, 500);

    let (retenue, cause) = sluicer.retenue(&place).expect("lissage armé");
    assert_eq!(cause, CAUSE_LISSAGE);
    assert!(
        retenue <= Duration::from_secs(2),
        "retenue de {:?}",
        retenue
    );
}

/// Le seuil à zéro rend exactement la conduite d'avant le lissage.
#[test]
fn le_lissage_a_zero_ne_change_rien() {
    let sluicer = sluicer_avec_lissage(true, 0);
    sluicer.plafonds.poser_tpm(100_000);

    let place = conversation(&sluicer, 2, 400_000, 100_000, 5_000);
    let (_, cause) = sluicer.retenue(&place).expect("fenêtre pleine");
    assert_eq!(cause, CAUSE_FENETRE);

    let libre = sluicer_avec_lissage(true, 0);
    libre.plafonds.poser_tpm(10_000_000);
    let place = conversation(&libre, 2, 400_000, 100_000, 5_000);
    assert_eq!(libre.retenue(&place), None);
}

/// Sans plafond connu, aucune fenêtre ne peut être pleine.
#[test]
fn sans_plafond_connu_rien_n_est_retenu() {
    let sluicer = sluicer_de_test();

    let place = conversation(&sluicer, 2, 400_000, 100_000, 5_000);
    assert_eq!(sluicer.retenue(&place), None);
}

/// Notre fenêtre date au départ, celle d'Albert compte à l'arrivée : relâcher
/// au plus juste ramenait un 429 une seconde trop tôt. La marge s'ajoute à
/// l'attente, sans jamais en inventer une là où il y a de la place.
#[test]
fn la_marge_s_ajoute_a_l_attente_mais_n_en_cree_pas() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(1_000);

    // 2 000 jetons vieux de 10 s : la fenêtre rouvre dans 50 s, plus 3 s.
    sluicer
        .fenetres
        .compte_a("m", 2_000, Instant::now() - Duration::from_secs(10));
    let place = sluicer.fenetres.reserver("m", 0, 0, CLE);
    let attente = sluicer
        .attente_reprise(&place)
        .expect("la fenêtre est pleine");
    assert!(
        (52..=53).contains(&attente.as_secs()),
        "attendu 50 s plus la marge ; reçu {} s",
        attente.as_secs()
    );

    // Une fenêtre libre ne doit rien rendre : la marge ne s'ajoute qu'à une
    // attente réelle.
    let large = sluicer_de_test();
    large.plafonds.poser_tpm(10_000_000);
    large.fenetres.compte("m", 2_000);
    let place = large.fenetres.reserver("m", 0, 0, CLE);
    assert_eq!(large.attente_reprise(&place), None);
}

/// La page d'état ne calcule rien : tout ce qu'elle montre du portillon vient
/// de cet instantané, plafonds datés compris.
#[test]
fn l_instantane_porte_les_plafonds_avec_leur_source() {
    let sluicer = sluicer_de_test();
    sluicer.apprendre_du_refus(
        "m",
        r#"{"detail":"246000 input tokens per minute exceeded (remaining: 0)."}"#,
    );
    sluicer.apprendre_du_refus(
        "m",
        r#"{"detail":"50 requests per minute exceeded (remaining: 0)."}"#,
    );

    let vue = sluicer.instantane();
    // Le plafond de jetons est maintenant rangé sous son modèle, comme le RPM.
    let tpm = vue
        .plafonds
        .tpm_modeles
        .first()
        .expect("plafond appris du refus");
    assert_eq!(tpm.valeur, 246_000);
    assert_eq!(tpm.source, "cité par un refus");
    assert_eq!(vue.plafonds.rpm.len(), 1);
    assert_eq!(vue.plafonds.rpm[0].modele, "m");
    assert_eq!(vue.plafonds.rpm[0].valeur, 50);
    assert!(vue.en_cours.is_empty(), "rien ne devrait attendre");
}

/// Une fenêtre vivante paraît avec sa part du plafond ; sans plafond connu, la
/// part reste nulle plutôt que fausse.
#[test]
fn l_instantane_montre_les_fenetres_et_leur_occupation() {
    let sluicer = sluicer_de_test();
    sluicer.fenetres.compte("m", 60_000);

    assert_eq!(sluicer.instantane().fenetres[0].occupation_pct, None);

    sluicer.plafonds.poser_tpm(240_000);
    let vue = sluicer.instantane();
    assert_eq!(vue.fenetres.len(), 1);
    assert_eq!(vue.fenetres[0].modele, "m");
    assert_eq!(vue.fenetres[0].jetons_minute, 60_000);
    assert_eq!(vue.fenetres[0].requetes_minute, 1);
    assert_eq!(vue.fenetres[0].occupation_pct, Some(25));
}

/// Pendant qu'une requête attend au portillon, la page doit pouvoir le dire.
/// C'est le seul endroit où une attente se voit : elle n'est ni un refus ni
/// une erreur.
#[tokio::test(start_paused = true)]
async fn une_attente_en_cours_paraît_dans_l_instantane() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(246_000);
    sluicer.fenetres.compte("m", 191_000);

    let observateur = sluicer.clone();
    let guet = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        observateur.instantane()
    });

    let _place = sluicer.attendre_sa_place("m", 220_000, CLE).await;
    let vue = guet.await.expect("le guet a fini");

    assert_eq!(vue.en_cours.len(), 1);
    assert_eq!(vue.en_cours[0].nature, "portillon");
    assert_eq!(vue.en_cours[0].modele, "m");
    assert!(vue.en_cours[0].reste_secs > 0);

    // L'attente achevée quitte le registre et rejoint les compteurs. Le temps
    // cumulé, lui, se mesure sur l'horloge réelle, que `start_paused` ne
    // déplace pas : il reste nul ici.
    let apres = sluicer.instantane();
    assert!(apres.en_cours.is_empty());
    assert_eq!(apres.compteurs.portillon, 1);
}

/// Le décompte affiché est la seule valeur visible d'une attente : il doit
/// suivre la retenue, que le spreader recalcule à chaque tick.
#[test]
fn le_decompte_d_une_attente_suit_les_reevaluations() {
    let sluicer = sluicer_de_test();
    let garde = sluicer.retenir_spreader("m", Duration::from_secs(40));
    assert_eq!(sluicer.instantane().en_cours[0].reste_secs, 39);

    // La fenêtre s'est vidée plus vite que prévu.
    garde.ajuster(Duration::from_secs(5));
    assert_eq!(sluicer.instantane().en_cours[0].reste_secs, 4);

    // Passée l'échéance, le décompte tombe à zéro sans repartir en arrière.
    garde.ajuster(Duration::ZERO);
    assert_eq!(sluicer.instantane().en_cours[0].reste_secs, 0);
}

/// Le compteur des retenues du spreader tourne aussi et l'écart de prédiction
/// se lit après la première confirmation.
#[test]
fn les_compteurs_et_l_ecart_de_prediction_se_relisent() {
    let sluicer = sluicer_de_test();
    drop(sluicer.retenir_spreader("m", Duration::from_secs(10)));

    let place = sluicer.fenetres.reserver("m", 105, 400, CLE);
    sluicer.confirmer(&place, 100, 5);

    let vue = sluicer.instantane();
    assert_eq!(vue.compteurs.spreader, 1);
    assert_eq!(vue.prediction.tours_connus, 1);
    // 105 prédits pour 100 comptés, soit 5 % de trop.
    let ecart = vue.prediction.derniere_ecart_pct.expect("écart connu");
    assert!((ecart - 5.0).abs() < 0.01, "reçu {}", ecart);
}

/// Deux retenues simultanées comptent deux fois dans `total_ms` et une seule
/// dans `occupe_ms` : c'est ce dernier qui se compare à la durée de vie du
/// proxy, l'autre dépasserait 100 %.
#[test]
fn les_attentes_simultanees_ne_comptent_qu_une_fois_dans_le_temps_occupe() {
    let sluicer = sluicer_de_test();

    let a = sluicer.retenir_spreader("m", Duration::from_secs(1));
    let b = sluicer.retenir_spreader("m", Duration::from_secs(1));
    std::thread::sleep(Duration::from_millis(30));
    drop(a);
    drop(b);

    let vue = sluicer.instantane();
    assert_eq!(vue.compteurs.spreader, 2);
    // Chaque garde a duré ~30 ms, cumulées à ~60 ms, mais elles se recouvrent.
    assert!(
        vue.compteurs.occupe_ms < vue.compteurs.total_ms,
        "occupé {} ms, cumul {} ms",
        vue.compteurs.occupe_ms,
        vue.compteurs.total_ms
    );
    assert!(vue.compteurs.occupe_ms >= 25);
}

/// L'annonce au client est une option d'essai : coupée par défaut et muette
/// sur les retenues courtes, qui passent inaperçues.
#[test]
fn l_annonce_ne_part_qu_active_et_sur_une_retenue_longue() {
    assert_eq!(annonce_visible(false, Duration::from_secs(40)), None);
    assert_eq!(annonce_visible(true, Duration::from_secs(5)), None);
    assert_eq!(annonce_visible(true, Duration::from_secs(15)), None);

    let ligne = annonce_visible(true, Duration::from_secs(20)).expect("annonce attendue");
    assert!(
        ligne.starts_with('\n'),
        "la ligne s'isole du texte précédent"
    );
    assert!(ligne.contains("quota Albert atteint"));
    // Sans chiffre : le décompte bouge, le texte déjà émis ne se corrige pas.
    assert!(!ligne.contains("20"));
}

/// Hors flux, la connexion reste muette : la retenue est bornée par ce qui
/// reste du budget de silence, que l'appel a déjà entamé.
#[test]
fn la_retenue_hors_flux_tient_dans_le_budget_de_silence() {
    let minute = Duration::from_secs(60);

    // Appel court : la retenue passe entière.
    assert_eq!(
        retenue_bornee(minute, Duration::from_secs(10)),
        Some(minute)
    );

    // Appel long : il ne reste que 20 s des 280.
    assert_eq!(
        retenue_bornee(minute, Duration::from_secs(260)),
        Some(Duration::from_secs(20))
    );

    // Budget déjà consommé : on ne retient plus rien.
    assert_eq!(retenue_bornee(minute, Duration::from_secs(300)), None);
}

/// La page doit séparer panne et quota : "reprise" laisserait croire à une
/// saturation passagère alors qu'Albert est tombé.
#[test]
fn une_attente_de_panne_se_distingue_d_une_reprise() {
    let sluicer = sluicer_de_test();

    let _garde = sluicer.retenir_panne("m", Duration::from_secs(60));
    let vue = sluicer.instantane();

    assert_eq!(vue.en_cours.len(), 1);
    assert_eq!(vue.en_cours[0].nature, "panne");
    assert_eq!(vue.en_cours[0].modele, "m");
}

/// Les pannes se comptent à part, pour dire combien de fois le proxy a repiqué.
#[test]
fn les_attentes_de_panne_ont_leur_compteur() {
    let sluicer = sluicer_de_test();

    // Le garde tombe à la fin du bloc : l'attente rejoint les compteurs.
    {
        let _garde = sluicer.retenir_panne("m", Duration::from_secs(60));
    }

    let vue = sluicer.instantane();
    assert!(vue.en_cours.is_empty());
    assert_eq!(vue.compteurs.panne, 1);
    assert_eq!(vue.compteurs.reprise, 0);
}

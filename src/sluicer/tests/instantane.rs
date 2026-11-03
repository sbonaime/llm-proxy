//! Ce que le portillon donne à voir à la page d'état, avec ses compteurs.

use super::super::*;
use super::{routeur, sluicer_de_test, CLE};
use std::time::{Duration, Instant};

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
    assert_eq!(vue.fenetres[0].charge.modele, "m");
    assert_eq!(vue.fenetres[0].charge.jetons, 60_000);
    assert_eq!(vue.fenetres[0].charge.requetes, 1);
    assert_eq!(vue.fenetres[0].occupation_pct, Some(25));
}

/// Sans envoi l'allure baisse : 200 000 jetons en pèsent 143 000 après 20 s.
/// Un départ s'y ajoute en entier.
#[test]
fn l_allure_redescend_tant_que_rien_ne_part() {
    let sluicer = sluicer_de_test();
    let maintenant = Instant::now();

    sluicer
        .fenetres
        .compte_a("m", 200_000, maintenant - Duration::from_secs(20));

    let vue = sluicer.instantane();
    assert_eq!(
        vue.fenetres[0].charge.jetons, 200_000,
        "la minute garde tout"
    );
    let allure = vue.allures[0].allure_minute;
    assert!(
        (143_000..=143_600).contains(&allure),
        "200 000 x exp(-20/60) = 143 306, pas {}",
        allure
    );

    sluicer.fenetres.compte("m", 40_000);
    let allure = sluicer.instantane().allures[0].allure_minute;
    assert!(
        (183_000..=183_600).contains(&allure),
        "le départ s'ajoute en entier, pas {}",
        allure
    );
}

/// L'allure survit à la fenêtre : 70 s après le dernier départ la fenêtre est
/// vide, la barre descend encore. Elle sort de la liste une fois illisible.
#[test]
fn l_allure_survit_a_la_fenetre_vide() {
    let sluicer = sluicer_de_test();
    let maintenant = Instant::now();
    sluicer
        .fenetres
        .compte_a("m", 90_000, maintenant - Duration::from_secs(70));
    sluicer
        .fenetres
        .compte_a("vieux", 90_000, maintenant - Duration::from_secs(600));

    let vue = sluicer.instantane();
    assert!(vue.fenetres.is_empty());
    assert_eq!(vue.allures.len(), 1, "le vieux modèle est sorti");
    assert_eq!(vue.allures[0].modele, "m");
    assert!(
        (27_500..=28_500).contains(&vue.allures[0].allure_minute),
        "90 000 x exp(-70/60) = 28 025, pas {}",
        vue.allures[0].allure_minute
    );
}

/// La confirmation remplace l'estimation par le compte d'Albert, sans compter
/// une requête de plus.
#[test]
fn l_allure_suit_le_compte_confirme() {
    let sluicer = sluicer_de_test();
    let place = sluicer.fenetres.reserver("m", 50_000, 0, 0);
    sluicer.fenetres.confirmer("m", place.id(), 30_000);

    let vue = sluicer.instantane();
    let allure = vue.allures[0].allure_minute;
    assert!(
        (29_900..=30_000).contains(&allure),
        "30 000 confirmés, pas {}",
        allure
    );
    assert_eq!(vue.allures[0].allure_requetes, 1);
}

/// L'allure en requêtes compte un par départ et s'efface comme l'autre : un
/// départ vieux de 20 s pèse 0,72, deux récents s'y ajoutent.
#[test]
fn l_allure_compte_aussi_les_requetes() {
    let sluicer = sluicer_de_test();
    sluicer
        .fenetres
        .compte_a("m", 10, Instant::now() - Duration::from_secs(20));
    sluicer.fenetres.compte("m", 10);
    sluicer.fenetres.compte("m", 10);

    assert_eq!(sluicer.instantane().allures[0].allure_requetes, 3);
}

/// Les six clés que la page lit sur une fenêtre, dans le JSON de `/status`.
/// Figées ici : la structure est aplatie côté Rust et rien ne doit bouger sur
/// le fil.
#[test]
fn une_fenetre_garde_ses_six_cles_dans_le_json() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(240_000);
    sluicer.fenetres.compte("m", 60_000);

    let vue = sluicer.instantane();
    let json = serde_json::to_value(&vue.fenetres[0]).expect("la vue se sérialise");
    let objet = json.as_object().expect("un objet");

    let mut cles: Vec<&str> = objet.keys().map(String::as_str).collect();
    cles.sort_unstable();
    assert_eq!(
        cles,
        [
            "jetons_liberes",
            "jetons_minute",
            "liberation_secs",
            "modele",
            "occupation_pct",
            "requetes_minute"
        ]
    );
    assert_eq!(objet["modele"], "m");
    assert_eq!(objet["jetons_minute"], 60_000);
    assert_eq!(objet["requetes_minute"], 1);
    assert_eq!(objet["occupation_pct"], 25);
    assert_eq!(objet["jetons_liberes"], 60_000);
}

/// L'occupation se rapporte au plafond du modèle, pas au global : depuis la
/// déduction par rang, le repli prudent est plus bas que le vrai plafond et
/// affichait une fenêtre deux fois plus pleine qu'elle ne l'est.
#[test]
fn l_occupation_suit_le_plafond_du_modele() {
    let sluicer = sluicer_de_test();
    sluicer
        .plafonds
        .retenir_tpm(128_000, "plus bas plafond du compte");
    sluicer.plafonds.retenir_routeurs(vec![
        routeur(1, Some(50), Some(246_000)),
        routeur(2, Some(50), Some(128_000)),
    ]);
    sluicer.declarer_modeles(vec![
        ("deepseek-v4-flash".to_string(), Vec::new()),
        ("openweight-medium".to_string(), Vec::new()),
    ]);
    sluicer.fenetres.compte("deepseek-v4-flash", 62_797);

    let vue = sluicer.instantane();
    assert_eq!(vue.fenetres[0].charge.modele, "deepseek-v4-flash");
    assert_eq!(
        vue.fenetres[0].occupation_pct,
        Some(25),
        "62 797 sur 246 000 et non sur le repli à 128 000"
    );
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

    let _place = sluicer.attendre_sa_place("m", "test", 220_000, CLE).await;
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

/// `/proxy/attente` ne rend que le modèle demandé, sous ses deux noms.
#[test]
fn l_attente_d_un_modele_ne_compte_que_lui() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_rpm("m", 2);
    for _ in 0..2 {
        sluicer.fenetres.compte("m", 1);
    }
    let _alias =
        sluicer.retenir_spreader("alias", spreader::CAUSE_LISSAGE, Duration::from_secs(40));
    let _autre =
        sluicer.retenir_spreader("autre", spreader::CAUSE_LISSAGE, Duration::from_secs(90));

    let vue = sluicer.attente_modele("m", "alias");
    assert_eq!(vue.en_cours, 1);
    assert_eq!(vue.reste_max_secs, 39);
    assert!(vue.prevision_secs > 0, "fenêtre RPM pleine");

    let libre = sluicer.attente_modele("libre", "libre");
    assert_eq!((libre.en_cours, libre.prevision_secs), (0, 0));
}

/// Le décompte affiché est la seule valeur visible d'une attente : il doit
/// suivre la retenue, que le spreader recalcule à chaque tick.
#[test]
fn le_decompte_d_une_attente_suit_les_reevaluations() {
    let sluicer = sluicer_de_test();
    let garde = sluicer.retenir_spreader("m", spreader::CAUSE_LISSAGE, Duration::from_secs(40));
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
    drop(sluicer.retenir_spreader("m", spreader::CAUSE_LISSAGE, Duration::from_secs(10)));

    let place = sluicer.fenetres.reserver("m", 105, 400, CLE);
    sluicer.confirmer(&place, 100, 5, 0);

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

    let a = sluicer.retenir_spreader("m", spreader::CAUSE_LISSAGE, Duration::from_secs(1));
    let b = sluicer.retenir_spreader("m", spreader::CAUSE_LISSAGE, Duration::from_secs(1));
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

/// Un 429 derrière une retenue est la seule mesure qui puisse démentir la
/// régulation : il ne se compte que si le portillon a réellement fait attendre.
#[tokio::test(start_paused = true)]
async fn un_refus_ne_compte_qu_apres_une_retenue() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_rpm("m", 2);

    // Fenêtre libre : la requête part sans attendre, son refus ne dément rien.
    let passee = sluicer.attendre_sa_place("m", "test", 0, CLE).await;
    sluicer.noter_refus(&passee, "");
    assert_eq!(sluicer.instantane().compteurs.refus_apres_retenue, 0);

    // Fenêtre pleine : celle-ci attend et son refus compte.
    sluicer.fenetres.compte("m", 1);
    sluicer.fenetres.compte("m", 1);
    let retenue = sluicer.attendre_sa_place("m", "test", 0, CLE).await;
    sluicer.noter_refus(&retenue, "");
    assert_eq!(sluicer.instantane().compteurs.refus_apres_retenue, 1);
}

/// Les deux cumuls sont séparés, l'attente avant l'envoi et celle d'après un
/// 429 : la carte gain compare les moyennes, il lui faut deux dénominateurs.
#[test]
fn les_durees_se_rangent_par_nature() {
    let sluicer = sluicer_de_test();

    drop(sluicer.retenir_spreader("m", spreader::CAUSE_LISSAGE, Duration::from_secs(1)));
    drop(sluicer.retenir_reprise("m", Duration::from_secs(1)));
    drop(sluicer.retenir_panne("m", Duration::from_secs(1)));

    let vue = sluicer.instantane();
    assert_eq!(vue.compteurs.spreader, 1);
    assert_eq!(vue.compteurs.reprise, 1);
    // La panne n'entre dans aucun des deux : elle ne régule rien et ne se
    // compare à rien. Les deux cumuls ne couvrent donc pas tout `total_ms`.
    assert_eq!(
        vue.compteurs.total_ms,
        vue.compteurs.ms_retenue + vue.compteurs.ms_reprise
    );
    assert!(
        vue.compteurs.reprise_palier_secs > 0,
        "une référence est servie"
    );
}

/// La page annonce quand la fenêtre se desserre : l'instantané porte les
/// secondes qui restent à la plus ancienne entrée et les jetons qu'elle rendra.
#[test]
fn l_instantane_porte_le_compte_a_rebours_de_la_fenetre() {
    let sluicer = sluicer_de_test();
    let maintenant = Instant::now();

    sluicer
        .fenetres
        .compte_a("m", 300, maintenant - Duration::from_secs(48));
    sluicer.fenetres.compte_a("m", 700, maintenant);

    let vue = sluicer.instantane();
    assert_eq!(vue.fenetres.len(), 1, "une seule fenêtre vivante");
    let fenetre = &vue.fenetres[0];
    assert_eq!(
        fenetre.charge.jetons_liberes, 300,
        "c'est la première qui sort"
    );
    let reste = fenetre.charge.liberation_secs;
    assert!(
        (11..=12).contains(&reste),
        "il devrait rester une douzaine de secondes, pas {}",
        reste
    );
}

/// Un modèle sans requête dans la minute ne figure pas dans l'instantané : sa
/// ligne dirait une charge nulle là où il n'y a rien à dire.
#[test]
fn une_fenetre_vide_ne_figure_pas_dans_l_instantane() {
    let sluicer = sluicer_de_test();
    assert!(sluicer.instantane().fenetres.is_empty());
}

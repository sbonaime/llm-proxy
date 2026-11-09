//! Ce que le portillon retient avant l'envoi et ce que la reprise attend.

use super::super::{fenetre, Sluicer};
use super::{sluicer_de_test, CLE};
use std::time::{Duration, Instant};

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

/// La place garde le temps d'attente, que le journal retire de la durée.
#[tokio::test(start_paused = true)]
async fn la_place_garde_le_temps_d_attente() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.retenir_rpm("m", 2);
    sluicer.fenetres.compte("m", 1);

    let libre = sluicer.attendre_sa_place("m", 0, CLE).await;
    assert_eq!(libre.attente(), Duration::ZERO);
    assert!(!libre.retenue());

    // Elle se termine, la fenêtre est pleine : la requête suivante attend.
    sluicer.confirmer(&libre, 1, 0, 0);
    let retenue = sluicer.attendre_sa_place("m", 0, CLE).await;
    assert!(retenue.attente() > Duration::from_secs(1));
    assert!(retenue.retenue());
}

/// Avant sa 0.9.1, un 429 coûtait son volume à Albert, qui comptait à
/// l'admission. Sans cette entrée, la requête suivante repartait en croyant la
/// fenêtre libre.
#[tokio::test(start_paused = true)]
async fn un_refus_compte_remplit_la_fenetre_et_retient_la_suite() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(300_000);

    // 1 200 000 octets refusés, soit 300 000 jetons prédits au ratio par
    // défaut. Sa place ne compte pas, le refus compté comble la fenêtre.
    let refusee = sluicer.fenetres.reserver("m", 300_000, 1_200_000, CLE);
    sluicer.noter_refus(&refusee, "");
    sluicer.compter_refus(&refusee);

    let depart = tokio::time::Instant::now();
    let _place = sluicer.attendre_sa_place("m", 0, CLE).await;
    assert!(depart.elapsed() > Duration::from_secs(1));
}

/// Albert 0.9 facture un flux coupé à la coupure. Sans cette entrée, la
/// fenêtre ne compte que la réservation, qui ne retient personne.
#[tokio::test(start_paused = true)]
async fn un_flux_coupe_est_compte_et_retient_la_suite() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(300_000);

    let coupee = sluicer.fenetres.reserver("m", 300_000, 1_200_000, CLE);
    sluicer.compter_flux_coupe(&coupee);
    // La réservation devient le compte : la coupure ne pèse pas deux fois.
    assert_eq!(sluicer.fenetres.charge("m").0, 300_000);

    let depart = tokio::time::Instant::now();
    let _place = sluicer.attendre_sa_place("m", 0, CLE).await;
    assert!(depart.elapsed() > Duration::from_secs(1));
}

/// Albert 0.9.1 ne compte plus un refus : seule la place de la requête reste.
#[tokio::test(start_paused = true)]
async fn un_refus_ne_coute_plus_que_sa_place() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(300_000);

    let refusee = sluicer.fenetres.reserver("m", 200_000, 800_000, CLE);
    sluicer.noter_refus(&refusee, "");

    let depart = tokio::time::Instant::now();
    let _place = sluicer.attendre_sa_place("m", 0, CLE).await;
    assert!(depart.elapsed() < Duration::from_secs(1));
}

/// La fenêtre porte 200 000 jetons comptés, une requête de 55 000 attend
/// derrière. Rend aussi une requête en cours, à terminer par le test.
async fn une_requete_retenue(
    sluicer: &Sluicer,
) -> (
    fenetre::Reservation,
    tokio::task::JoinHandle<fenetre::Reservation>,
) {
    sluicer.plafonds.poser_tpm(246_000);
    sluicer.fenetres.compte("m", 200_000);
    let premiere = sluicer.fenetres.reserver("m", 0, 0, CLE);

    let portillon = sluicer.clone();
    let retenue =
        tokio::spawn(async move { portillon.attendre_sa_place("m", 220_000, CLE + 1).await });
    // Le temps pour elle d'arriver à son sommeil.
    tokio::time::sleep(Duration::from_millis(1)).await;
    (premiere, retenue)
}

/// Un réveil sans place ne fait pas partir la requête : elle se rendort.
#[tokio::test(start_paused = true)]
async fn un_reveil_sans_place_ne_fait_pas_partir_la_requete() {
    let sluicer = sluicer_de_test();
    let (premiere, retenue) = une_requete_retenue(&sluicer).await;

    sluicer.confirmer(&premiere, 200_000, 10, 0);

    let place = tokio::time::timeout(Duration::from_secs(1), retenue).await;
    assert!(place.is_err(), "partie dans une fenêtre pleine");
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

/// Le plancher (octets / 6) au-dessus du TPM refuse ; égal, il laisse passer ;
/// sans TPM connu, il laisse passer aussi.
#[test]
fn le_plancher_refuse_seulement_au_dessus_du_tpm() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(100);

    // 606 / 6 = 101, au-dessus de 100.
    assert_eq!(sluicer.depassement_du_quota("m", 606), Some((101, 100)));

    // 600 / 6 = 100, égal au plafond : on laisse passer.
    assert_eq!(sluicer.depassement_du_quota("m", 600), None);
}

#[test]
fn sans_tpm_connu_le_plancher_laisse_passer() {
    let sluicer = sluicer_de_test();
    assert_eq!(sluicer.depassement_du_quota("m", 10_000_000), None);
}

/// Le cas relevé en charge le 16 septembre 2026 à 19:41Z, client
/// open-code-review : 2,8 Mo, TPM 246 000. Le plancher aurait dû refuser
/// cette requête avant son 429 chez Albert.
#[test]
fn une_requete_de_plusieurs_megaoctets_est_refusee() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(246_000);

    assert_eq!(
        sluicer.depassement_du_quota("m", 2_800_000),
        Some((466_666, 246_000))
    );
}

/// 1,1 Mo (274 000 jetons estimés) est le cas limite connu qui doit encore
/// passer : le plancher est volontairement plus bas que l'estimation.
#[test]
fn le_cas_limite_connu_n_est_pas_refuse() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(246_000);

    assert_eq!(sluicer.depassement_du_quota("m", 1_100_000), None);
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

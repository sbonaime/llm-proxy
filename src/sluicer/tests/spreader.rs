//! Ce que la retenue après réponse étale et sur quel budget elle le calcule.

use super::super::spreader::{CAUSE_FENETRE_RPM, CAUSE_FENETRE_TPM, CAUSE_LISSAGE};
use super::super::*;
use super::{sluicer_avec_lissage, sluicer_avec_rpm, sluicer_avec_spreader, sluicer_de_test, CLE};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Conversation de `tours` tours confirmés, dont le dernier a coûté ce qui est
/// donné et la place de ce dernier tour.
pub(super) fn conversation(
    sluicer: &Sluicer,
    tours: u32,
    octets: usize,
    entree: u32,
    sortie: u32,
) -> Reservation {
    let mut derniere = None;
    for _ in 0..tours {
        let place = sluicer.fenetres.reserver("m", entree, octets, CLE);
        sluicer.confirmer(&place, entree, sortie, 0);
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
    assert_eq!(cause, CAUSE_FENETRE_TPM);

    let libre = sluicer_avec_lissage(true, 0);
    libre.plafonds.poser_tpm(10_000_000);
    let place = conversation(&libre, 2, 400_000, 100_000, 5_000);
    assert_eq!(libre.retenue(&place), None);
}

/// Le journal nomme la fenêtre qui commande la retenue.
#[test]
fn la_cause_nomme_la_fenetre_qui_commande() {
    let rpm = sluicer_avec_rpm(true, 0, HashMap::from([("m".to_string(), 2)]));
    rpm.plafonds.poser_tpm(10_000_000);
    let place = conversation(&rpm, 2, 1_000, 100, 50);
    let (_, cause) = rpm.retenue(&place).expect("fenêtre RPM pleine");
    assert_eq!(cause, CAUSE_FENETRE_RPM);

    let tpm = sluicer_avec_rpm(true, 0, HashMap::from([("m".to_string(), 1_000)]));
    tpm.plafonds.poser_tpm(100_000);
    let place = conversation(&tpm, 2, 400_000, 100_000, 5_000);
    let (_, cause) = tpm.retenue(&place).expect("fenêtre TPM pleine");
    assert_eq!(cause, CAUSE_FENETRE_TPM);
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

/// Une requête déjà retenue au portillon n'attend pas deux fois.
#[test]
fn l_attente_au_portillon_est_retranchee_de_la_retenue() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(100_000);

    let mut place = conversation(&sluicer, 2, 400_000, 100_000, 5_000);
    let (entiere, _) = sluicer.retenue(&place).expect("fenêtre pleine");

    place.marquer_attente(Duration::from_secs(20));
    let (reduite, _) = sluicer.retenue(&place).expect("il reste à attendre");
    let ecart = entiere.saturating_sub(reduite);
    assert!((19..=21).contains(&ecart.as_secs()), "écart de {:?}", ecart);

    // Elle a déjà attendu plus que la retenue : rien à ajouter.
    place.marquer_attente(Duration::from_secs(120));
    assert_eq!(sluicer.retenue(&place), None);
}

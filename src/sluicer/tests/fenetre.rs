//! La minute glissante : ce qu'elle porte, ce qu'elle fait attendre.

use super::super::fenetre::FenetreModele;
use super::super::*;
use super::{sluicer_de_test, CLE};
use std::time::{Duration, Instant};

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
    sluicer.confirmer(&place, 150_000, 0, 0);

    // Relevé sous le modèle servi : un autre modèle n'a rien à voir avec ce
    // qu'Albert vient d'accepter ici.
    assert_eq!(sluicer.plafonds.tpm_de("m"), Some(150_000));
    assert_eq!(sluicer.tpm_plafond(), Some(100_000));
}

const REFUS_TPM: &str = r#"{"detail":"246000 input tokens per minute exceeded (remaining: 0)."}"#;

/// Albert cite 246 000 mais compte moins que nous : on retient la charge admise
/// avant le refus (environ 291 000, mesuré le 2026-09-29).
#[test]
fn un_refus_de_jetons_retient_la_charge_admise() {
    let sluicer = sluicer_de_test();
    let admise = sluicer.fenetres.reserver("m", 0, 0, CLE);
    sluicer.confirmer(&admise, 290_000, 0, 0);
    let refusee = sluicer.fenetres.reserver("m", 10_000, 40_000, CLE);

    sluicer.apprendre_du_refus("m", REFUS_TPM);
    sluicer.noter_refus(&refusee, REFUS_TPM);

    assert_eq!(sluicer.plafonds.tpm_de("m"), Some(290_000));
}

/// Fenêtre vide au refus : on garde le chiffre cité.
#[test]
fn un_refus_sur_fenetre_vide_garde_le_chiffre_cite() {
    let sluicer = sluicer_de_test();
    let refusee = sluicer.fenetres.reserver("m", 10_000, 40_000, CLE);

    sluicer.apprendre_du_refus("m", REFUS_TPM);
    sluicer.noter_refus(&refusee, REFUS_TPM);

    assert_eq!(sluicer.plafonds.tpm_de("m"), Some(246_000));
}

/// Albert 0.9.1 compte entrée + sortie - 0,8 x cache (mesuré le 2 novembre
/// 2026) : 120 000 + 500 - 72 000.
#[test]
fn la_fenetre_retire_la_remise_du_cache() {
    let sluicer = sluicer_de_test();

    let place = sluicer.fenetres.reserver("m", 0, 0, CLE);
    sluicer.confirmer(&place, 120_000, 500, 90_000);

    let (charge, _) = sluicer.fenetres.charge("m");
    assert_eq!(charge, 48_500);
}

/// Le contrôle d'Albert avant l'envoi ne voit ni la sortie ni la remise : une
/// sortie qui porte le total au-dessus du plafond ne prouve rien.
#[test]
fn la_sortie_ne_releve_pas_le_plafond() {
    let sluicer = sluicer_de_test();
    sluicer.plafonds.poser_tpm(100_000);

    let place = sluicer.fenetres.reserver("m", 0, 0, CLE);
    sluicer.confirmer(&place, 95_000, 10_000, 0);

    assert_eq!(sluicer.plafonds.tpm_de("m"), Some(100_000));
}

#[test]
fn la_fenetre_pleine_donne_le_temps_a_attendre() {
    let mut fenetre = FenetreModele::default();
    let maintenant = Instant::now();

    // Deux appels de 600 jetons, le premier vieux de 50 s, le second de 10 s.
    fenetre.compte(600, maintenant - Duration::from_secs(50));
    fenetre.compte(600, maintenant - Duration::from_secs(10));

    // Sous la limite : rien à attendre.
    assert_eq!(fenetre.attente_jetons(2000, maintenant), None);

    // Au-dessus : la sortie du premier appel de la fenêtre suffit à repasser
    // sous la limite, soit 10 s d'attente.
    let attente = fenetre.attente_jetons(1000, maintenant).unwrap();
    assert_eq!(attente.as_secs(), 10);

    // Limite plus basse que le seul appel restant : il faut attendre la sortie
    // des deux, soit 50 s.
    let attente = fenetre.attente_jetons(500, maintenant).unwrap();
    assert_eq!(attente.as_secs(), 50);

    // La fenêtre est sous le plafond de 2000, mais une requête de 900 jetons le
    // dépasserait. L'appelant retire sa place du plafond : 2000 - 900. Sans ça,
    // la requête partait vers un 429 certain.
    assert!(fenetre.attente_jetons(1100, maintenant).is_some());
}

/// Albert ne voit pas les requêtes en cours quand il en accepte une nouvelle :
/// 107 sur 110 acceptées d'un coup sous un plafond de 100 (3 novembre 2026).
#[test]
fn une_requete_en_cours_ne_compte_pas() {
    let mut fenetre = FenetreModele::default();
    let maintenant = Instant::now();

    fenetre.compte(600, maintenant);
    fenetre.reserver(600, 1, maintenant);

    assert_eq!(fenetre.attente_jetons(1000, maintenant), None);
    assert_eq!(fenetre.attente_requetes(2, maintenant), None);
}

/// Albert compte une requête à sa fin, même partie depuis plus d'une minute.
#[test]
fn une_requete_compte_a_sa_fin() {
    let mut fenetre = FenetreModele::default();

    fenetre.reserver(600, 1, Instant::now() - Duration::from_secs(90));
    fenetre.confirmer(1, 600);

    let attente = fenetre.attente_requetes(1, Instant::now()).unwrap();
    assert!(attente > FENETRE_QUOTA - Duration::from_secs(1));
}

/// La confirmation remplace l'estimation par le compte réel : l'estimation
/// vaut la taille du corps divisée par quatre, Albert compte autrement.
#[test]
fn confirmer_remplace_l_estimation_par_le_compte_reel() {
    let mut fenetre = FenetreModele::default();

    fenetre.reserver(600, 1, Instant::now());
    fenetre.confirmer(1, 100);

    let apres = Instant::now();
    assert_eq!(fenetre.attente_jetons(500, apres), None);
    assert!(
        fenetre.attente_jetons(100, apres).is_some(),
        "l'appel compté pèse sur la fenêtre"
    );
}

/// La page annonce quand la fenêtre se desserre : c'est la plus ancienne
/// entrée qui sort la première et rend ses jetons.
#[test]
fn la_plus_ancienne_entree_donne_sa_date_et_ses_jetons() {
    let mut fenetre = FenetreModele::default();
    assert_eq!(fenetre.plus_ancienne_entree(), None);

    let depart = Instant::now();
    fenetre.compte(300, depart);
    fenetre.compte(700, depart + Duration::from_secs(10));

    let (instant, jetons) = fenetre
        .plus_ancienne_entree()
        .expect("deux entrées dans la fenêtre");
    assert_eq!(jetons, 300, "c'est la première entrée qui sort d'abord");
    assert_eq!(instant, depart);
}

/// La fenêtre écrite à l'arrêt se repose telle quelle au démarrage suivant :
/// c'est ce qui évite qu'un proxy relancé en pleine rafale reparte aveugle.
#[test]
fn la_fenetre_exportee_se_repose_avec_sa_charge() {
    let sluicer = sluicer_de_test();
    sluicer.fenetres.compte("m", 40_000);
    sluicer.fenetres.compte("m", 10_000);

    let exportees = sluicer.exporter_fenetres();
    let repris = sluicer_de_test();
    let (jetons, modeles) = repris.reprendre_fenetres(exportees, Duration::ZERO);

    assert_eq!(jetons, 50_000);
    assert_eq!(modeles, 1);
}

/// Une entrée sortie de la minute pendant que le proxy était arrêté est
/// écartée : le temps passé sur le disque s'ajoute à son âge.
#[test]
fn une_entree_perimee_pendant_l_arret_est_ecartee() {
    let sluicer = sluicer_de_test();
    sluicer
        .fenetres
        .compte_a("m", 50_000, Instant::now() - Duration::from_secs(59));

    let exportees = sluicer.exporter_fenetres();
    let repris = sluicer_de_test();
    let (jetons, modeles) = repris.reprendre_fenetres(exportees, Duration::from_secs(2));

    assert_eq!(jetons, 0, "59 s plus 2 s passent la minute");
    assert_eq!(modeles, 0);
}

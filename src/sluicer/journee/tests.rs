//! Tests de [`super`] : le comptage, le dédoublonnage et la remise à zéro.

use super::*;

const MODELE: &str = "deepseek-v4-flash";

/// Le jour est posé d'entrée, comme le fait `relever` avant d'appeler
/// `ranger` : sans ça les tests rangeraient dans un jour qui n'est pas le leur.
fn journee_de_test() -> Journee {
    let journee = Journee::new(
        Client::new(),
        "http://127.0.0.1:1/v1".to_string(),
        "cle_de_test".to_string(),
    );
    if let Ok(mut etat) = journee.etat.lock() {
        etat.jour = jour_utc();
    }
    journee
}

fn enregistrement(created: i64, jetons: u64) -> Enregistrement {
    Enregistrement {
        model: Some(MODELE.to_string()),
        created,
        usage: Some(UsageJetons {
            total_tokens: Some(jetons),
        }),
    }
}

/// Ce que le relevé compte se retrouve tel quel dans la vue.
#[test]
fn un_releve_compte_ses_enregistrements() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, vec![enregistrement(100, 30), enregistrement(101, 12)]);

    let vues = journee.consommations();
    assert_eq!(vues.len(), 1);
    assert_eq!(vues[0].0, MODELE);
    assert_eq!(vues[0].1.total_requetes(), 2);
    assert_eq!(vues[0].1.total_jetons(), 42);
}

/// `start_time` est inclusif (mesuré le 2026-09-01) : le relevé suivant rend à
/// nouveau les enregistrements de la dernière seconde vue. Sans dédoublonnage,
/// ils seraient comptés deux fois.
#[test]
fn le_meme_enregistrement_n_est_compte_qu_une_fois() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, vec![enregistrement(100, 30)]);
    journee.ranger(jour, vec![enregistrement(100, 30)]);

    assert_eq!(journee.consommations()[0].1.total_requetes(), 1);
}

/// Deux appels dans la même seconde ne se confondent pas : leurs empreintes
/// diffèrent par les jetons, et le second doit bien être compté.
#[test]
fn deux_appels_de_la_meme_seconde_comptent_tous_les_deux() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, vec![enregistrement(100, 30)]);
    journee.ranger(jour, vec![enregistrement(100, 30), enregistrement(100, 55)]);

    let conso = journee.consommations()[0].1;
    assert_eq!(conso.total_requetes(), 2);
    assert_eq!(conso.total_jetons(), 85);
}

/// Le compteur local comble l'intervalle, puis s'efface : le relevé fait foi et
/// vient de compter ce que le local suivait.
#[test]
fn le_compteur_local_s_efface_au_releve() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.noter(MODELE, 40);
    let conso = journee.consommations()[0].1;
    assert_eq!(conso.total_requetes(), 1);
    assert_eq!(conso.requetes, 0, "rien de relevé pour l'instant");

    journee.ranger(jour, vec![enregistrement(100, 40)]);
    let conso = journee.consommations()[0].1;
    assert_eq!(conso.total_requetes(), 1, "compté une fois, pas deux");
    assert_eq!(conso.requetes_depuis, 0);
}

/// Un relevé lancé avant minuit qui revient après ne doit pas verser la veille
/// dans le jour neuf.
#[test]
fn un_releve_de_la_veille_est_ecarte() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, vec![enregistrement(100, 30)]);
    journee.ranger(jour - 1, vec![enregistrement(50, 900)]);

    assert_eq!(journee.consommations()[0].1.total_jetons(), 30);
}

/// Un enregistrement sans modèle ou sans jetons ne fait pas échouer le relevé.
#[test]
fn un_enregistrement_incomplet_est_ignore_sans_casser_le_reste() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(
        jour,
        vec![
            Enregistrement {
                model: None,
                created: 100,
                usage: None,
            },
            Enregistrement {
                model: Some(MODELE.to_string()),
                created: 101,
                usage: None,
            },
        ],
    );

    let vues = journee.consommations();
    assert_eq!(vues.len(), 1);
    assert_eq!(vues[0].1.total_requetes(), 1);
    assert_eq!(vues[0].1.total_jetons(), 0);
}

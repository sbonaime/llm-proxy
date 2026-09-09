//! Tests de [`super`] : le comptage, le dédoublonnage et la remise à zéro.

use super::releve::{Enregistrement, UsageJetons};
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

/// Vieillit la dernière requête notée au-delà d'une période de relevé : le
/// témoin ne compare qu'au repos et l'horloge ne se remonte pas.
fn reposer(journee: &Journee) {
    if let Ok(mut etat) = journee.etat.lock() {
        etat.dernier_noter = etat
            .dernier_noter
            .and_then(|vu| vu.checked_sub(RELEVE_JOURNEE + Duration::from_secs(1)));
    }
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

/// Le compteur local emploie le nom court, le relevé rend l'identifiant
/// complet. Sans la table des alias, le même modèle tenait deux lignes et sa
/// consommation était coupée en deux.
#[test]
fn les_deux_nomenclatures_se_rejoignent_sur_le_nom_court() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.noter("openweight-large", 5);
    journee.ranger(
        jour,
        vec![Enregistrement {
            model: Some("openai/gpt-oss-120b".to_string()),
            created: 100,
            usage: Some(UsageJetons {
                total_tokens: Some(30),
            }),
        }],
    );
    // Deux lignes tant que les alias sont inconnus.
    assert_eq!(journee.consommations().len(), 2);

    journee.retenir_alias(vec![(
        "openweight-large".to_string(),
        vec!["openai/gpt-oss-120b".to_string()],
    )]);

    let vues = journee.consommations();
    assert_eq!(vues.len(), 1);
    assert_eq!(vues[0].0, "openweight-large");
    // 30 et non 35 : le relevé fait foi et efface le compteur local, qui
    // suivait la même requête sous l'autre nom.
    assert_eq!(vues[0].1.total_jetons(), 30);

    // Un relevé postérieur tombe directement sur le nom court.
    journee.ranger(
        jour,
        vec![Enregistrement {
            model: Some("openai/gpt-oss-120b".to_string()),
            created: 200,
            usage: Some(UsageJetons {
                total_tokens: Some(7),
            }),
        }],
    );
    let vues = journee.consommations();
    assert_eq!(vues.len(), 1);
    assert_eq!(vues[0].1.total_jetons(), 37);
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
/// diffèrent par les jetons et le second doit bien être compté.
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

/// Le témoin : Albert ne peut compter que plus que nous, jamais moins, les
/// autres clients de la clé s'ajoutant au sien. S'il compte moins, il a changé
/// d'assiette.
#[test]
fn le_temoin_signale_quand_albert_compte_moins() {
    let journee = journee_de_test();
    let jour = jour_utc();

    // Premier relevé : point zéro, pas une mesure.
    journee.ranger(jour, vec![enregistrement(100, 500_000)]);

    // Le proxy voit 400 000 jetons, Albert n'en facture que 200 000.
    journee.noter(MODELE, 400_000);
    reposer(&journee);
    journee.ranger(jour, vec![enregistrement(200, 200_000)]);

    // Relevé sans rien de neuf : le total d'Albert s'est figé, l'écart devient
    // un fait.
    journee.ranger(jour, vec![]);

    let etat = journee.etat.lock().expect("verrou");
    assert!(etat.temoin_signale, "50 % d'écart doit alerter");
}

/// La facturation d'Albert a plusieurs minutes de retard et arrive par
/// à-coups. Tant que son total monte encore, l'écart n'est qu'un arriéré.
#[test]
fn le_temoin_attend_que_le_compte_d_albert_se_fige() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, vec![enregistrement(100, 500_000)]);
    journee.noter(MODELE, 400_000);
    reposer(&journee);

    // Deux relevés au repos, mais le compte d'Albert bouge entre les deux.
    journee.ranger(jour, vec![enregistrement(200, 100_000)]);
    reposer(&journee);
    journee.ranger(jour, vec![enregistrement(300, 100_000)]);

    assert!(
        !journee.etat.lock().expect("verrou").temoin_signale,
        "un total qui monte encore ne dit rien de l'assiette"
    );
}

/// En pleine rafale, le relevé a du retard sur le proxy : l'écart n'est qu'une
/// avance, pas un changement d'assiette. Le témoin attend le repos.
#[test]
fn le_temoin_se_tait_tant_que_le_trafic_dure() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, vec![enregistrement(100, 500_000)]);
    journee.noter(MODELE, 400_000);
    // Pas de `reposer` : la requête vient d'être comptée.
    journee.ranger(jour, vec![enregistrement(200, 200_000)]);

    assert!(
        !journee.etat.lock().expect("verrou").temoin_signale,
        "le même écart ne doit rien dire tant que le trafic continue"
    );

    // Le trafic retombe : le relevé suivant a rattrapé, l'écart devient un fait.
    reposer(&journee);
    journee.ranger(jour, vec![enregistrement(300, 0)]);
    assert!(journee.etat.lock().expect("verrou").temoin_signale);
}

/// Un écart normal ne dit rien : Albert compte au moins autant que nous.
#[test]
fn le_temoin_se_tait_quand_les_comptes_concordent() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, vec![enregistrement(100, 500_000)]);
    journee.noter(MODELE, 300_000);
    journee.ranger(jour, vec![enregistrement(200, 300_000)]);

    let etat = journee.etat.lock().expect("verrou");
    assert!(!etat.temoin_signale);
}

/// Sous le seuil, un écart ne veut rien dire : deux requêtes ne mesurent rien.
#[test]
fn le_temoin_attend_d_avoir_assez_de_jetons() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, vec![enregistrement(100, 500_000)]);
    journee.noter(MODELE, 1000);
    journee.ranger(jour, vec![enregistrement(200, 10)]);

    let etat = journee.etat.lock().expect("verrou");
    assert!(!etat.temoin_signale);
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

//! Tests de [`super`] : le relevé par modèle, la remise à zéro et le témoin.

use super::releve::{totaux, Totaux};
use super::*;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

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

/// Le total du jour qu'Albert rend pour le modèle de test.
fn total_du_jour(requetes: u64, jetons: u64) -> Vec<(String, Totaux)> {
    vec![(MODELE.to_string(), (requetes, jetons))]
}

/// Ce que le relevé rend se retrouve tel quel dans la vue.
#[test]
fn un_releve_pose_le_total_du_jour() {
    let journee = journee_de_test();

    journee.ranger(jour_utc(), total_du_jour(2, 42));

    let vues = journee.consommations();
    assert_eq!(vues.len(), 1);
    assert_eq!(vues[0].0, MODELE);
    assert_eq!(vues[0].1.total_requetes(), 2);
    assert_eq!(vues[0].1.total_jetons(), 42);
}

/// Avant le chargement de la liste, le compteur local range sous le nom que le
/// client demande. Sans la table des noms, le même modèle tenait deux lignes.
#[test]
fn les_deux_nomenclatures_se_rejoignent_sur_le_nom_court() {
    let journee = journee_de_test();
    let jour = jour_utc();
    let large = |jetons| vec![("openweight-large".to_string(), (1, jetons))];

    journee.noter("openai/gpt-oss-120b", 5);
    journee.ranger(jour, large(30));
    // Deux lignes tant que les autres noms sont inconnus.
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
}

/// Albert rend le total du jour, pas ce qui est neuf : un relevé remplace le
/// précédent au lieu de s'y ajouter.
#[test]
fn un_releve_remplace_le_precedent() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, total_du_jour(1, 30));
    journee.ranger(jour, total_du_jour(2, 85));

    let conso = journee.consommations()[0].1;
    assert_eq!(conso.total_requetes(), 2);
    assert_eq!(conso.total_jetons(), 85);
}

/// Un modèle qu'Albert rend à zéro n'a pas de ligne : la carte ne liste que ce
/// qui a servi.
#[test]
fn un_modele_au_repos_n_a_pas_de_ligne() {
    let journee = journee_de_test();

    journee.ranger(jour_utc(), total_du_jour(0, 0));

    assert!(journee.consommations().is_empty());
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

    journee.ranger(jour, total_du_jour(1, 40));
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

    journee.ranger(jour, total_du_jour(1, 30));
    journee.ranger(jour - 1, total_du_jour(9, 900));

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
    journee.ranger(jour, total_du_jour(1, 500_000));

    // Le proxy voit 400 000 jetons, Albert n'en facture que 200 000.
    journee.noter(MODELE, 400_000);
    reposer(&journee);
    journee.ranger(jour, total_du_jour(2, 700_000));

    // Relevé sans rien de neuf : le total d'Albert s'est figé, l'écart devient
    // un fait.
    journee.ranger(jour, total_du_jour(2, 700_000));

    let etat = journee.etat.lock().expect("verrou");
    assert!(etat.temoin_signale, "50 % d'écart doit alerter");
}

/// La facturation d'Albert a plusieurs minutes de retard et arrive par
/// à-coups. Tant que son total monte encore, l'écart n'est qu'un arriéré.
#[test]
fn le_temoin_attend_que_le_compte_d_albert_se_fige() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, total_du_jour(1, 500_000));
    journee.noter(MODELE, 400_000);
    reposer(&journee);

    // Deux relevés au repos, mais le compte d'Albert bouge entre les deux.
    journee.ranger(jour, total_du_jour(2, 600_000));
    reposer(&journee);
    journee.ranger(jour, total_du_jour(3, 700_000));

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

    journee.ranger(jour, total_du_jour(1, 500_000));
    journee.noter(MODELE, 400_000);
    // Pas de `reposer` : la requête vient d'être comptée.
    journee.ranger(jour, total_du_jour(2, 700_000));

    assert!(
        !journee.etat.lock().expect("verrou").temoin_signale,
        "le même écart ne doit rien dire tant que le trafic continue"
    );

    // Le trafic retombe : le relevé suivant a rattrapé, l'écart devient un fait.
    reposer(&journee);
    journee.ranger(jour, total_du_jour(2, 700_000));
    assert!(journee.etat.lock().expect("verrou").temoin_signale);
}

/// Un écart normal ne dit rien : Albert compte au moins autant que nous.
#[test]
fn le_temoin_se_tait_quand_les_comptes_concordent() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, total_du_jour(1, 500_000));
    journee.noter(MODELE, 300_000);
    journee.ranger(jour, total_du_jour(2, 800_000));

    let etat = journee.etat.lock().expect("verrou");
    assert!(!etat.temoin_signale);
}

/// Sous le seuil, un écart ne veut rien dire : deux requêtes ne mesurent rien.
#[test]
fn le_temoin_attend_d_avoir_assez_de_jetons() {
    let journee = journee_de_test();
    let jour = jour_utc();

    journee.ranger(jour, total_du_jour(1, 500_000));
    journee.noter(MODELE, 1000);
    journee.ranger(jour, total_du_jour(2, 500_010));

    let etat = journee.etat.lock().expect("verrou");
    assert!(!etat.temoin_signale);
}

/// Un seau par jour, à additionner. Un champ nul ou absent vaut zéro, un refus
/// d'Albert n'est pas un total.
#[test]
fn les_seaux_s_additionnent() {
    let corps = r#"{"object":"list","total":2,"data":[
        {"object":"usage.bucket","requests":29,"total_tokens":458156},
        {"object":"usage.bucket","requests":null}
    ]}"#;
    assert_eq!(totaux(corps).expect("corps lisible"), (29, 458_156));
    assert_eq!(totaux(r#"{"data":[]}"#).expect("corps lisible"), (0, 0));
    assert!(totaux(r#"{"detail":[{"type":"missing"}]}"#).is_err());
}

/// Albert 0.8.0 exige `end_time`. Albert 0.9.3 filtre sur `model`, nom de
/// routeur seul : un alias rend une liste vide et `models` est ignoré.
#[tokio::test]
async fn le_releve_interroge_albert_modele_par_modele() {
    let serveur = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/usage"))
        .and(query_param("model", "gpt-oss-120b"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(r#"{"data":[{"requests":29,"total_tokens":458156}]}"#),
        )
        .with_priority(1)
        .mount(&serveur)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/usage"))
        .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"data":[]}"#))
        .mount(&serveur)
        .await;

    let journee = Journee::new(
        Client::new(),
        format!("{}/v1", serveur.uri()),
        "cle_de_test".to_string(),
    );
    journee.retenir_alias(vec![(
        "openweight-large".to_string(),
        vec!["gpt-oss-120b".to_string()],
    )]);
    journee.relever().await;

    let vues = journee.consommations();
    assert_eq!(vues.len(), 1);
    assert_eq!(vues[0].0, "openweight-large");
    assert_eq!(vues[0].1.total_requetes(), 29);
    assert_eq!(vues[0].1.total_jetons(), 458_156);

    // Un appel par nom, alias compris.
    let recues = serveur.received_requests().await.expect("requêtes gardées");
    assert_eq!(recues.len(), 2);
    let question = recues[0].url.query().unwrap_or_default();
    assert!(question.contains("start_time=") && question.contains("end_time="));
}

/// Un relevé raté se dit une fois, puis se tait jusqu'au prochain qui passe.
#[tokio::test]
async fn un_releve_rate_ne_se_dit_qu_une_fois() {
    let journee = journee_de_test();
    journee.retenir_alias(vec![(MODELE.to_string(), Vec::new())]);

    // Personne n'écoute sur ce port : l'appel échoue.
    journee.relever().await;
    assert!(journee.etat.lock().expect("verrou").echec_signale);
    assert!(journee.releve_il_y_a().is_none());

    journee.ranger(jour_utc(), total_du_jour(1, 30));
    assert!(!journee.etat.lock().expect("verrou").echec_signale);
}

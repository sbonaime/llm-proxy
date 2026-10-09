//! Tests de la table des paliers de repli et de leur politique de raisonnement.

use super::*;

/// Construit une table de paliers sans passer par l'environnement, pour que
/// les tests restent indépendants les uns des autres.
fn paliers_de_test() -> PaliersRepli {
    let palier = |modele: &str, raisonnement: Raisonnement| Palier {
        modele: modele.to_string(),
        raisonnement,
    };

    PaliersRepli {
        defaut: palier("openweight-large", Raisonnement::Defaut),
        fable: palier("openweight-small", Raisonnement::Coupe),
        opus: palier("openweight-medium", Raisonnement::Actif),
        sonnet: palier("openweight-code", Raisonnement::Client),
        haiku: palier("openweight-small", Raisonnement::Coupe),
    }
}

#[test]
fn les_modeles_vises_sont_rendus_sans_doublon() {
    assert_eq!(
        paliers_de_test().modeles(),
        vec![
            "openweight-large",
            "openweight-small",
            "openweight-medium",
            "openweight-code"
        ],
        "openweight-small sert deux paliers, il ne compte qu'une fois"
    );
}

#[test]
fn palier_reconnu_dans_un_identifiant_date() {
    let paliers = paliers_de_test();
    assert_eq!(
        paliers.palier_pour("claude-haiku-4-5-20251001").modele,
        "openweight-small"
    );
    assert_eq!(
        paliers.palier_pour("claude-sonnet-5").modele,
        "openweight-code"
    );
    assert_eq!(
        paliers.palier_pour("claude-opus-5[1m]").modele,
        "openweight-medium"
    );
}

#[test]
fn palier_insensible_a_la_casse() {
    let paliers = paliers_de_test();
    assert_eq!(
        paliers.palier_pour("Claude-Haiku-4-5").modele,
        "openweight-small"
    );
}

#[test]
fn modele_sans_palier_connu_prend_le_defaut() {
    let paliers = paliers_de_test();
    assert_eq!(
        paliers.palier_pour("claude-3-5-turbo").modele,
        "openweight-large"
    );
    assert_eq!(
        paliers.palier_pour("claude-3-5-turbo").raisonnement,
        Raisonnement::Defaut
    );
}

#[test]
fn le_palier_porte_sa_politique_de_raisonnement() {
    let paliers = paliers_de_test();
    assert_eq!(
        paliers.palier_pour("claude-opus-5").raisonnement,
        Raisonnement::Actif
    );
    assert_eq!(
        paliers.palier_pour("claude-haiku-4-5").raisonnement,
        Raisonnement::Coupe
    );
}

#[test]
fn raisonnement_absent_herite() {
    env::remove_var("TEST_RAISONNEMENT_ABSENT");
    assert_eq!(
        Raisonnement::depuis_env("TEST_RAISONNEMENT_ABSENT", Raisonnement::Actif),
        Raisonnement::Actif
    );
}

#[test]
fn raisonnement_valeurs_reconnues() {
    let cas = [
        ("defaut", Raisonnement::Defaut),
        ("client", Raisonnement::Client),
        ("actif", Raisonnement::Actif),
        ("ON", Raisonnement::Actif),
        ("coupe", Raisonnement::Coupe),
        ("  off  ", Raisonnement::Coupe),
    ];
    for (valeur, attendu) in cas {
        env::set_var("TEST_RAISONNEMENT_VALEURS", valeur);
        assert_eq!(
            Raisonnement::depuis_env("TEST_RAISONNEMENT_VALEURS", Raisonnement::Client),
            attendu,
            "valeur '{}'",
            valeur
        );
    }
    env::remove_var("TEST_RAISONNEMENT_VALEURS");
}

#[test]
fn raisonnement_herite_explicite_et_valeur_inconnue() {
    for valeur in ["herite", "inherit", "", "peut-etre"] {
        env::set_var("TEST_RAISONNEMENT_HERITE", valeur);
        assert_eq!(
            Raisonnement::depuis_env("TEST_RAISONNEMENT_HERITE", Raisonnement::Coupe),
            Raisonnement::Coupe,
            "valeur '{}'",
            valeur
        );
    }
    env::remove_var("TEST_RAISONNEMENT_HERITE");
}

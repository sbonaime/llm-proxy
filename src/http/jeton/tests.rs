//! Tests du jeton `PROXY_API_KEY` : lecture des en-têtes et comparaison.

use super::*;

/// Construit un jeu d'en-têtes à une entrée.
fn entetes(nom: &str, valeur: &str) -> HeaderMap {
    let mut entetes = HeaderMap::new();
    entetes.insert(
        axum::http::HeaderName::from_bytes(nom.as_bytes()).expect("nom d'en-tête"),
        valeur.parse().expect("valeur d'en-tête"),
    );
    entetes
}

#[test]
fn le_jeton_se_lit_dans_authorization_bearer() {
    let e = entetes("authorization", "Bearer secret");
    assert_eq!(jetons_presentes(&e), vec![&b"secret"[..]]);
}

/// Le schéma est insensible à la casse, le jeton non.
#[test]
fn le_schema_bearer_est_insensible_a_la_casse() {
    let e = entetes("authorization", "bearer secret");
    assert_eq!(jetons_presentes(&e), vec![&b"secret"[..]]);
}

/// Claude Code configuré par `ANTHROPIC_API_KEY` n'envoie pas `Authorization`.
#[test]
fn le_jeton_se_lit_aussi_dans_x_api_key() {
    let e = entetes("x-api-key", "secret");
    assert_eq!(jetons_presentes(&e), vec![&b"secret"[..]]);
}

#[test]
fn sans_en_tete_il_n_y_a_pas_de_jeton() {
    assert!(jetons_presentes(&HeaderMap::new()).is_empty());
}

/// Un `Authorization` d'un autre schéma ne doit pas être pris pour un jeton.
#[test]
fn authorization_sans_bearer_ne_donne_rien() {
    let e = entetes("authorization", "Basic dXNlcjpwYXNz");
    assert!(jetons_presentes(&e).is_empty());
}

/// `Authorization` présent mais vide après le schéma : rien à comparer.
#[test]
fn un_bearer_sans_valeur_ne_donne_rien() {
    let e = entetes("authorization", "Bearer ");
    assert!(jetons_presentes(&e).is_empty());
}

/// Les deux en-têtes sont essayés : un `Authorization` d'un autre schéma, posé
/// par un intermédiaire, ne doit pas masquer un `x-api-key` valide.
#[test]
fn un_authorization_inutilisable_ne_masque_pas_x_api_key() {
    let mut e = entetes("authorization", "Basic dXNlcjpwYXNz");
    e.insert("x-api-key", "secret".parse().expect("valeur"));
    assert_eq!(jetons_presentes(&e), vec![&b"secret"[..]]);
}

/// Deux jetons présentés, un seul bon : la requête passe.
#[test]
fn les_deux_en_tetes_sont_candidats() {
    let mut e = entetes("authorization", "Bearer autre");
    e.insert("x-api-key", "secret".parse().expect("valeur"));
    let candidats = jetons_presentes(&e);
    assert_eq!(candidats, vec![&b"autre"[..], &b"secret"[..]]);
    assert!(candidats
        .iter()
        .any(|presente| jeton_valide(b"secret", presente)));
}

#[test]
fn deux_jetons_egaux_sont_valides() {
    assert!(jeton_valide(b"secret", b"secret"));
}

#[test]
fn deux_jetons_de_meme_longueur_mais_differents_sont_refuses() {
    assert!(!jeton_valide(b"secret", b"secrez"));
}

#[test]
fn une_longueur_differente_est_refusee() {
    assert!(!jeton_valide(b"secret", b"secretsecret"));
    assert!(!jeton_valide(b"secret", b""));
}

#[test]
fn un_jeton_attendu_vide_n_accepte_que_le_vide() {
    assert!(jeton_valide(b"", b""));
    assert!(!jeton_valide(b"", b"secret"));
}

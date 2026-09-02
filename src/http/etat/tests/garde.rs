//! Qui a le droit d'ouvrir les pages locales.

use super::super::*;

#[test]
fn le_bouclage_ipv4_et_ipv6_est_accepte() {
    assert!(refus_hors_bouclage("127.0.0.1:52000".parse().unwrap()).is_none());
    assert!(refus_hors_bouclage("127.0.0.53:52000".parse().unwrap()).is_none());
    assert!(refus_hors_bouclage("[::1]:52000".parse().unwrap()).is_none());
}

#[test]
fn une_adresse_de_reseau_local_est_refusee() {
    for adresse in ["192.168.1.20:52000", "10.0.0.5:52000", "172.16.3.1:52000"] {
        let refus = refus_hors_bouclage(adresse.parse().unwrap());
        assert_eq!(
            refus.map(|reponse| reponse.status()),
            Some(StatusCode::FORBIDDEN),
            "adresse {}",
            adresse
        );
    }
}

#[test]
fn une_adresse_publique_est_refusee() {
    assert!(refus_hors_bouclage("203.0.113.7:52000".parse().unwrap()).is_some());
}

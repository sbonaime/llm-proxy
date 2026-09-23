//! Tests des compteurs par modèle : fenêtre glissante, débits, centiles.

use super::*;

fn appel(modele: &str, entree: u32, duree_ms: u64, pct: Option<u32>) -> AppelAlbert<'_> {
    AppelAlbert {
        modele,
        client: "test/1.0",
        jetons_entree: entree,
        jetons_sortie: 10,
        duree: Duration::from_millis(duree_ms),
        occupation_contexte_pct: pct,
        caracteres_sortie: 40,
    }
}

/// Un appel d'outil revient sans jeton de sortie. Compté dans le débit, sa
/// durée s'ajouterait sans ses jetons : le modèle paraîtrait ralenti alors
/// qu'il a répondu vite.
#[test]
fn les_appels_sans_jeton_de_sortie_ne_faussent_pas_le_debit() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();

    // Cinq réponses à 20 jetons/s, puis un appel d'outil de dix secondes.
    for _ in 0..5 {
        let mut a = appel("m", 100, 2000, None);
        a.jetons_sortie = 40;
        stats.enregistrer(&a, maintenant);
    }
    let mut outil = appel("m", 100, 10_000, None);
    outil.jetons_sortie = 0;
    stats.enregistrer(&outil, maintenant);

    let vue = stats.instantane("m", maintenant);
    assert_eq!(vue.debit_minute, Some(20));
    assert_eq!(vue.debit_habituel, Some(20));
    // L'appel d'outil n'a pas de débit : il ne peut pas être le creux.
    assert_eq!(vue.debit_creux, Some(20));
}

/// Le creux repère l'irrégularité que la moyenne masque : quatre réponses
/// rapides et une qui traîne donnent un débit d'ensemble encore flatteur.
#[test]
fn le_creux_retient_l_appel_le_plus_lent() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();

    for _ in 0..4 {
        let mut rapide = appel("m", 100, 1000, None);
        rapide.jetons_sortie = 40;
        stats.enregistrer(&rapide, maintenant);
    }
    let mut trainard = appel("m", 100, 10_000, None);
    trainard.jetons_sortie = 20;
    stats.enregistrer(&trainard, maintenant);

    let vue = stats.instantane("m", maintenant);
    assert_eq!(vue.debit_creux, Some(2));
    assert!(
        vue.debit_minute.unwrap() > 10,
        "la moyenne masque le trainard"
    );
}

/// Sous le seuil de référence, aucun ordinaire n'est publié : la page ne
/// peut pas crier au ralentissement sur deux appels.
#[test]
fn le_debit_habituel_attend_assez_d_appels() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();

    let mut a = appel("m", 100, 2000, None);
    a.jetons_sortie = 40;
    stats.enregistrer(&a, maintenant);

    let vue = stats.instantane("m", maintenant);
    assert_eq!(vue.debit_minute, Some(20));
    assert_eq!(vue.debit_habituel, None);
}

#[test]
fn les_totaux_s_accumulent() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();
    stats.enregistrer(&appel("m", 100, 500, None), maintenant);
    stats.enregistrer(&appel("m", 200, 800, None), maintenant);

    let vue = stats.instantane("m", maintenant);
    assert_eq!(vue.requetes, 2);
    assert_eq!(vue.requetes_minute, 2);
    assert_eq!(vue.jetons_entree, 300);
    assert_eq!(vue.jetons_sortie, 20);
    assert_eq!(vue.derniere_duree_ms, 800);
    assert_eq!(vue.jetons_entree_minute, 300);
}

#[test]
fn le_pic_de_contexte_ne_redescend_pas() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();
    stats.enregistrer(&appel("m", 10, 10, Some(12)), maintenant);
    stats.enregistrer(&appel("m", 10, 10, Some(87)), maintenant);
    stats.enregistrer(&appel("m", 10, 10, Some(3)), maintenant);

    assert_eq!(stats.instantane("m", maintenant).pic_contexte_pct, Some(87));
}

#[test]
fn une_fenetre_inconnue_ne_fausse_pas_le_pic() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();
    stats.enregistrer(&appel("m", 10, 10, None), maintenant);

    assert_eq!(stats.instantane("m", maintenant).pic_contexte_pct, None);
}

#[test]
fn les_appels_hors_fenetre_sortent_des_mesures_glissantes() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();
    stats.enregistrer(&appel("m", 500, 100, None), maintenant);

    // Une minute plus tard, l'appel est sorti de la fenêtre mais reste
    // dans les totaux cumulés.
    let plus_tard = maintenant + FENETRE_QUOTA + Duration::from_secs(1);
    let vue = stats.instantane("m", plus_tard);
    assert_eq!(vue.jetons_entree_minute, 0);
    assert_eq!(vue.requetes_minute, 0);
    assert_eq!(vue.latence_p50_ms, None);
    assert_eq!(vue.jetons_entree, 500);
}

#[test]
fn les_centiles_suivent_la_distribution() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();
    for ms in [100, 200, 300, 400, 5000] {
        stats.enregistrer(&appel("m", 1, ms, None), maintenant);
    }

    let vue = stats.instantane("m", maintenant);
    assert_eq!(vue.latence_p50_ms, Some(300));
    // Le 95e centile isole l'appel lent, que la médiane masque.
    assert_eq!(vue.latence_p95_ms, Some(5000));
}

#[test]
fn une_serie_vide_n_a_pas_de_centile() {
    assert_eq!(centile(&[], 50), None);
}

#[test]
fn un_appel_unique_est_son_propre_centile() {
    assert_eq!(centile(&[42], 50), Some(42));
    assert_eq!(centile(&[42], 95), Some(42));
}

/// Le cas d'une session d'agent : Albert ne compte aucun jeton de sortie, le
/// débit en jetons n'existe pas, celui en caractères tient quand même.
#[test]
fn le_debit_en_caracteres_survit_a_une_session_sans_jeton_compte() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();

    for _ in 0..APPELS_MIN_REFERENCE {
        let mut outil = appel("m", 100, 2_000, None);
        outil.jetons_sortie = 0;
        outil.caracteres_sortie = 300;
        stats.enregistrer(&outil, maintenant);
    }

    let vue = stats.instantane("m", maintenant);
    assert_eq!(vue.debit_minute, None, "aucun jeton de sortie à mesurer");
    assert_eq!(vue.debit_caracteres_minute, Some(150));
    assert_eq!(vue.debit_caracteres_habituel, Some(150));
}

/// Une réponse sans un seul caractère ne fabrique pas un débit nul.
#[test]
fn une_reponse_vide_ne_donne_aucun_debit_en_caracteres() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();
    let mut vide = appel("m", 100, 2_000, None);
    vide.caracteres_sortie = 0;
    stats.enregistrer(&vide, maintenant);

    let vue = stats.instantane("m", maintenant);
    assert_eq!(vue.debit_caracteres_minute, None);
}

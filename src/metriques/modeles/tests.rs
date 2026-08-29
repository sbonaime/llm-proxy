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

#[test]
fn la_fenetre_pleine_donne_le_temps_a_attendre() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();

    // Deux appels de 600 jetons, le premier vieux de 50 s, le second de 10 s.
    stats.enregistrer(
        &appel("m", 600, 10, None),
        maintenant - Duration::from_secs(50),
    );
    stats.enregistrer(
        &appel("m", 600, 10, None),
        maintenant - Duration::from_secs(10),
    );

    // Sous la limite : rien à attendre.
    assert_eq!(stats.attente_sous_limite(2000, maintenant), None);

    // Au-dessus : la sortie du premier appel de la fenêtre suffit à
    // repasser sous la limite, soit 10 s d'attente.
    let attente = stats.attente_sous_limite(1000, maintenant).unwrap();
    assert_eq!(attente.as_secs(), 10);

    // Limite plus basse que le seul appel restant : il faut attendre la
    // sortie des deux, soit 50 s.
    let attente = stats.attente_sous_limite(500, maintenant).unwrap();
    assert_eq!(attente.as_secs(), 50);

    // La fenêtre est sous le plafond de 2000, mais une requête de 900 jetons
    // le dépasserait. L'appelant retire sa place du plafond : 2000 - 900.
    // Sans ça, la requête partait vers un 429 certain.
    assert!(stats.attente_sous_limite(1100, maintenant).is_some());
}

/// La course que la réservation existe pour fermer : sans elle, deux requêtes
/// concurrentes voient la même place libre et partent ensemble.
#[test]
fn une_requete_en_vol_occupe_la_fenetre() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();

    stats.enregistrer(&appel("m", 600, 10, None), maintenant);

    // Sous une limite de 1000, il reste de la place pour une requête.
    assert_eq!(stats.attente_sous_limite(1000, maintenant), None);

    // La première part et prend sa place. La seconde ne doit plus la voir.
    stats.reserver(600, 1, maintenant);
    assert!(
        stats.attente_sous_limite(1000, maintenant).is_some(),
        "la requête en vol doit occuper la fenêtre"
    );

    // Albert a répondu : la place est rendue, la fenêtre se rouvre.
    stats.liberer(1);
    assert_eq!(stats.attente_sous_limite(1000, maintenant), None);
}

/// Une réservation jamais rendue, sur un chemin d'erreur oublié, ne doit pas
/// bloquer le modèle plus longtemps que la fenêtre.
#[test]
fn une_reservation_oubliee_s_ecoule_avec_la_fenetre() {
    let mut stats = StatsModele::default();
    let maintenant = Instant::now();

    stats.reserver(5000, 1, maintenant - Duration::from_secs(61));

    assert_eq!(stats.attente_sous_limite(1000, maintenant), None);
}

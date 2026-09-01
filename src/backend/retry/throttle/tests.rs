//! Tests de [`super`].

use super::*;
use crate::backend::retry::classify::Resource;

/// Modèle témoin des tests et son voisin pour vérifier l'isolation.
const MODELE: &str = "openweight-large";
const AUTRE_MODELE: &str = "DeepSeek-V4-Flash";

#[test]
fn recent_initialement_faux() {
    let t = ThrottleState::new();
    assert!(!t.was_recently_throttled(MODELE));
}

#[test]
fn recent_vrai_apres_record() {
    let t = ThrottleState::new();
    t.record_429(MODELE);
    assert!(t.was_recently_throttled(MODELE));
}

#[test]
fn recent_partage_entre_clones() {
    let t = ThrottleState::new();
    let c = t.clone();
    c.record_429(MODELE);
    assert!(t.was_recently_throttled(MODELE));
}

#[test]
fn recent_ne_deborde_pas_sur_un_autre_modele() {
    let t = ThrottleState::new();
    t.record_429(MODELE);
    assert!(!t.was_recently_throttled(AUTRE_MODELE));
}

#[test]
fn cooldown_initialement_inactif() {
    let t = ThrottleState::new();
    assert!(t.cooldown_remaining(MODELE).is_none());
}

#[test]
fn cooldown_actif_apres_perday() {
    let t = ThrottleState::new();
    t.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));
    let remaining = t.cooldown_remaining(MODELE);
    assert!(remaining.is_some());
    let d = remaining.unwrap();
    // Cooldown jusqu'au prochain minuit UTC + marge : entre quelques secondes
    // et un peu plus de 24 h selon l'heure UTC du test.
    assert!(d >= Duration::from_secs(1));
    assert!(d <= Duration::from_secs(SECONDS_PER_DAY) + TPD_RESET_MARGIN);
}

/// Minuit UTC est une hypothèse, pas une garantie d'Albert. Si le quota est
/// encore refusé après l'échéance, repartir sur un minuit déjà passé donnerait
/// presque 24 h d'attente : une heure suffit à retester.
#[test]
fn un_reset_manque_prolonge_d_une_heure() {
    let t = ThrottleState::new();
    t.record_abandon(MODELE, &LimitKind::PerDay(Resource::Requests));

    // L'échéance est passée.
    if let Ok(mut table) = t.per_model.lock() {
        if let Some(entree) = table.get_mut(MODELE) {
            entree.cooldown_until = Some(Instant::now() - Duration::from_secs(1));
        }
    }

    // Et Albert refuse toujours.
    t.record_abandon(MODELE, &LimitKind::PerDay(Resource::Requests));

    let reste = t.cooldown_remaining(MODELE).expect("cooldown reparti");
    assert!(reste <= PROLONGATION_JOURNALIERE);
    assert!(reste > PROLONGATION_JOURNALIERE - Duration::from_secs(5));
}

/// La page doit pouvoir distinguer un quota du jour épuisé, qui tient jusqu'au
/// reset, d'un filet de sécurité qui passe tout seul. Les deux affichaient la
/// même ligne, à la durée près.
#[test]
fn le_cooldown_journalier_se_distingue_du_filet_de_securite() {
    let t = ThrottleState::new();
    t.record_abandon(MODELE, &LimitKind::PerDay(Resource::Requests));
    let vue = t.instantane();
    assert!(vue[0].cooldown_journalier, "quota du jour épuisé");

    // Deux abandons rapprochés hors quota journalier : cooldown court et la
    // ligne ne doit pas annoncer un reset qui n'a pas lieu d'être.
    let court = ThrottleState::new();
    court.record_abandon(MODELE, &LimitKind::PerMinute(Resource::Requests));
    court.record_abandon(MODELE, &LimitKind::PerMinute(Resource::Requests));
    let vue = court.instantane();
    assert!(
        vue[0].cooldown_restant_secs.is_some(),
        "le filet de sécurité doit être armé"
    );
    assert!(!vue[0].cooldown_journalier, "ce n'est pas un quota du jour");
}

/// Le cas qui motive l'indexation par modèle : Albert a supprimé les limites
/// journalières de `DeepSeek-V4-Flash` seul. Un 429 journalier venu du modèle
/// de repli ne doit pas refuser les requêtes vers un modèle qui n'a plus de
/// quota journalier.
#[test]
fn cooldown_journalier_ne_deborde_pas_sur_un_autre_modele() {
    let t = ThrottleState::new();
    t.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));
    assert!(t.cooldown_remaining(MODELE).is_some());
    assert!(t.cooldown_remaining(AUTRE_MODELE).is_none());
}

#[test]
fn cooldown_inactif_apres_perminute_unique() {
    let t = ThrottleState::new();
    t.record_abandon(MODELE, &LimitKind::PerMinute(Resource::Tokens));
    assert!(t.cooldown_remaining(MODELE).is_none());
}

#[test]
fn cooldown_apres_2_abandons_consecutifs() {
    let t = ThrottleState::new();
    t.record_abandon(MODELE, &LimitKind::PerMinute(Resource::Tokens));
    assert!(t.cooldown_remaining(MODELE).is_none());
    t.record_abandon(MODELE, &LimitKind::PerMinute(Resource::Tokens));
    let remaining = t.cooldown_remaining(MODELE);
    assert!(remaining.is_some());
    let d = remaining.unwrap();
    assert!(d <= SHORT_BACKEND_COOLDOWN);
    assert!(d > SHORT_BACKEND_COOLDOWN - Duration::from_secs(2));
}

/// Deux abandons par minute sur deux modèles différents ne sont pas deux
/// abandons consécutifs : chaque modèle compte les siens.
#[test]
fn deux_abandons_sur_deux_modeles_ne_declenchent_pas_de_cooldown() {
    let t = ThrottleState::new();
    t.record_abandon(MODELE, &LimitKind::PerMinute(Resource::Tokens));
    t.record_abandon(AUTRE_MODELE, &LimitKind::PerMinute(Resource::Tokens));
    assert!(t.cooldown_remaining(MODELE).is_none());
    assert!(t.cooldown_remaining(AUTRE_MODELE).is_none());
}

#[test]
fn cooldown_perhour_seul_ne_declenche_pas() {
    let t = ThrottleState::new();
    t.record_abandon(MODELE, &LimitKind::PerHour(Resource::Requests));
    assert!(t.cooldown_remaining(MODELE).is_none());
}

#[test]
fn cooldown_partage_entre_clones() {
    let t = ThrottleState::new();
    let c = t.clone();
    c.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));
    assert!(t.cooldown_remaining(MODELE).is_some());
}

/// Une entrée sans cooldown actif et dont les évènements sont sortis de
/// leurs fenêtres est purgée, sinon la table croîtrait au fil des modèles
/// demandés par les clients.
#[test]
fn entree_inerte_purgee_a_la_modification_suivante() {
    let t = ThrottleState::new();
    t.record_429(MODELE);
    // On vieillit artificiellement l'entrée au-delà de la fenêtre des 429.
    // `checked_sub` renvoie `None` sur une machine démarrée depuis moins
    // longtemps que la fenêtre, cas où l'entrée est inerte de la même façon.
    if let Ok(mut table) = t.per_model.lock() {
        let entree = table.get_mut(MODELE).unwrap();
        entree.last_429_at = Instant::now().checked_sub(RECENT_429_WINDOW + Duration::from_secs(1));
    }

    t.record_429(AUTRE_MODELE);

    let table = t.per_model.lock().unwrap();
    assert!(!table.contains_key(MODELE));
    assert!(table.contains_key(AUTRE_MODELE));
}

/// À l'inverse, un cooldown encore actif protège son entrée de la purge,
/// même longtemps après le 429 qui l'a armé.
#[test]
fn entree_en_cooldown_survit_a_la_purge() {
    let t = ThrottleState::new();
    t.record_abandon(MODELE, &LimitKind::PerDay(Resource::Tokens));

    t.record_429(AUTRE_MODELE);

    assert!(t.cooldown_remaining(MODELE).is_some());
}

#[test]
fn duration_until_next_utc_midnight_dans_la_journee() {
    let d = duration_until_next_utc_midnight();
    assert!(d > Duration::ZERO);
    assert!(d <= Duration::from_secs(SECONDS_PER_DAY));
}

#[test]
fn format_duration_human_lisible() {
    assert_eq!(format_duration_human(Duration::from_secs(5)), "5s");
    assert_eq!(format_duration_human(Duration::from_secs(65)), "1m05s");
    assert_eq!(format_duration_human(Duration::from_secs(3725)), "1h02m");
    assert_eq!(format_duration_human(Duration::from_secs(86400)), "24h00m");
}

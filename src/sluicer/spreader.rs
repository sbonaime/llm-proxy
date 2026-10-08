//! # Spreader : répartir la cadence de l'agent dans le temps
//!
//! Spreader, l'épandeur : là où le sluicer retient la requête à l'entrée, le
//! spreader étale les tours de l'agent à la sortie. Un agent n'envoie la
//! requête N+1 qu'après avoir reçu la fin de la réponse N : retenir cet
//! événement terminal déplace l'attente là où le statut 200 est déjà parti et
//! où la connexion peut être entretenue par des pings, au lieu de la faire
//! subir muette avant l'envoi suivant.
//!
//! Budgets : une connexion muette est coupée vers 300 s par Claude Code ; une
//! fois le corps commencé, le silence toléré est de 180 s (lu dans le binaire,
//! non mesuré). Un ping toutes les quinze secondes couvre les deux largement.
//!
//! Ne jamais retenir pour rien : la retenue est recalculée à chaque tick, et
//! aucune conversation d'un seul tour n'est retenue, un client qui n'enchaîne
//! pas n'ayant rien à attendre.

use super::fenetre::FENETRE_QUOTA;
use super::{Reservation, Sluicer};
use std::time::Duration;

/// Ce qui commande la retenue, pour la ligne de journal qui l'ouvre.
pub(crate) const CAUSE_FENETRE_RPM: &str = "fenêtre RPM pleine";
pub(crate) const CAUSE_FENETRE_TPM: &str = "fenêtre TPM pleine";
pub(crate) const CAUSE_LISSAGE: &str = "lissage";

/// Cadence des pings pendant une retenue.
pub(crate) const TICK_PING: Duration = Duration::from_secs(15);

/// Retenue maximale hors flux, silence compris depuis le départ de la requête.
///
/// Le chemin non streamé n'a aucun moyen de faire signe : la connexion reste
/// muette et le client coupe vers 300 s.
pub(crate) const BUDGET_SANS_FLUX: Duration = Duration::from_secs(280);

/// Tours connus avant de retenir quoi que ce soit.
const TOURS_MIN: u32 = 2;

/// En deçà, la retenue passe inaperçue et l'annonce dérangerait plus qu'elle
/// n'informerait.
const ANNONCE_MIN: Duration = Duration::from_secs(15);

/// Ce que le client lit quand la retenue s'annonce. Sans chiffre : le décompte
/// bouge, le texte reste tel qu'il est parti.
const ANNONCE: &str = "\n[llm-proxy : quota Albert atteint, reprise dans moins d'une minute]";

/// La ligne à émettre au début d'une retenue, s'il y a lieu.
///
/// `actif` vient de `SPREADER_MESSAGE`. La ligne entre dans la transcription du
/// client, donc dans le contexte qu'il renverra : elle reste une option d'essai.
pub(crate) fn annonce_visible(actif: bool, reste: Duration) -> Option<&'static str> {
    (actif && reste > ANNONCE_MIN).then_some(ANNONCE)
}

/// Retenue tenable hors flux, une fois retiré ce que l'appel a déjà consommé du
/// budget de silence. `None` quand il n'en reste rien.
pub(crate) fn retenue_bornee(retenue: Duration, ecoule: Duration) -> Option<Duration> {
    BUDGET_SANS_FLUX
        .checked_sub(ecoule)
        .map(|reste| retenue.min(reste))
}

impl Sluicer {
    /// Temps pendant lequel retenir la fin de cette réponse, pour que la
    /// requête suivante de la même conversation trouve la place libre.
    ///
    /// `None` quand il n'y a rien à gagner : spreader coupé, conversation d'un
    /// seul tour ou fenêtre déjà assez libre. À appeler après `confirmer`, le
    /// calcul portant sur la fenêtre telle que ce tour la laisse.
    ///
    /// La chaîne rendue nomme ce qui commande, pour la ligne de journal.
    pub fn retenue(&self, place: &Reservation) -> Option<(Duration, &'static str)> {
        if !self.spreader {
            return None;
        }

        let (tours, completion_tokens) = self.prediction.dernier_tour(place.cle())?;
        if tours < TOURS_MIN {
            return None;
        }

        // La réponse repart dans le contexte du tour suivant : quatre octets
        // par jeton, l'ordre de grandeur suffit, la prédiction corrige le reste.
        let octets_suivants = place.octets() + 4 * completion_tokens as usize;
        let predit = self
            .prediction
            .predire(place.cle(), place.modele(), octets_suivants);

        let (requetes, jetons) = self.attentes(place.modele(), predit, None);
        let fenetre = requetes.max(jetons);
        // Même règle que le portillon : à égalité, le RPM.
        let cause_fenetre = if requetes >= jetons {
            CAUSE_FENETRE_RPM
        } else {
            CAUSE_FENETRE_TPM
        };
        let lissage = self.lissage(place.modele(), predit);

        // La fenêtre l'emporte à égalité : elle évite un refus, le lissage
        // ne fait qu'étaler.
        let (retenue, cause) = match (fenetre, lissage) {
            (Some(f), Some(l)) if l > f => (l, CAUSE_LISSAGE),
            (Some(f), _) => (f, cause_fenetre),
            (None, Some(l)) => (l, CAUSE_LISSAGE),
            (None, None) => return None,
        };

        // Une requête déjà retenue au portillon n'attend pas deux fois.
        let reste = retenue.saturating_sub(place.attente());
        (!reste.is_zero()).then_some((reste, cause))
    }

    /// Part que le tour suivant représente dans ce qu'il reste de la fenêtre,
    /// rendue au compte-goutte plutôt qu'en une pause unique une fois pleine.
    ///
    /// Le rythme se calcule sur le budget restant et non sur le plafond : au
    /// moment où le lissage commence, la rafale a déjà rempli le seuil, et
    /// viser le rythme d'une fenêtre vide laissait cette dette se solder par
    /// une dernière pause.
    ///
    /// `None` sous le seuil, sans plafond connu ou quand le tour suivant ne
    /// tient plus dans le budget : la fenêtre fait mieux. Pas de marge de trois
    /// secondes, le lissage n'évite aucun refus.
    pub(super) fn lissage(&self, nom: &str, predit: u32) -> Option<Duration> {
        let seuil = (self.lissage > 0).then_some(self.lissage)?;
        let plafond = self.plafonds.tpm_de(nom)?;
        let seuil_jetons = plafond * seuil as u64 / 100;

        // Un seul appel pour deux réponses : rien sous le seuil, sinon le temps
        // qu'il faut pour y repasser, qui borne la retenue.
        let borne = self.fenetres.attente_jetons(nom, seuil_jetons, None)?;

        let (total, plus_ancien) = self.fenetres.charge(nom);
        let budget = plafond.saturating_sub(total);
        if budget < predit as u64 {
            return None;
        }

        // Ce budget doit tenir jusqu'à ce que la plus ancienne entrée sorte de
        // la minute et rende sa place.
        let delai = plus_ancien.map_or(Duration::ZERO, |depart| {
            FENETRE_QUOTA.saturating_sub(depart.elapsed())
        });
        let part = delai.mul_f64(predit as f64 / budget as f64);
        Some(part.min(borne))
    }
}

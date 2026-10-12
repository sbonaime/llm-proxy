//! Le portillon : calculer l'attente et prendre sa place.
//!
//! Un 429 coûte un aller-retour et un backoff plus long que l'attente réelle :
//! mieux vaut attendre avant de partir que se faire refuser après.

use super::attentes::{GardeAttente, Nature};
use super::fenetre::Reservation;
use super::plafonds::{ATTENTE_RPM_MAX, ATTENTE_TPM_MAX};
use super::tour::Ticket;
use super::{Sluicer, MARGE_FENETRE, TOURS_PLACE_MAX};
use std::time::Duration;

/// Attente d'une requête qui cède son tour, si personne ne la réveille : un
/// peu plus que [`MARGE_FENETRE`], le retard de celle qui passe devant.
const CEDER: Duration = Duration::from_secs(4);

/// Octets de corps par jeton, majorés : le ratio mesuré est de 4
/// (`RATIO_INITIAL`), 6 laisse une marge. `octets / 6` sous-estime donc le
/// coût.
const DIVISEUR_PLANCHER: u64 = 6;

impl Sluicer {
    /// Les deux attentes séparément, pour que le journal nomme celle qui
    /// commande. Chacune porte [`MARGE_FENETRE`].
    pub(super) fn attentes(
        &self,
        nom: &str,
        estimation: u32,
        exclure: Option<u64>,
    ) -> (Option<Duration>, Option<Duration>) {
        let requetes = self
            .plafonds
            .rpm_connu(nom)
            .and_then(|limite| self.fenetres.attente_requetes(nom, limite as u64, exclure))
            .map(|attente| attente + MARGE_FENETRE);

        // La place de la requête est retirée du plafond : attendre d'être sous
        // le plafond ne suffit pas, Albert compte aussi les jetons qui partent.
        // Une requête plus grosse que le plafond ne gagne rien à attendre.
        let jetons = self
            .plafonds
            .tpm_de(nom)
            .and_then(|limite| limite.checked_sub(estimation as u64))
            .and_then(|plafond_utile| self.fenetres.attente_jetons(nom, plafond_utile, exclure))
            .map(|attente| attente + MARGE_FENETRE);

        (requetes, jetons)
    }

    /// Une tentative de prise de place, plafonds du moment compris.
    ///
    /// Les attentes rendues portent [`MARGE_FENETRE`], comme celles de
    /// [`Self::attentes`].
    fn tenter_place(
        &self,
        nom: &str,
        predits: u32,
        octets: usize,
        cle: u64,
    ) -> Result<Reservation, (Option<Duration>, Option<Duration>)> {
        let plafond_requetes = self.plafonds.rpm_connu(nom).map(|limite| limite as u64);

        // La place de la requête est retirée du plafond : attendre d'être sous
        // le plafond ne suffit pas, Albert compte aussi les jetons qui partent.
        // Une requête plus grosse que le plafond ne gagne rien à attendre.
        let plafond_jetons = self
            .plafonds
            .tpm_de(nom)
            .and_then(|limite| limite.checked_sub(predits as u64));

        self.fenetres
            .tenter(nom, plafond_requetes, plafond_jetons, predits, octets, cle)
            .map_err(|(requetes, jetons)| {
                (
                    requetes.map(|attente| attente + MARGE_FENETRE),
                    jetons.map(|attente| attente + MARGE_FENETRE),
                )
            })
    }

    /// Le dépassement du quota par le plancher, pas par l'estimation :
    /// `None` si elle tient dans le quota ou si le TPM est inconnu.
    pub fn depassement_du_quota(&self, nom: &str, octets: usize) -> Option<(u64, u64)> {
        let limite = self.plafonds.tpm_de(nom)?;
        let plancher = octets as u64 / DIVISEUR_PLANCHER;
        (plancher > limite).then_some((plancher, limite))
    }

    /// Vrai si relancer ne sert à rien : Albert refuse sur les jetons et la
    /// requête est estimée plus grosse que le quota d'une minute.
    pub fn sans_espoir(&self, place: &Reservation, refus: &str) -> bool {
        super::plafonds::tpm_cite(refus).is_some()
            && self
                .plafonds
                .tpm_de(place.modele())
                .is_some_and(|limite| place.jetons() as u64 > limite)
    }

    /// Vrai si aucune requête passant devant celle-ci ne tiendrait dans la
    /// fenêtre : la place qui se libère est alors pour elle.
    fn a_son_tour(&self, nom: &str, ticket: &Ticket) -> bool {
        !self
            .tours
            .devant(nom, ticket.id())
            .into_iter()
            .any(|predits| self.attentes(nom, predits, None) == (None, None))
    }

    /// Retient la requête tant qu'une fenêtre est pleine, puis prend sa place.
    /// Quand plusieurs clients attendent, ils passent chacun leur tour.
    ///
    /// Vérification et réservation sous le même verrou : la place n'est jamais
    /// prise sur un calcul vieilli par le sommeil.
    pub async fn attendre_sa_place(
        &self,
        nom: &str,
        client: &str,
        octets: usize,
        cle: u64,
    ) -> Reservation {
        let predits = self.prediction.predire(cle, nom, octets);
        let mut ticket = self
            .tours
            .inscrire(nom, client, predits, self.reveil.clone());

        // Plus grosse que le quota d'une minute, la requête a peu de chances
        // d'aboutir : attendre ne lui rendrait pas de place. Elle part quand
        // même, Albert devrait la refuser ; le dire une fois, avant l'envoi.
        if let Some(limite) = self.plafonds.tpm_de(nom) {
            if predits as u64 > limite {
                tracing::warn!(
                    "📏 {} : requête de {} jetons estimés, quota d'une minute {}. \
                     Albert devrait la refuser, il faut réduire le contexte envoyé.",
                    nom,
                    predits,
                    limite
                );
            }
        }

        let mut tour = 0;
        // Horloge de tokio : en temps figé, les tests la font avancer pendant le sommeil.
        let debut = tokio::time::Instant::now();

        // Un seul garde pour toute l'attente, ajusté à chaque tour : la page
        // d'état compte une requête retenue, pas une par tentative.
        let mut garde: Option<GardeAttente> = None;

        while tour < TOURS_PLACE_MAX {
            // Écoute posée avant l'essai : une correction survenue entre
            // l'essai et le sommeil ne se perd pas.
            let reveil = self.reveil.notified();
            tokio::pin!(reveil);
            reveil.as_mut().enable();

            // Hors de son tour, la requête calcule son attente sans prendre de
            // place.
            let a_son_tour = self.a_son_tour(nom, &ticket);
            let essai = if a_son_tour {
                self.tenter_place(nom, predits, octets, cle)
            } else {
                Err(self.attentes(nom, predits, None))
            };
            let (requetes, jetons) = match essai {
                Ok(mut place) => {
                    if garde.is_some() {
                        place.marquer_attente(debut.elapsed());
                    }
                    ticket.servi();
                    return place;
                }
                Err(attentes) => attentes,
            };

            let attente = match requetes.max(jetons) {
                Some(attente) => attente,
                // Rien à attendre de la fenêtre : la requête part.
                None if a_son_tour => break,
                // La place revient à une requête passée devant, qui réveille
                // en partant.
                None => {
                    tokio::select! {
                        _ = tokio::time::sleep(CEDER) => tour += 1,
                        _ = &mut reveil => {}
                    }
                    continue;
                }
            };

            // Les deux seuils valent la même chose ; celui de la fenêtre qui
            // commande est retenu pour que le message dise laquelle.
            let (fenetre, seuil) = if requetes >= jetons {
                ("RPM", ATTENTE_RPM_MAX)
            } else {
                ("TPM", ATTENTE_TPM_MAX)
            };

            if attente > seuil {
                tracing::warn!(
                    "⚠  Fenêtre {} de {} pleine pour encore {:.1} s, requête envoyée sans attendre",
                    fenetre,
                    nom,
                    attente.as_secs_f32()
                );
                break;
            }
            journaliser_attente(fenetre, nom, attente, garde.is_none());
            ajuster_garde(&mut garde, &self.registre, nom, fenetre, attente);

            // Une fenêtre corrigée réveille avant l'échéance : la place est
            // retentée tout de suite. Seule l'échéance compte pour un tour.
            tokio::select! {
                _ = tokio::time::sleep(attente) => tour += 1,
                _ = &mut reveil => {}
            }
        }

        if tour == TOURS_PLACE_MAX {
            tracing::warn!(
                "⚠  Fenêtre de {} toujours pleine après {} tentatives, requête envoyée sans attendre",
                nom,
                TOURS_PLACE_MAX
            );
        }

        let mut place = self.fenetres.reserver(nom, predits, octets, cle);
        if garde.is_some() {
            place.marquer_attente(debut.elapsed());
        }
        ticket.servi();
        place
    }
}

/// Ouvre la garde d'attente au premier tour, la réajuste aux suivants : la page
/// d'état compte une requête retenue, pas une par tentative.
fn ajuster_garde(
    garde: &mut Option<GardeAttente>,
    registre: &super::Attentes,
    nom: &str,
    fenetre: &'static str,
    attente: Duration,
) {
    match garde {
        Some(ouverte) => ouverte.ajuster(attente),
        None => *garde = Some(registre.ouvrir(nom, Nature::Portillon, fenetre, attente)),
    }
}

/// Dit l'attente au journal : une ligne visible la première fois, un simple
/// debug ensuite, les suivantes n'étant que du rattrapage.
fn journaliser_attente(fenetre: &str, nom: &str, attente: Duration, premiere: bool) {
    if premiere {
        tracing::info!(
            "⏳ Fenêtre {} de {} pleine, attente de {:.1} s avant envoi",
            fenetre,
            nom,
            attente.as_secs_f32()
        );
    } else {
        tracing::debug!(
            "⏳ Fenêtre {} de {} toujours pleine, {:.1} s de plus",
            fenetre,
            nom,
            attente.as_secs_f32()
        );
    }
}

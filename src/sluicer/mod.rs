//! # Sluicer : la vanne du débit vers Albert
//!
//! Sluicer, l'éclusier : on retient à l'entrée, on relâche quand la voie est
//! libre. Tout ce qui règle le débit des requêtes vers Albert vit ici et le
//! reste du proxy ne connaît que ce fichier.
//!
//! Trois pièces : les plafonds ([`plafonds`]), d'où viennent les chiffres ; la
//! fenêtre glissante ([`fenetre`]), qui dit ce qui a déjà été consommé ; et le
//! portillon ci-dessous, qui retient la requête le temps qu'il faut.
//!
//! Un 429 coûte un aller-retour et un backoff plus long que l'attente réelle :
//! mieux vaut attendre avant de partir que se faire refuser après.

mod attentes;
mod fenetre;
mod instantane;
mod journee;
mod plafonds;
mod prediction;
mod spreader;

#[cfg(test)]
mod tests;

/// Les modèles d'Albert : nom canonique et autres noms, dans l'ordre de
/// création. Voir [`Sluicer::declarer_modeles`].
pub type NomsModeles = Vec<(String, Vec<String>)>;

pub use attentes::GardeAttente;
pub use fenetre::Reservation;
pub(crate) use fenetre::FENETRE_QUOTA;
pub use instantane::InstantaneSluicer;
pub use prediction::empreinte_conversation;
pub(crate) use spreader::{
    annonce_visible, retenue_bornee, CAUSE_FENETRE, CAUSE_LISSAGE, TICK_PING,
};

use crate::config::Config;
use attentes::{Attentes, Nature};
use fenetre::Fenetres;
use journee::{Journee, RELEVE_JOURNEE};
use plafonds::{Plafonds, ATTENTE_RPM_MAX, ATTENTE_TPM_MAX, RELEVE_PLAFONDS};
use prediction::Prediction;
use reqwest::Client;
use std::collections::HashMap;
use std::time::Duration;

/// Marge ajoutée à toute attente calculée sur la fenêtre.
///
/// Albert compte les jetons à l'arrivée, le proxy date sa fenêtre au départ :
/// relâcher au plus juste ramenait un 429 une seconde trop tôt (mesuré le
/// 2026-08-29).
const MARGE_FENETRE: Duration = Duration::from_secs(3);

/// Tentatives de prise de place avant de partir sans attendre.
///
/// Chaque tour attend au moins la libération suivante, donc dix tours couvrent
/// largement une fenêtre. La borne existe pour le cas où un plafond abaissé
/// pendant l'attente rendrait la place inatteignable.
const TOURS_PLACE_MAX: usize = 10;

/// Le portillon d'entrée vers Albert.
///
/// Clonable et partagé, comme `ThrottleState` : l'état est derrière des `Arc`,
/// une copie voit ce que les autres écrivent.
#[derive(Clone)]
pub struct Sluicer {
    plafonds: Plafonds,
    fenetres: Fenetres,
    /// Ce qu'une requête va coûter, appris du tour précédent de la même
    /// conversation.
    prediction: Prediction,
    /// `SPREADER_ENABLED` : retenir ou non la fin d'une réponse.
    spreader: bool,
    /// `SPREADER_LISSAGE` : occupation de la fenêtre au-delà de laquelle la
    /// cadence est étalée. Zéro coupe le lissage.
    lissage: u8,
    /// Ce qui est retenu à l'instant et ce qui l'a été : l'envers des 429, que
    /// rien d'autre ne montre. Nommé registre pour ne pas se confondre avec le
    /// calcul d'attente juste à côté.
    registre: Attentes,
    /// Ce que la journée a consommé, pour voir venir un quota journalier.
    journee: Journee,
}

impl Sluicer {
    /// `client` est celui du backend : `reqwest` partage son pool de connexions
    /// derrière un `Arc`, en cloner un ici n'en ouvre pas d'autre.
    pub fn new(config: &Config, client: Client) -> Self {
        let sluicer = Self::depuis(
            client,
            config.albert_api_url.clone(),
            config.albert_api_key.clone(),
            config.tpm_auto,
            config.spreader_enabled,
            config.spreader_lissage,
            config.albert_rpm.clone(),
        );

        // Le plafond posé à la main tient dès le démarrage. Un refus d'Albert
        // citant autre chose l'écrasera : lui seul mesure la vérité.
        if let Some(valeur) = config.tpm_fixe {
            sluicer
                .plafonds
                .retenir_tpm(valeur, plafonds::SOURCE_CONFIG);
        }

        // Les plafonds RPM entrent en silence dans leur table : sans cette
        // ligne, rien ne dirait qu'ALBERT_RPM a été lu.
        if !config.albert_rpm.is_empty() {
            let mut poses: Vec<String> = config
                .albert_rpm
                .iter()
                .map(|(modele, plafond)| format!("{}={}", modele, plafond))
                .collect();
            poses.sort();
            tracing::info!("🚦 Plafonds RPM posés : {}", poses.join(", "));
        }
        sluicer
    }

    /// Un portillon sans compte joignable, pour les tests d'autres modules.
    #[cfg(test)]
    pub fn pour_test() -> Self {
        Self::depuis(
            Client::new(),
            "http://127.0.0.1:1/v1".to_string(),
            "cle_de_test".to_string(),
            false,
            true,
            0,
            HashMap::new(),
        )
    }

    fn depuis(
        client: Client,
        url_base: String,
        cle: String,
        tpm_auto: bool,
        spreader: bool,
        lissage: u8,
        rpm_config: HashMap<String, u32>,
    ) -> Self {
        Sluicer {
            plafonds: Plafonds::new(
                client.clone(),
                url_base.clone(),
                cle.clone(),
                tpm_auto,
                rpm_config,
            ),
            fenetres: Fenetres::default(),
            prediction: Prediction::default(),
            spreader,
            lissage,
            registre: Attentes::default(),
            journee: Journee::new(client, url_base, cle),
        }
    }

    /// Relève le plafond sur le compte, puis recommence toutes les
    /// [`RELEVE_PLAFONDS`]. Ne fait rien hors du mode `auto`.
    ///
    /// Le relevé remplace une table écrite à la main : un chiffre recopié dans
    /// un `.env` vieillit sans le dire.
    pub fn surveiller_plafonds(&self) {
        if !self.plafonds.auto() {
            return;
        }

        let sluicer = self.clone();
        tokio::spawn(async move {
            loop {
                sluicer.plafonds.resoudre_tpm().await;
                tokio::time::sleep(RELEVE_PLAFONDS).await;
            }
        });
    }

    /// Relève la consommation du jour toutes les [`RELEVE_JOURNEE`].
    ///
    /// Sans lien avec `TPM_LIMITES` : le relevé ne pose aucun plafond, il dit
    /// seulement où en est la journée.
    pub fn surveiller_journee(&self) {
        let journee = self.journee.clone();
        tokio::spawn(async move {
            loop {
                journee.relever().await;
                tokio::time::sleep(RELEVE_JOURNEE).await;
            }
        });
    }

    /// Plafond de jetons par minute relevé sur le compte, pour la page d'état.
    pub fn tpm_plafond(&self) -> Option<u64> {
        self.plafonds.tpm()
    }

    /// Les modèles déclarés par Albert, dans l'ordre de leur création, chacun
    /// avec ses autres noms.
    ///
    /// Le rang rattache les plafonds RPM du compte à leur modèle (voir
    /// `plafonds::aligner`), les alias donnent au compteur du jour de quoi
    /// ramener au nom court ce qu'Albert lui rend en identifiants complets.
    /// À rappeler à chaque rechargement de la liste.
    pub fn declarer_modeles(&self, modeles: NomsModeles) {
        self.plafonds.retenir_modeles(
            modeles
                .iter()
                .map(|(canonique, _)| canonique.clone())
                .collect(),
        );
        self.journee.retenir_alias(modeles);
    }

    /// Retient les plafonds cités par un refus, pour ne pas y revenir.
    ///
    /// `nom` est le nom canonique du modèle, résolu par l'appelant : le refus
    /// répond à un modèle précis et c'est là tout son intérêt sur une
    /// déclaration de compte qui ne nomme personne.
    pub fn apprendre_du_refus(&self, nom: &str, corps: &str) {
        if let Some(plafond) = plafonds::rpm_cite(corps) {
            if self.plafonds.retenir_rpm(nom, plafond) {
                tracing::warn!(
                    "🚦 Plafond de {} appris d'un refus : {} requêtes/min. \
                     Les envois suivants attendront au lieu d'aller chercher un 429.",
                    nom,
                    plafond
                );
            }
        }
        // Rangé sous le modèle refusé : globalement, un refus sur medium
        // bridait deepseek, mieux doté.
        if let Some(plafond) = plafonds::tpm_cite(corps) {
            self.plafonds.retenir_tpm_du_refus(nom, plafond);
        }

        // Les quotas journaliers ne servent pas à retenir la requête : attendre
        // minuit n'aiderait personne. Ils disent où en est la journée.
        if let Some(plafond) = plafonds::rpd_cite(corps) {
            if self.plafonds.retenir_rpd(nom, plafond) {
                tracing::warn!("🗓 Quota journalier de {} : {} requêtes/jour.", nom, plafond);
            }
        }
        if let Some(plafond) = plafonds::tpd_cite(corps) {
            if self.plafonds.retenir_tpd(nom, plafond) {
                tracing::warn!("🗓 Quota journalier de {} : {} jetons/jour.", nom, plafond);
            }
        }
    }

    /// Note les jetons d'une requête refusée par un 429.
    ///
    /// Le refus a consommé son volume malgré tout : Albert compte à
    /// l'admission, pas à la réponse. Sans cette entrée, la reprise repartait
    /// en croyant la fenêtre plus libre qu'elle ne l'est.
    pub fn noter_refus(&self, place: &Reservation) {
        self.fenetres.compte(place.modele(), place.jetons());
    }

    /// Remplace la prédiction d'une requête par le compte réel d'Albert.
    ///
    /// Un total accepté au-dessus du plafond connu relève le plafond : inutile
    /// de retenir les requêtes sur une valeur que le trafic vient de démentir.
    /// La fenêtre compte l'entrée complète, assiette du quota d'Albert
    /// aujourd'hui. Etalab veut n'y garder que les jetons recalculés : voir
    /// "Assiette du comptage TPM" dans `docs/notes-techniques.md`.
    pub fn confirmer(&self, place: &Reservation, prompt_tokens: u32, completion_tokens: u32) {
        let total = self
            .fenetres
            .confirmer(place.modele(), place.id(), prompt_tokens);

        // Albert a accepté plus que le plafond connu : c'est ce modèle qui est
        // mieux doté, pas tous.
        if self
            .plafonds
            .tpm_de(place.modele())
            .is_some_and(|plafond| total > plafond)
        {
            self.plafonds.relever_tpm_du_trafic(place.modele(), total);
        }

        tracing::debug!(
            "🔮 {} : {} jetons prédits, {} comptés ({} octets)",
            place.modele(),
            place.jetons(),
            prompt_tokens,
            place.octets()
        );

        // Le relevé du jour ne verra cet appel qu'au prochain passage : en
        // attendant, c'est ce compteur qui tient la journée à jour.
        self.journee
            .noter(place.modele(), (prompt_tokens + completion_tokens) as u64);

        self.prediction.noter_ecart(place.jetons(), prompt_tokens);
        self.prediction.apprendre(
            place.cle(),
            place.modele(),
            place.octets(),
            prompt_tokens,
            completion_tokens,
        );
    }

    /// Inscrit au registre l'attente que la reprise s'apprête à dormir.
    ///
    /// La couche de reprise dort elle-même, dans son propre module : elle
    /// prend ce garde et le lâche au réveil, sans rien savoir de plus.
    pub fn retenir_reprise(&self, nom: &str, prevue: Duration) -> GardeAttente {
        self.registre.ouvrir(nom, Nature::Reprise, "", prevue)
    }

    /// Inscrit au registre l'attente d'une reprise sur panne.
    ///
    /// Séparée de [`Sluicer::retenir_reprise`] : celle-là attend un quota et
    /// finit toujours, celle-ci attend le retour d'Albert et peut durer.
    pub fn retenir_panne(&self, nom: &str, prevue: Duration) -> GardeAttente {
        self.registre.ouvrir(nom, Nature::Panne, "", prevue)
    }

    /// Inscrit au registre la retenue d'une fin de réponse.
    pub fn retenir_spreader(&self, nom: &str, prevue: Duration) -> GardeAttente {
        // Sans cause : "fin de réponse retenue" se suffit, et la distinguer du
        // lissage demanderait de la faire remonter des trois appelants.
        self.registre.ouvrir(nom, Nature::Spreader, "", prevue)
    }

    /// Temps à attendre avant de renvoyer une requête déjà partie, la plus
    /// longue des deux fenêtres. `None` s'il reste de la place dans les deux.
    ///
    /// Ne dort pas : la reprise attend elle-même et compare cette durée à son
    /// backoff.
    ///
    /// Sa réservation est déjà dans la fenêtre : sans l'en écarter, son volume
    /// serait retiré du plafond et compté dans la fenêtre et la reprise
    /// attendrait le drainage d'un bloc de trop.
    pub fn attente_reprise(&self, place: &Reservation) -> Option<Duration> {
        let (requetes, jetons) = self.attentes(place.modele(), place.jetons(), Some(place.id()));
        requetes.max(jetons)
    }

    /// Les deux attentes séparément, pour que le journal nomme celle qui
    /// commande.
    ///
    /// Chacune porte [`MARGE_FENETRE`] : les trois chemins qui relâchent sur ce
    /// calcul, portillon, reprise et spreader, subissent le même décalage entre
    /// notre datation au départ et le compte d'Albert à l'arrivée.
    fn attentes(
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

    /// Retient la requête tant qu'une des fenêtres du modèle est pleine, puis
    /// prend sa place.
    ///
    /// Chaque tour vérifie et réserve sous le même verrou : la place n'est
    /// jamais prise sur un calcul vieilli par le sommeil. Les attendants qui la
    /// manquent recalculent et obtiennent le temps de la libération suivante,
    /// si bien que la cohorte s'étale sur le rythme réel d'Albert au lieu de
    /// repartir en bloc.
    pub async fn attendre_sa_place(&self, nom: &str, octets: usize, cle: u64) -> Reservation {
        let predits = self.prediction.predire(cle, nom, octets);
        let mut tour = 0;

        // Un seul garde pour toute l'attente, ajusté à chaque tour : la page
        // d'état compte une requête retenue, pas une par tentative.
        let mut garde: Option<GardeAttente> = None;

        while tour < TOURS_PLACE_MAX {
            let (requetes, jetons) = match self.tenter_place(nom, predits, octets, cle) {
                Ok(place) => return place,
                Err(attentes) => attentes,
            };

            // L'échec pose au moins une des deux attentes ; sans elle il n'y a
            // rien à attendre et la boucle tournerait à vide.
            let Some(attente) = requetes.max(jetons) else {
                break;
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

            // Le premier tour porte la ligne visible ; les suivants ne sont que
            // le rattrapage d'une place prise de vitesse par un autre attendant.
            if tour == 0 {
                tracing::info!(
                    "⏳ Fenêtre {} de {} pleine, attente de {:.1} s avant envoi",
                    fenetre,
                    nom,
                    attente.as_secs_f32()
                );
            } else {
                tracing::debug!(
                    "⏳ Fenêtre {} de {} reprise de vitesse, {:.1} s de plus (tour {})",
                    fenetre,
                    nom,
                    attente.as_secs_f32(),
                    tour + 1
                );
            }

            match &garde {
                Some(ouverte) => ouverte.ajuster(attente),
                None => {
                    garde = Some(
                        self.registre
                            .ouvrir(nom, Nature::Portillon, fenetre, attente),
                    )
                }
            }
            tokio::time::sleep(attente).await;
            tour += 1;
        }

        if tour == TOURS_PLACE_MAX {
            tracing::warn!(
                "⚠  Fenêtre de {} toujours pleine après {} tentatives, requête envoyée sans attendre",
                nom,
                TOURS_PLACE_MAX
            );
        }

        self.fenetres.reserver(nom, predits, octets, cle)
    }
}

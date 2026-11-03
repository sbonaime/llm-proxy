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
mod portillon;
mod prediction;
mod spreader;
mod tour;

#[cfg(test)]
mod tests;

/// Les modèles d'Albert : nom canonique et autres noms, dans l'ordre de
/// création. Voir [`Sluicer::declarer_modeles`].
pub type NomsModeles = Vec<(String, Vec<String>)>;

pub(crate) use attentes::Compteurs as CompteursRetenues;
pub use attentes::GardeAttente;
pub use fenetre::Reservation;
pub(crate) use fenetre::{FenetreExportee, FENETRE_QUOTA};
pub use instantane::{InstantaneSluicer, VueAttenteModele};
pub use prediction::empreinte_conversation;
pub(crate) use spreader::{annonce_visible, retenue_bornee, CAUSE_LISSAGE, TICK_PING};
#[cfg(test)]
pub(crate) use spreader::{CAUSE_FENETRE_RPM, CAUSE_FENETRE_TPM};

use crate::config::Config;
use attentes::{Attentes, Nature};
use fenetre::Fenetres;
use journee::{Journee, RELEVE_JOURNEE};
use plafonds::Plafonds;
use prediction::Prediction;
use reqwest::Client;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use tour::Tours;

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
    /// `TPM_REMISE_CACHE` : part des jetons en cache qu'Albert ne compte pas,
    /// en pourcentage.
    remise_cache: u8,
    /// Ce qui est retenu à l'instant et ce qui l'a été : l'envers des 429, que
    /// rien d'autre ne montre. Nommé registre pour ne pas se confondre avec le
    /// calcul d'attente juste à côté.
    registre: Attentes,
    /// Ce que la journée a consommé, pour voir venir un quota journalier.
    journee: Journee,
    /// Réveille les requêtes retenues quand la fenêtre se corrige ou qu'une
    /// d'elles quitte la file.
    reveil: Arc<Notify>,
    /// Le tour de rôle entre les clients qui attendent.
    tours: Tours,
}

impl Sluicer {
    /// `client` est celui du backend : `reqwest` partage son pool de connexions
    /// derrière un `Arc`, en cloner un ici n'en ouvre pas d'autre.
    pub fn new(config: &Config, client: Client) -> Self {
        let sluicer = Self::depuis(
            client,
            config.albert_api_url.clone(),
            config.albert_api_key.clone(),
            config.spreader_enabled,
            config.spreader_lissage,
            config.tpm_remise_cache,
            config.albert_rpm.clone(),
        );

        tracing::info!("📉 Plafonds relevés sur le compte Albert, toutes les six heures");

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
            true,
            0,
            80,
            HashMap::new(),
        )
    }

    fn depuis(
        client: Client,
        url_base: String,
        cle: String,
        spreader: bool,
        lissage: u8,
        remise_cache: u8,
        rpm_config: HashMap<String, u32>,
    ) -> Self {
        Sluicer {
            plafonds: Plafonds::new(client.clone(), url_base.clone(), cle.clone(), rpm_config),
            fenetres: Fenetres::default(),
            prediction: Prediction::default(),
            spreader,
            lissage,
            remise_cache,
            registre: Attentes::default(),
            journee: Journee::new(client, url_base, cle),
            reveil: Arc::new(Notify::new()),
            tours: Tours::default(),
        }
    }

    /// Relève les plafonds sur le compte, puis recommence toutes les
    /// [`plafonds::RELEVE_PLAFONDS`], plus tôt si le relevé a échoué.
    ///
    /// Le relevé remplace une table écrite à la main : un chiffre recopié dans
    /// un `.env` vieillit sans le dire.
    pub fn surveiller_plafonds(&self) {
        let sluicer = self.clone();
        tokio::spawn(async move {
            loop {
                let delai = sluicer.plafonds.resoudre_tpm().await;
                tokio::time::sleep(delai).await;
            }
        });
    }

    /// Relève la consommation du jour toutes les [`RELEVE_JOURNEE`].
    ///
    /// Sans lien avec les plafonds : le relevé n'en pose aucun, il dit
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

    /// Retient un refus d'authentification d'Albert ou l'efface sur un succès.
    ///
    /// Appelé par les deux appels qui portent la clé sans passer par le
    /// portillon : `/v1/models` au démarrage et `/v1/me/info` au relevé.
    pub fn noter_refus_cle(&self, code: u16) {
        self.plafonds.noter_refus_cle(code);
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

    /// Retient les plafonds qu'Albert joint à sa réponse depuis sa 0.9.1.
    ///
    /// Ils disent ce qu'Albert applique à ce modèle et reviennent à chaque
    /// réponse : ils l'emportent sur le compte et sur la configuration.
    pub fn apprendre_des_entetes(&self, nom: &str, en_tetes: &reqwest::header::HeaderMap) {
        let lus = plafonds::plafonds_des_entetes(en_tetes);
        type Lire = fn(&Plafonds, &str, u64) -> bool;
        let lectures: [(Option<u64>, Lire, &str); 4] = [
            (lus.rpm, Plafonds::lire_rpm, "requêtes/min"),
            (lus.tpm, Plafonds::lire_tpm, "jetons/min"),
            (lus.rpd, Plafonds::lire_rpd, "requêtes/jour"),
            (lus.tpd, Plafonds::lire_tpd, "jetons/jour"),
        ];
        for (plafond, lire, unite) in lectures {
            let Some(plafond) = plafond else {
                continue;
            };
            // Journalisé au changement seulement : les en-têtes reviennent à
            // chaque réponse.
            if lire(&self.plafonds, nom, plafond) {
                tracing::info!(
                    "🚦 Plafond de {} lu dans les en-têtes : {} {}",
                    nom,
                    plafond,
                    unite
                );
            }
        }
    }

    /// Note un refus 429 : plafond cité et refus après retenue.
    ///
    /// Depuis sa 0.9.1, Albert ne compte plus une requête refusée (mesuré le
    /// 2 novembre 2026) : la fenêtre n'en garde que la place, que la reprise
    /// réutilise. Voir [`Sluicer::compter_refus`] pour l'ancien compte.
    pub fn noter_refus(&self, place: &Reservation, corps: &str) {
        // Albert compte moins de jetons que nous (texte des messages seul) :
        // on retient la charge admise avant le refus, au moins le chiffre cité.
        if let Some(cite) = plafonds::tpm_cite(corps) {
            let admise = self
                .fenetres
                .charge(place.modele())
                .0
                .saturating_sub(place.jetons() as u64);
            self.plafonds
                .retenir_tpm_du_refus(place.modele(), admise.max(cite));
        }
        // Un 429 derrière une retenue dit que le plafond appliqué est faux.
        if place.retenue() {
            self.registre.noter_refus_apres_retenue();
        }
    }

    /// Compte une requête refusée comme une requête servie, sous
    /// `REFUS_DANS_FENETRE=true`.
    ///
    /// Avant sa 0.9.1, Albert comptait le refus à l'admission (mesuré le
    /// 29 août 2026). Sans cette entrée, la reprise repartait en croyant la
    /// fenêtre plus libre qu'elle ne l'était.
    pub fn compter_refus(&self, place: &Reservation) {
        self.fenetres.compte(place.modele(), place.jetons());
    }

    /// Remplace la prédiction d'une requête par le compte réel d'Albert.
    ///
    /// Un total accepté au-dessus du plafond connu relève le plafond : inutile
    /// de retenir les requêtes sur une valeur que le trafic vient de démentir.
    ///
    /// La fenêtre compte comme Albert 0.9.1 : l'entrée plus la sortie, moins la
    /// part du cache réglée par `TPM_REMISE_CACHE` (80 %, mesuré le
    /// 2 novembre 2026).
    pub fn confirmer(
        &self,
        place: &Reservation,
        prompt_tokens: u32,
        completion_tokens: u32,
        jetons_caches: u32,
    ) {
        // Arrondi au plus proche ; la remise ne dépasse jamais le cache.
        let remise = (jetons_caches as u64 * self.remise_cache as u64 + 50) / 100;
        let charge = prompt_tokens
            .saturating_add(completion_tokens)
            .saturating_sub(remise as u32);
        let total = self.fenetres.confirmer(place.modele(), place.id(), charge);
        // Le vrai chiffre peut libérer de la place : les requêtes retenues
        // retentent la leur.
        self.reveil.notify_waiters();

        // Albert a accepté plus que le plafond connu : c'est ce modèle qui est
        // mieux doté, pas tous. Son contrôle avant l'envoi a vu l'entrée
        // entière, sans la sortie ni la remise.
        let admis = total.saturating_sub(charge as u64) + prompt_tokens as u64;
        if self
            .plafonds
            .tpm_de(place.modele())
            .is_some_and(|plafond| admis > plafond)
        {
            self.plafonds.relever_tpm_du_trafic(place.modele(), admis);
        }

        tracing::debug!(
            "🔮 {} : {} jetons prédits, {} comptés, {} en cache, {} en fenêtre ({} octets)",
            place.modele(),
            place.jetons(),
            prompt_tokens,
            jetons_caches,
            charge,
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

    /// Redate la place au renvoi qui suit un 429 : Albert compte la reprise à
    /// son départ. Datée du premier envoi, la place sortait trop tôt et chaque
    /// reprise semait un 429 une minute plus tard (mesuré le 3 novembre 2026).
    pub fn redater(&self, place: &Reservation) {
        self.fenetres
            .redater(place.modele(), place.id(), place.jetons());
    }

    /// Inscrit au registre l'attente d'une reprise sur panne.
    ///
    /// Séparée de [`Sluicer::retenir_reprise`] : celle-là attend un quota et
    /// finit toujours, celle-ci attend le retour d'Albert et peut durer.
    pub fn retenir_panne(&self, nom: &str, prevue: Duration) -> GardeAttente {
        self.registre.ouvrir(nom, Nature::Panne, "", prevue)
    }

    /// Inscrit au registre la retenue d'une fin de réponse.
    ///
    /// `cause` vaut "fenêtre RPM pleine", "fenêtre TPM pleine" ou "lissage" :
    /// la page les distingue, ce ne sont pas les mêmes nouvelles.
    pub fn retenir_spreader(
        &self,
        nom: &str,
        cause: &'static str,
        prevue: Duration,
    ) -> GardeAttente {
        self.registre.ouvrir(nom, Nature::Spreader, cause, prevue)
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
}

/// Vrai dès qu'Albert a renvoyé un `cached_tokens` non nul.
static CACHE_DEJA_VU: AtomicBool = AtomicBool::new(false);

/// Écrit une ligne de journal la première fois qu'Albert rapporte des jetons
/// en cache. Les deux nombres viennent du même `usage`, sinon le cache
/// dépasse l'entrée.
pub(crate) fn signaler_premier_cache(modele: &str, prompt_tokens: u32, jetons_caches: u32) {
    if jetons_caches == 0 {
        return;
    }
    if CACHE_DEJA_VU.swap(true, Ordering::Relaxed) {
        return;
    }
    tracing::info!(
        "📦 Albert rapporte des jetons en cache : {} sur {} pour {}. \
         La fenêtre TPM en retire la part réglée par TPM_REMISE_CACHE.",
        jetons_caches,
        prompt_tokens,
        modele
    );
}

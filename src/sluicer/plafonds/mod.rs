//! # Les deux plafonds d'Albert et d'où ils viennent
//!
//! Les jetons par minute se relèvent sur le compte : `/v1/limits` en donne la
//! valeur et une seule suffit tant qu'elle vaut pour tous les modèles.
//!
//! Les requêtes par minute, non : leurs valeurs diffèrent d'un facteur
//! cinquante. `/v1/limits` nomme le modèle de chaque quota. Tant qu'Albert ne
//! la sert pas, `/v1/me` les déclare par `router_id` sans dire quel routeur
//! sert quel modèle et le rang comble ce trou, voir [`aligner`] : chez Albert
//! un modèle est un routeur et les identifiants suivent l'ordre de création.
//! Cette déduction ne vaut que si les deux listes ont la même longueur.
//!
//! Le refus reste au-dessus de tout : il répond à un modèle précis et cite son
//! plafond. Même raisonnement que la fenêtre de contexte apprise dans
//! [`crate::backend::albert_client`] : la déclaration ne suffit pas,
//! l'observation tranche.

mod compte;
mod entetes;
mod journalier;
mod par_modele;
mod refus;
mod vues;

pub(super) use compte::aligner;
use compte::{modeles_nommes, signaler_desaccord};
/// La lecture du compte s'appelle depuis [`compte`] lui-même ; seuls les tests
/// la sollicitent de l'extérieur.
#[cfg(test)]
pub(super) use compte::{plafond_applicable, quotas_par_routeur};
pub(super) use entetes::plafonds_des_entetes;
pub(super) use par_modele::PlafondParModele;
pub(super) use refus::{rpd_cite, rpm_cite, tpd_cite, tpm_cite};

use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Attente maximale avant l'envoi quand la fenêtre de jetons est pleine.
///
/// Un peu plus que la fenêtre glissante de 60 s. À 20 s, la requête partait
/// vers un 429 certain et brûlait les quatre tentatives de reprise.
pub(super) const ATTENTE_TPM_MAX: Duration = Duration::from_secs(65);

/// Même valeur et même raison pour les requêtes : au-delà de la fenêtre, la
/// saturation vient d'ailleurs.
pub(super) const ATTENTE_RPM_MAX: Duration = Duration::from_secs(65);

/// Intervalle du relevé des plafonds sur le compte.
///
/// Albert change ses quotas sans préavis. Six heures suffisent : le proxy sert
/// une machine, pas une flotte et un plafond faux ne coûte au pire qu'une
/// attente de [`ATTENTE_TPM_MAX`] par requête.
pub(super) const RELEVE_PLAFONDS: Duration = Duration::from_secs(6 * 3600);

/// Délai avant de retenter un relevé raté.
const RELEVE_PLAFONDS_ECHEC: Duration = Duration::from_secs(60);

/// Délai de l'appel à `/v1/me/info`, court : la réponse tient en un objet et
/// le relevé ne doit pas retarder le démarrage.
const TIMEOUT_ME_INFO: Duration = Duration::from_secs(10);

/// Durée de validité d'un plafond RPM appris. Albert change ses quotas sans
/// préavis ; passé ce délai, la valeur est remise en jeu.
const PEREMPTION: Duration = Duration::from_secs(3600);

/// Bornes de vraisemblance d'un plafond TPM cité par un refus.
///
/// Un chiffre hors de ces bornes vient d'une phrase mal découpée, pas d'un
/// quota : le retenir bloquerait le modèle ou désarmerait le contrôle.
const TPM_VRAISEMBLABLE: std::ops::RangeInclusive<u64> = 1_000..=100_000_000;

/// Le refus invraisemblable n'est signalé qu'une fois : la reprise rejoue le
/// même corps à chaque tentative.
static SIGNALER_INVRAISEMBLABLE: std::sync::Once = std::sync::Once::new();

/// D'où vient un plafond retenu. Repris tel quel par la page d'état.
pub(super) const SOURCE_COMPTE: &str = "relevé sur le compte";
pub(super) const SOURCE_REFUS: &str = "cité par un refus";
pub(super) const SOURCE_TRAFIC: &str = "accepté par Albert";
pub(super) const SOURCE_ENTETES: &str = "lu dans les en-têtes";

/// Le compte en déclare plusieurs : c'est le plus bas, donc prudent et faux
/// pour les modèles mieux dotés.
pub(super) const SOURCE_PRUDENT: &str = "plus bas plafond du compte";

/// Posé à la main par `ALBERT_RPM`.
pub(super) const SOURCE_CONFIG: &str = "posé en configuration";

/// Les plafonds du compte, un par routeur, dans l'ordre des `router_id` :
/// identifiant, requêtes par minute, jetons par minute. `None` quand le routeur
/// ne déclare pas la grandeur ; sa place compte quand même, c'est le rang qui
/// rattache le quota au modèle.
pub(super) type QuotasRouteurs = Vec<QuotaRouteur>;

/// Les quotas d'un routeur du compte. `/v1/limits` nomme le modèle ; sans
/// lui, c'est le rang de l'identifiant qui le rattache, voir [`compte::aligner`].
#[derive(Clone, Default, Debug, PartialEq)]
pub(super) struct QuotaRouteur {
    pub(super) id: u64,
    pub(super) modele: Option<String>,
    pub(super) rpm: Option<u32>,
    pub(super) tpm: Option<u64>,
    pub(super) rpd: Option<u64>,
    pub(super) tpd: Option<u64>,
}

/// De quoi interroger le compte, sans dépendre du backend.
struct Compte {
    client: Client,
    url_base: String,
    cle: String,
}

/// Un plafond retenu, avec d'où il vient et depuis quand.
///
/// La source et la date accompagnent la valeur jusqu'à la page d'état : un
/// chiffre relevé sur le compte et un chiffre lu dans un refus ne se lisent pas
/// pareil et un plafond posé il y a six heures se discute.
#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub(super) valeur: u64,
    pub(super) source: &'static str,
    pub(super) depuis: Instant,
}

/// Un refus d'authentification essuyé sur le compte.
///
/// Sans lui, une clé périmée ne se voit pas : le relevé échoue en silence et
/// la page affiche l'état d'un proxy qui vient de démarrer.
#[derive(Clone, Copy)]
pub(super) struct RefusCle {
    pub(super) code: u16,
    pub(super) depuis: Instant,
}

/// Plafonds connus : celui du compte pour les jetons, ceux appris des refus
/// pour les requêtes.
#[derive(Clone)]
pub(super) struct Plafonds {
    /// Plafond de jetons commun, quand la déduction par rang n'a pas pu se
    /// faire : relevé du compte ou plus bas plafond prudent.
    tpm: Arc<Mutex<Option<Pose>>>,
    /// Les deux plafonds par minute, même chaîne de provenances.
    rpm: PlafondParModele,
    tpm_par_modele: PlafondParModele,
    /// Distingue "ce modèle n'a pas de plafond" de "on ne sait pas encore" :
    /// sans lui, les embeddings prendraient le plus bas plafond des autres.
    compte_aligne: Arc<Mutex<bool>>,
    /// Les deux moitiés du calcul : elles n'arrivent pas ensemble.
    routeurs: Arc<Mutex<QuotasRouteurs>>,
    modeles: Arc<Mutex<super::NomsModeles>>,
    /// Dernier rattachement réussi : sert à nommer un routeur disparu.
    rattaches: Arc<Mutex<Vec<(u64, String)>>>,
    /// Quotas journaliers, appris des refus eux aussi. Sans péremption : ils ne
    /// bougent qu'avec le compte et un refus journalier est rare.
    rpd: Arc<Mutex<HashMap<String, Pose>>>,
    tpd: Arc<Mutex<HashMap<String, Pose>>>,
    /// Le dernier refus d'authentification du compte, effacé au premier relevé
    /// qui repasse.
    refus_cle: Arc<Mutex<Option<RefusCle>>>,
    compte: Arc<Compte>,
}

impl Plafonds {
    pub(super) fn new(
        client: Client,
        url_base: String,
        cle: String,
        rpm_config: HashMap<String, u32>,
    ) -> Self {
        Plafonds {
            tpm: Arc::new(Mutex::new(None)),
            rpm: PlafondParModele::new(
                rpm_config
                    .into_iter()
                    .map(|(modele, plafond)| (modele, plafond as u64))
                    .collect(),
            ),
            tpm_par_modele: PlafondParModele::new(HashMap::new()),
            compte_aligne: Arc::new(Mutex::new(false)),
            routeurs: Arc::new(Mutex::new(Vec::new())),
            modeles: Arc::new(Mutex::new(Vec::new())),
            rattaches: Arc::new(Mutex::new(Vec::new())),
            rpd: Arc::new(Mutex::new(HashMap::new())),
            tpd: Arc::new(Mutex::new(HashMap::new())),
            refus_cle: Arc::new(Mutex::new(None)),
            compte: Arc::new(Compte {
                client,
                url_base,
                cle,
            }),
        }
    }

    /// Pose un plafond de jetons sans passer par le compte, pour les tests.
    #[cfg(test)]
    pub(super) fn poser_tpm(&self, valeur: u64) {
        *self.tpm.lock().expect("verrou des plafonds") = Some(Pose {
            valeur,
            source: "posé en test",
            depuis: Instant::now(),
        });
    }

    /// Retient un plafond de jetons observé, à la hausse comme à la baisse.
    ///
    /// Remplace la valeur connue plutôt que de la borner : un refus dit ce
    /// qu'Albert applique maintenant, un appel accepté au-dessus du plafond
    /// prouve que la valeur connue est fausse. `source` nomme d'où vient le
    /// chiffre, pour la ligne de journal.
    ///
    /// Depuis le relevé permanent, seuls les tests posent ce plafond commun :
    /// en service, c'est `resoudre_tpm` qui l'écrit après lecture du compte.
    #[cfg(test)]
    pub(super) fn retenir_tpm(&self, valeur: u64, source: &'static str) {
        if !TPM_VRAISEMBLABLE.contains(&valeur) {
            SIGNALER_INVRAISEMBLABLE.call_once(|| {
                tracing::warn!(
                    "⚠  Plafond TPM invraisemblable ({}) {}, ignoré",
                    valeur,
                    source
                );
            });
            return;
        }

        let Ok(mut courant) = self.tpm.lock() else {
            return;
        };
        if courant.is_some_and(|pose| pose.valeur == valeur) {
            return;
        }
        tracing::warn!("📉 Plafond TPM fixé à {} jetons/min ({}).", valeur, source);
        *courant = Some(Pose {
            valeur,
            source,
            depuis: Instant::now(),
        });
    }

    /// Retient un plafond RPM pour un modèle. Rend vrai si la valeur est
    /// nouvelle.
    pub(super) fn retenir_rpm(&self, modele: &str, plafond: u32) -> bool {
        self.rpm.retenir(modele, plafond as u64, "RPM")
    }

    /// Plafond RPM connu pour ce modèle.
    pub(super) fn rpm_connu(&self, modele: &str) -> Option<u32> {
        self.rpm.connu(modele).map(|valeur| valeur as u32)
    }

    /// Retient les routeurs du compte, puis recalcule les plafonds déduits.
    pub(super) fn retenir_routeurs(&self, routeurs: QuotasRouteurs) {
        if let Ok(mut cache) = self.routeurs.lock() {
            *cache = routeurs;
        }
        self.deduire_plafonds();
    }

    /// Retient les modèles dans l'ordre de leur création, avec leurs alias,
    /// puis recalcule.
    pub(super) fn retenir_modeles(&self, modeles: super::NomsModeles) {
        if let Ok(mut cache) = self.modeles.lock() {
            *cache = modeles;
        }
        self.deduire_plafonds();
    }

    /// Les routeurs absents du compte, pour les tests.
    #[cfg(test)]
    pub(super) fn routeurs_absents(&self) -> Vec<String> {
        let routeurs = self.routeurs.lock().expect("verrou des plafonds");
        let rattaches = self.rattaches.lock().expect("verrou des plafonds");
        compte::routeurs_absents(&rattaches, &routeurs)
    }

    /// Rattache les plafonds aux modèles : par leur nom quand le compte le
    /// donne, sinon par le rang dès que les deux moitiés sont là. Un désaccord
    /// de longueur vide alors la table : on retombe sur les refus.
    fn deduire_plafonds(&self) {
        let (Ok(routeurs), Ok(noms), Ok(mut rattaches)) = (
            self.routeurs.lock(),
            self.modeles.lock(),
            self.rattaches.lock(),
        ) else {
            return;
        };
        if routeurs.is_empty() {
            return;
        }
        let modeles = match modeles_nommes(&routeurs, &noms) {
            Some(nommes) => nommes,
            None if noms.is_empty() => return,
            None => noms
                .iter()
                .map(|(canonique, _)| canonique.clone())
                .collect(),
        };

        let rpm = aligner(&routeurs, &modeles, |r| r.rpm.map(u64::from));
        let tpm = aligner(&routeurs, &modeles, |r| r.tpm);
        let rpd = aligner(&routeurs, &modeles, |r| r.rpd);
        let tpd = aligner(&routeurs, &modeles, |r| r.tpd);
        if rpm.is_some() {
            *rattaches = routeurs
                .iter()
                .map(|routeur| routeur.id)
                .zip(modeles.iter().cloned())
                .collect();
        } else {
            signaler_desaccord(&rattaches, &routeurs, modeles.len());
        }

        if let Ok(mut aligne) = self.compte_aligne.lock() {
            *aligne = rpm.is_some();
        }
        self.rpm.poser_compte(rpm, "🚦", "RPM");
        self.tpm_par_modele.poser_compte(tpm, "📉", "TPM");
        self.poser_rpd_compte(rpd);
        self.poser_tpd_compte(tpd);
    }

    /// Vieillit le plafond RPM appris pour ce modèle au-delà de la péremption,
    /// pour les tests : l'horloge ne se remonte pas.
    #[cfg(test)]
    pub(super) fn perimer_rpm(&self, modele: &str) {
        self.rpm.perimer(modele);
    }

    #[cfg(test)]
    pub(super) fn perimer_tpm(&self, modele: &str) {
        self.tpm_par_modele.perimer(modele);
    }
}

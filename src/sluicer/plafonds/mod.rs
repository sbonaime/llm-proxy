//! # Les deux plafonds d'Albert et d'où ils viennent
//!
//! Les jetons par minute se relèvent sur le compte : `/v1/me/info` en donne la
//! valeur et une seule suffit tant qu'elle vaut pour tous les modèles.
//!
//! Les requêtes par minute, non : le compte les déclare par `router_id` sans
//! dire quel routeur sert quel modèle, et leurs valeurs diffèrent d'un facteur
//! cinquante. Le rang comble ce trou, voir [`aligner`] : chez Albert un modèle
//! est un routeur, et les identifiants suivent l'ordre de création. La
//! déduction ne vaut que si les deux listes ont la même longueur.
//!
//! Le refus reste au-dessus de tout : il répond à un modèle précis et cite son
//! plafond. Même raisonnement que la fenêtre de contexte apprise dans
//! [`crate::backend::albert_client`] : la déclaration ne suffit pas,
//! l'observation tranche.

mod compte;
mod par_modele;
mod refus;

/// Seuls les tests l'appellent directement : la production passe par
/// [`plafond_applicable`], qui décide aussi de la source à afficher.
#[cfg(test)]
pub(super) use compte::plafond_unique;
pub(super) use compte::{aligner, plafond_applicable, quotas_par_routeur, tpm_declares};
pub(super) use par_modele::PlafondParModele;
pub(super) use refus::{rpd_cite, rpm_cite, tpd_cite, tpm_cite};

use anyhow::{Context, Result};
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

/// Le compte en déclare plusieurs : c'est le plus bas, donc prudent et faux
/// pour les modèles mieux dotés.
pub(super) const SOURCE_PRUDENT: &str = "plus bas plafond du compte";

/// Posé à la main par `TPM_LIMITES`.
pub(super) const SOURCE_CONFIG: &str = "posé en configuration";

/// Les plafonds du compte, un par routeur, dans l'ordre des `router_id` :
/// identifiant, requêtes par minute, jetons par minute. `None` quand le routeur
/// ne déclare pas la grandeur ; sa place compte quand même, c'est le rang qui
/// rattache le quota au modèle.
pub(super) type QuotasRouteurs = Vec<(u64, Option<u32>, Option<u64>)>;

/// De quoi interroger le compte, sans dépendre du backend.
struct Compte {
    client: Client,
    url_base: String,
    cle: String,
    /// Le relevé n'a lieu qu'avec `TPM_LIMITES=auto`.
    auto: bool,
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

/// Plafonds connus : celui du compte pour les jetons, ceux appris des refus
/// pour les requêtes.
#[derive(Clone)]
pub(super) struct Plafonds {
    /// Plafond de jetons commun, quand la déduction par rang n'a pas pu se
    /// faire : relevé du compte, plus bas plafond prudent, ou `TPM_LIMITES`.
    tpm: Arc<Mutex<Option<Pose>>>,
    /// Le plafond de requêtes par modèle. Le TPM prendra la même structure.
    rpm: PlafondParModele,
    /// Les deux moitiés du calcul : elles n'arrivent pas ensemble.
    routeurs: Arc<Mutex<QuotasRouteurs>>,
    modeles: Arc<Mutex<Vec<String>>>,
    /// Quotas journaliers, appris des refus eux aussi. Sans péremption : ils ne
    /// bougent qu'avec le compte, et un refus journalier est rare.
    rpd: Arc<Mutex<HashMap<String, Pose>>>,
    tpd: Arc<Mutex<HashMap<String, Pose>>>,
    compte: Arc<Compte>,
}

impl Plafonds {
    pub(super) fn new(
        client: Client,
        url_base: String,
        cle: String,
        auto: bool,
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
            routeurs: Arc::new(Mutex::new(Vec::new())),
            modeles: Arc::new(Mutex::new(Vec::new())),
            rpd: Arc::new(Mutex::new(HashMap::new())),
            tpd: Arc::new(Mutex::new(HashMap::new())),
            compte: Arc::new(Compte {
                client,
                url_base,
                cle,
                auto,
            }),
        }
    }

    /// Vrai si le relevé automatique est demandé.
    pub(super) fn auto(&self) -> bool {
        self.compte.auto
    }

    /// Plafond de jetons relevé sur le compte ou `None` tant qu'il n'y en a
    /// pas.
    ///
    /// Une seule valeur pour tous les modèles : le compte donne un chiffre, pas
    /// la liste des modèles auxquels il s'applique.
    pub(super) fn tpm(&self) -> Option<u64> {
        self.tpm_pose().map(|pose| pose.valeur)
    }

    /// Le plafond de jetons avec sa provenance, pour la page d'état.
    pub(super) fn tpm_pose(&self) -> Option<Pose> {
        *self.tpm.lock().ok()?
    }

    /// Les plafonds de requêtes connus, par modèle, pour la page d'état.
    ///
    /// Même règle que [`Self::rpm_connu`] : le refus tant qu'il est frais,
    /// sinon `ALBERT_RPM`. La page montre ainsi la valeur qui décide.
    pub(super) fn rpm_poses(&self) -> Vec<(String, Pose)> {
        self.rpm.poses()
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

    /// Un relevé : lit `/v1/me/info` et retient le plafond s'il est unique.
    ///
    /// Limite connue : le compte rend ses limites par `router_id`, sans nom de
    /// modèle. Tant qu'il n'en déclare qu'une, la correspondance est inutile.
    /// Plusieurs valeurs, le proxy s'abstient plutôt que d'en attribuer une au
    /// hasard.
    pub(super) async fn resoudre_tpm(&self) {
        let declares = match self.lire_limites_compte().await {
            Ok(valeurs) => valeurs,
            Err(e) => {
                tracing::warn!("⚠  Plafonds TPM du compte illisibles : {:#}", e);
                return;
            }
        };

        let (retenu, source) = plafond_applicable(&declares);

        if source == SOURCE_PRUDENT && retenu.is_some() {
            tracing::warn!(
                "⚠  Le compte déclare plusieurs plafonds TPM {:?} sans nommer les modèles : \
                 le plus bas est appliqué à tous",
                declares
            );
        }

        let Ok(mut courant) = self.tpm.lock() else {
            return;
        };
        if courant.map(|pose| pose.valeur) != retenu {
            match retenu {
                Some(valeur) => tracing::info!(
                    "📉 Plafond TPM relevé sur le compte : {} jetons/min pour tous les modèles",
                    valeur
                ),
                None => tracing::warn!("⚠  Aucun plafond TPM applicable, contrôle suspendu"),
            }
            *courant = retenu.map(|valeur| Pose {
                valeur,
                source,
                depuis: Instant::now(),
            });
        }
    }

    /// Plafonds TPM appliqués au compte, lus sur `/v1/me/info`.
    async fn lire_limites_compte(&self) -> Result<Vec<u64>> {
        let url = crate::utils::joindre_url(&self.compte.url_base, "me/info");

        let corps = self
            .compte
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.compte.cle))
            .timeout(TIMEOUT_ME_INFO)
            .send()
            .await
            .context("Appel de /me/info")?
            .error_for_status()
            .context("Statut de /me/info")?
            .text()
            .await
            .context("Lecture de /me/info")?;

        // Un seul appel pour les deux lectures : les plafonds TPM, et les
        // plafonds RPM par routeur que `deduire_rpm` rattachera aux modèles.
        match quotas_par_routeur(&corps) {
            Ok(routeurs) => self.retenir_routeurs(routeurs),
            Err(e) => tracing::warn!("⚠  Plafonds RPM du compte illisibles : {:#}", e),
        }

        tpm_declares(&corps)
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
        self.deduire_rpm();
    }

    /// Retient les modèles dans l'ordre de leur création, puis recalcule.
    pub(super) fn retenir_modeles(&self, modeles: Vec<String>) {
        if let Ok(mut cache) = self.modeles.lock() {
            *cache = modeles;
        }
        self.deduire_rpm();
    }

    /// Rattache les plafonds aux modèles dès que les deux moitiés sont là. Un
    /// désaccord de longueur vide la table : on retombe alors sur les refus.
    fn deduire_rpm(&self) {
        let (Ok(routeurs), Ok(modeles)) = (self.routeurs.lock(), self.modeles.lock()) else {
            return;
        };
        if routeurs.is_empty() || modeles.is_empty() {
            return;
        }

        let rpm = aligner(&routeurs, &modeles, |(_, rpm, _)| rpm.map(|v| v as u64));
        if rpm.is_none() {
            tracing::warn!(
                "⚠  {} routeur(s) sur le compte pour {} modèle(s) servi(s), plafonds RPM non déduits",
                routeurs.len(),
                modeles.len()
            );
        }

        // Le TPM déduit attend son lot : le portillon lit encore le plafond
        // commun, et poser la table sans le lire n'apprendrait rien.
        self.rpm.poser_compte(rpm, "🚦", "RPM");
    }

    /// Vieillit le plafond RPM appris pour ce modèle au-delà de la péremption,
    /// pour les tests : l'horloge ne se remonte pas.
    #[cfg(test)]
    pub(super) fn perimer_rpm(&self, modele: &str) {
        self.rpm.perimer(modele);
    }

    /// Retient un quota journalier. Rend vrai si la valeur est nouvelle.
    fn retenir_journalier(
        table: &Mutex<HashMap<String, Pose>>,
        modele: &str,
        plafond: u64,
    ) -> bool {
        let Ok(mut table) = table.lock() else {
            return false;
        };
        let connu = table.get(modele).map(|pose| pose.valeur);
        table.insert(
            modele.to_string(),
            Pose {
                valeur: plafond,
                source: SOURCE_REFUS,
                depuis: Instant::now(),
            },
        );
        connu != Some(plafond)
    }

    pub(super) fn retenir_rpd(&self, modele: &str, plafond: u64) -> bool {
        Self::retenir_journalier(&self.rpd, modele, plafond)
    }

    pub(super) fn retenir_tpd(&self, modele: &str, plafond: u64) -> bool {
        Self::retenir_journalier(&self.tpd, modele, plafond)
    }

    /// Les quotas journaliers connus, par modèle, pour la page d'état.
    fn journaliers(table: &Mutex<HashMap<String, Pose>>) -> Vec<(String, Pose)> {
        let Ok(table) = table.lock() else {
            return Vec::new();
        };
        let mut poses: Vec<(String, Pose)> = table
            .iter()
            .map(|(modele, pose)| (modele.clone(), *pose))
            .collect();
        poses.sort_by(|a, b| a.0.cmp(&b.0));
        poses
    }

    pub(super) fn rpd_poses(&self) -> Vec<(String, Pose)> {
        Self::journaliers(&self.rpd)
    }

    pub(super) fn tpd_poses(&self) -> Vec<(String, Pose)> {
        Self::journaliers(&self.tpd)
    }
}

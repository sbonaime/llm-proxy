//! Ce que le portillon et la page d'état lisent des plafonds.
//!
//! Les décisions sont ailleurs : ce fichier ne fait que choisir la valeur qui
//! parle pour un modèle, ou rendre la liste pour l'affichage.

use super::{
    Plafonds, Pose, SIGNALER_INVRAISEMBLABLE, SOURCE_CONFIG, SOURCE_TRAFIC, TPM_VRAISEMBLABLE,
};

impl Plafonds {
    /// Plafond de jetons relevé sur le compte ou `None` tant qu'il n'y en a
    /// pas.
    ///
    /// Une seule valeur pour tous les modèles : le compte donne un chiffre, pas
    /// la liste des modèles auxquels il s'applique.
    pub fn tpm(&self) -> Option<u64> {
        self.tpm_pose().map(|pose| pose.valeur)
    }

    /// Le plafond de jetons avec sa provenance, pour la page d'état.
    pub fn tpm_pose(&self) -> Option<Pose> {
        *self.tpm.lock().ok()?
    }

    /// Le plafond de jetons du modèle : le refus, puis `TPM_LIMITES`, puis la
    /// déduction. Déduction muette sur ce modèle, son routeur n'en déclare
    /// pas : aucune retenue.
    pub fn tpm_de(&self, modele: &str) -> Option<u64> {
        if let Some(valeur) = self.tpm_par_modele.appris(modele) {
            return Some(valeur);
        }
        if let Some(pose) = self.tpm_pose() {
            if pose.source == SOURCE_CONFIG {
                return Some(pose.valeur);
            }
        }
        if let Some(valeur) = self.tpm_par_modele.deduit(modele) {
            return Some(valeur);
        }
        if self.aligne() {
            return None;
        }
        self.tpm()
    }

    /// Vrai quand le dernier relevé a rattaché les quotas à leurs modèles.
    pub fn aligne(&self) -> bool {
        self.compte_aligne.lock().map(|etat| *etat).unwrap_or(false)
    }

    /// Retient le plafond de jetons cité par un refus, pour ce modèle seul.
    ///
    /// Rangé globalement, un refus sur un modèle bridait tous les autres.
    pub fn retenir_tpm_du_refus(&self, modele: &str, plafond: u64) -> bool {
        if !TPM_VRAISEMBLABLE.contains(&plafond) {
            SIGNALER_INVRAISEMBLABLE.call_once(|| {
                tracing::warn!(
                    "⚠  Plafond TPM invraisemblable cité par un refus : {}, ignoré",
                    plafond
                );
            });
            return false;
        }
        self.tpm_par_modele.retenir(modele, plafond, "TPM")
    }

    /// Relève le plafond d'un modèle sur un total qu'Albert vient d'accepter.
    pub fn relever_tpm_du_trafic(&self, modele: &str, total: u64) {
        self.tpm_par_modele.relever(modele, total, SOURCE_TRAFIC);
    }

    /// Les plafonds de jetons connus, par modèle, pour la page d'état.
    pub fn tpm_poses(&self) -> Vec<(String, Pose)> {
        self.tpm_par_modele.poses()
    }

    /// Les plafonds de requêtes connus, par modèle, pour la page d'état.
    ///
    /// Même règle que [`Self::rpm_connu`] : le refus tant qu'il est frais,
    /// sinon `ALBERT_RPM`. La page montre ainsi la valeur qui décide.
    pub fn rpm_poses(&self) -> Vec<(String, Pose)> {
        self.rpm.poses()
    }
}

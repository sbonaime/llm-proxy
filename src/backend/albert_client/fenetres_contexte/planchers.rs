//! Ce que le trafic apprend d'une fenêtre : le plus grand contexte accepté et
//! celui qu'un refus oppose.

use super::{Etat, Refus, TableFenetres};

impl Etat {
    /// Ramène les planchers sous le nom canonique du modèle.
    ///
    /// Un plancher appris table vide porte le nom que le client avait écrit :
    /// sans ce recalage, `corriger` ne le retrouve pas.
    pub fn recaler_planchers(&mut self) {
        let orphelins = std::mem::take(&mut self.planchers);
        for (nom, plancher) in orphelins {
            let canonique = self.canonique(&nom);
            let retenu = self
                .planchers
                .get(&canonique)
                .copied()
                .unwrap_or(0)
                .max(plancher);
            self.planchers.insert(canonique, retenu);
        }
    }

    /// Écrit une fenêtre sous tous les noms du modèle et rend son nom canonique.
    ///
    /// L'écrire sous le seul nom demandé laisserait le pourcentage dépendre de
    /// l'alias que le client a écrit.
    pub fn ecrire_fenetre(&mut self, modele: &str, fenetre: u32) -> String {
        let (canonique, noms) = match self.rang(modele).map(|rang| &mut self.modeles[rang]) {
            Some(declare) => {
                declare.fenetre = fenetre;
                let mut noms = declare.autres_noms.clone();
                noms.push(declare.nom.clone());
                (declare.nom.clone(), noms)
            }
            // Modèle absent de la table : la valeur vaut mieux que rien, même
            // sans les alias pour l'accompagner.
            None => (modele.to_string(), vec![modele.to_string()]),
        };
        for nom in noms {
            self.table.insert(nom, fenetre);
        }

        // La page d'état va de la plus grande fenêtre à la plus petite : une
        // écriture peut déplacer la ligne.
        self.modeles
            .sort_by(|a, b| b.fenetre.cmp(&a.fenetre).then(a.nom.cmp(&b.nom)));
        canonique
    }
}

impl TableFenetres {
    /// Note un compte de jetons accepté et relève la fenêtre si elle est plus
    /// étroite. Rend `true` si elle a bougé.
    pub(crate) fn observer(&self, modele: &str, prompt_tokens: u32) -> bool {
        let Ok(mut etat) = self.etat.lock() else {
            return false;
        };

        let canonique = etat.canonique(modele);
        let plancher = etat.planchers.get(&canonique).copied().unwrap_or(0);
        if prompt_tokens > plancher {
            etat.planchers.insert(canonique, prompt_tokens);
        }

        match etat.table.get(modele).copied() {
            Some(fenetre) if fenetre < prompt_tokens => {
                etat.ecrire_fenetre(modele, prompt_tokens);
                true
            }
            _ => false,
        }
    }

    /// Fixe la fenêtre après un refus de contexte, le plancher observé primant
    /// sur la valeur citée. Un refus que la sortie demandée explique ne change
    /// rien : un modèle honnête refuserait aussi.
    pub(crate) fn corriger(&self, modele: &str, refus: Refus) -> Option<u32> {
        let Ok(mut etat) = self.etat.lock() else {
            return None;
        };

        let citee = refus.citee;
        let canonique = etat.canonique(modele);
        let plancher = etat.planchers.get(&canonique).copied();
        let fenetre = match (plancher, refus.max_tokens) {
            // Refus explicable par la sortie demandée : rien à apprendre.
            // Au-dessus de la valeur citée, c'est la citation qui est fausse.
            // Sans entrée citée, le plancher en tient lieu et sous-estime.
            (Some(plancher), Some(sortie))
                if plancher <= citee
                    && refus.entree.unwrap_or(plancher).saturating_add(sortie) > citee =>
            {
                return None;
            }
            // Le minimum des deux : un alias réaffecté à un modèle plus petit
            // garderait sinon l'ancien plancher.
            (Some(plancher), Some(_)) => plancher.min(citee),
            // Sans max_tokens lisible, le refus ne se juge pas.
            _ => citee,
        };

        if etat.table.get(modele) == Some(&fenetre) {
            return None;
        }

        let canonique = etat.ecrire_fenetre(modele, fenetre);
        etat.corriges.insert(canonique);
        Some(fenetre)
    }
}

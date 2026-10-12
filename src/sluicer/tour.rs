//! Le tour de rôle entre les clients qui attendent la même fenêtre.
//!
//! Sans lui, chaque place libérée va à une requête retenue au hasard : l'agent
//! en rafale en prend la plupart.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

/// Clients dont le dernier passage est gardé, par modèle.
const PASSAGES_MAX: usize = 64;

/// Une requête qui attend sa place.
struct EnAttente {
    ticket: u64,
    client: String,
    /// Jetons prédits, pour savoir si elle tiendrait dans la fenêtre.
    predits: u32,
}

/// La file d'un modèle.
#[derive(Default)]
struct File {
    en_attente: Vec<EnAttente>,
    /// Rang du dernier passage de chaque client. Absent : jamais passé.
    passages: HashMap<String, u64>,
}

impl File {
    /// Ce qui ordonne les passages : le client servi le moins récemment
    /// d'abord, puis l'ordre d'arrivée.
    fn rang(&self, attente: &EnAttente) -> (u64, u64) {
        let passage = self.passages.get(&attente.client).copied().unwrap_or(0);
        (passage, attente.ticket)
    }
}

#[derive(Default)]
struct Etat {
    files: HashMap<String, File>,
    /// Numérote les tickets et les passages.
    compteur: u64,
}

/// Les files d'attente du portillon, une par modèle.
#[derive(Clone, Default)]
pub(super) struct Tours {
    etat: Arc<Mutex<Etat>>,
}

impl Tours {
    /// Inscrit une requête dans la file de son modèle.
    pub(super) fn inscrire(
        &self,
        modele: &str,
        client: &str,
        predits: u32,
        reveil: Arc<Notify>,
    ) -> Ticket {
        let mut id = 0;
        if let Ok(mut etat) = self.etat.lock() {
            etat.compteur += 1;
            id = etat.compteur;
            etat.files
                .entry(modele.to_string())
                .or_default()
                .en_attente
                .push(EnAttente {
                    ticket: id,
                    client: client.to_string(),
                    predits,
                });
        }
        Ticket {
            tours: self.clone(),
            reveil,
            modele: modele.to_string(),
            id,
            servi: false,
        }
    }

    /// Les jetons prédits des requêtes qui passent avant ce ticket.
    pub(super) fn devant(&self, modele: &str, ticket: u64) -> Vec<u32> {
        let Ok(etat) = self.etat.lock() else {
            return Vec::new();
        };
        let Some(file) = etat.files.get(modele) else {
            return Vec::new();
        };
        let Some(moi) = file.en_attente.iter().find(|a| a.ticket == ticket) else {
            return Vec::new();
        };

        let mon_rang = file.rang(moi);
        file.en_attente
            .iter()
            .filter(|autre| file.rang(autre) < mon_rang)
            .map(|autre| autre.predits)
            .collect()
    }

    /// Retire la requête de la file. Servie, son client prend le dernier rang.
    fn quitter(&self, modele: &str, ticket: u64, servi: bool) {
        let Ok(mut etat) = self.etat.lock() else {
            return;
        };
        etat.compteur += 1;
        let passage = etat.compteur;
        let Some(file) = etat.files.get_mut(modele) else {
            return;
        };
        let Some(position) = file.en_attente.iter().position(|a| a.ticket == ticket) else {
            return;
        };
        let partie = file.en_attente.remove(position);
        if !servi {
            return;
        }

        file.passages.insert(partie.client, passage);
        if file.passages.len() > PASSAGES_MAX {
            let en_attente = &file.en_attente;
            file.passages
                .retain(|client, _| en_attente.iter().any(|a| &a.client == client));
        }
    }
}

/// La place d'une requête dans la file. Détruit, il la retire et réveille les
/// autres, que la requête soit partie ou que son client ait raccroché.
pub(super) struct Ticket {
    tours: Tours,
    reveil: Arc<Notify>,
    modele: String,
    id: u64,
    servi: bool,
}

impl Ticket {
    pub(super) fn id(&self) -> u64 {
        self.id
    }

    /// Note que la requête part : son client vient d'être servi.
    pub(super) fn servi(&mut self) {
        self.servi = true;
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.tours.quitter(&self.modele, self.id, self.servi);
        self.reveil.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket(tours: &Tours, client: &str) -> Ticket {
        tours.inscrire("m", client, 100, Arc::new(Notify::new()))
    }

    fn servir(mut ticket: Ticket) {
        ticket.servi();
    }

    #[test]
    fn un_meme_client_passe_dans_l_ordre_d_arrivee() {
        let tours = Tours::default();
        let premier = ticket(&tours, "a");
        let second = ticket(&tours, "a");

        assert!(tours.devant("m", premier.id()).is_empty());
        assert_eq!(tours.devant("m", second.id()).len(), 1);
    }

    /// La rafale de "a" attend déjà : "b", jamais servi, passe devant elle.
    #[test]
    fn un_client_jamais_servi_passe_devant_la_rafale() {
        let tours = Tours::default();
        servir(ticket(&tours, "a"));
        let rafale = [ticket(&tours, "a"), ticket(&tours, "a")];
        let autre = ticket(&tours, "b");

        assert!(tours.devant("m", autre.id()).is_empty());
        assert_eq!(tours.devant("m", rafale[0].id()).len(), 1);
    }

    #[test]
    fn les_clients_alternent() {
        let tours = Tours::default();
        servir(ticket(&tours, "a"));
        let a = ticket(&tours, "a");
        let b1 = ticket(&tours, "b");
        let b2 = ticket(&tours, "b");

        servir(b1);
        assert!(tours.devant("m", a.id()).is_empty(), "au tour de a");
        assert_eq!(tours.devant("m", b2.id()).len(), 1);
    }

    /// Un client qui raccroche n'a pas été servi : il garde son rang.
    #[test]
    fn un_abandon_ne_coute_pas_son_tour() {
        let tours = Tours::default();
        servir(ticket(&tours, "a"));
        servir(ticket(&tours, "b"));
        drop(ticket(&tours, "a"));
        let a = ticket(&tours, "a");
        let b = ticket(&tours, "b");

        assert!(tours.devant("m", a.id()).is_empty());
        assert_eq!(tours.devant("m", b.id()).len(), 1);
    }

    #[test]
    fn les_files_de_deux_modeles_ne_se_melent_pas() {
        let tours = Tours::default();
        let _ailleurs = tours.inscrire("autre", "b", 100, Arc::new(Notify::new()));
        let ici = ticket(&tours, "a");

        assert!(tours.devant("m", ici.id()).is_empty());
    }

    #[test]
    fn les_passages_gardes_restent_bornes() {
        let tours = Tours::default();
        for rang in 0..(PASSAGES_MAX + 10) {
            servir(ticket(&tours, &format!("client-{rang}")));
        }

        let etat = tours.etat.lock().expect("verrou");
        assert!(etat.files["m"].passages.len() <= PASSAGES_MAX);
    }
}
